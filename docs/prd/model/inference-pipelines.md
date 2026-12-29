# Model: Pre- & Post-Processing Inference Pipelines & VLM Prompts

| Field | Value |
| :--- | :--- |
| **Domain** | `model/` · [PRD Index](../README.md) |
| **Scope** | Tensor normalization, tiling math, mask compositing, and GGUF VLM prompt template for all 4 AI model families |

**Related docs**: [Catalog & Licensing](./catalog-and-licensing.md) · [Hardware & Budgets](./hardware-and-budgets.md) · [Remove BG](../features/remove-bg.md) · [Upscale](../features/upscale.md) · [Erase Object](../features/erase-object.md) · [YouTube Thumbnail](../features/youtube-thumbnail.md)

---

## 1. Remove Background (`BiRefNet-lite` / `IS-Net`)

- **Input**: Resize aspect-preserving or letterbox/square to model's target (`1024×1024` or `512×512` dynamic/light), RGB float32 normalized with ImageNet mean `[0.485, 0.456, 0.406]` and std `[0.229, 0.224, 0.225]`, NCHW layout.
- **Output**: Single-channel probability mask `[1, 1, H, W]` → sigmoid/clamp `[0, 1]` → bilinear/Lanczos resize back to original source dimensions → apply as alpha channel (plus optional edge feather/decontamination in `P1`).

---

## 2. Upscale (`Real-ESRGAN`)

- **Input**: RGB float32 normalized to `[0.0, 1.0]`, NCHW.
- **Tiled Inference**: Split image into `256×256` (CPU/low VRAM) or `512×512` (GPU) tiles with `16–32px` overlap padding. Run a single native `4x` inference pass per tile, discard edge padding, blend overlaps linearly, and check `CancellationToken` between tiles. Supported discrete output scales are `2x`, `4x`, `6x`, `8x`, and `10x`: keep native `4x`, or resize the blended `4x` RGB output via `Lanczos3` (`0.5×` for `2x`; `1.5×`/`2.0×`/`2.5×` for `6x`/`8x`/`10x`). Reject target outputs exceeding `16,384 px` (`16,383 px` for WebP) up front with `ErrValidation`.
- **Alpha Handling**: If source image has non-opaque alpha, upscale RGB via the single tiled `4x` Real-ESRGAN pass (+ `Lanczos3` post-resize when scale ≠ `4x`) and scale the alpha channel directly to the target `2x`–`10x` dimensions via `Lanczos3`, then recombine.

---

## 3. Erase / Inpaint (`MI-GAN` / `LaMa` / `LaMa Manga`)

- **Pre-Inference Mask Preparation (`features/erase_object/`)**:
  - Crops bounding box around painted mask with context margin, then applies pre-inference morphological dilation (`mask_dilate_px + mask_feather_px / 2`, capped at `MAX_MASK_DILATE_PX`) **before** feeding the mask to the ONNX model so border halos/fringes are genuinely erased instead of surviving into the feathered composite transition.
  - Fixed-shape downscaling (`resize_binary_mask_conservative`) uses `FilterType::Triangle` with a conservative `>= 1` threshold when downscaling (and `>= 128` when upscaling) so thin strokes and edges are never dropped when shrinking large crops to `512×512`.
- **Model Profiles & Tensor Conventions**:
  - `MI-GAN`: Normalized RGB `[-1, 1]` (or `[0, 1]` / `uint8` per ONNX export spec) + binary mask (`1 = keep`, `0 = erase` or 4-channel `[known_mask - 0.5, r, g, b]`).
  - `LaMa ONNX` (`Carve/LaMa-ONNX` `lama_fp32.onnx`, Opset 17) & `LaMa Manga ONNX` (`mayocream/lama-manga-onnx` `lama-manga.onnx`, Opset 17): Float32 RGB in `[0, 1]` + binary mask (`1.0 = erase`, `0.0 = keep`) padded to multiples of `8` (dynamic) or resized to static `512×512`; output postprocessing auto-detects `[-1, 1]`, `[0, 1]` (e.g. `Sigmoid`), and `[0, 255]` ranges and clamps cleanly to 8-bit sRGB.
- **DirectML / CPU Parity, Compositing & Telemetry**:
  - If DirectML fails at runtime (e.g. `lama-manga-onnx` 5D `MatMul` `HRESULT 0x80070057`), `erase_object` cleanly retries on CPU via `ort_runtime`, emits `EraseWarning::CpuFallback`, and composites the inpainted patch back onto the full-resolution source with feathered mask blending so untouched pixels remain 100% original.
  - Logs structured runtime & stage timings (`model`, `requested_ep`, `active_ep`, `adapter`, `device_id`, `fallback_reason`, `crop`, `mask_coverage`, `decode_ms`, `inference_ms`, `composite_ms`, `encode_ms`, `total_ms`) to `app.log`.

---

## 4. YouTube Context VLM (`SmolVLM-500M` / `Qwen2.5-VL-3B`)

- **Input**: Top 6–8 heuristic/YuNet-scored candidate frames (resized to `512px` width) + video title + truncated description/chapters (max ~500 tokens).
- **Prompt Template Example (Frame Ranking + Bilingual Headline Generation)**:
  ```text
  System: You are a YouTube thumbnail strategist. Output valid JSON only.
  User:
  Video Title: "{title}"
  Language: "{id_or_en}"
  Context Summary: "{description_snippet}"
  Attached are {N} candidate video frames indexed 0..{N-1}.
  1) Rank the top 3 frame indices best suited for a high-CTR YouTube thumbnail (clear subject, emotion/action, strong contrast).
  2) Suggest 4 short punchy thumbnail headline texts (2-5 words each) in "{id_or_en}" language that match the video context without clickbait lies.
  Return JSON: {"top_frames": [int, int, int], "headlines": [string, string, string, string]}
  ```
- **Fallback**: If JSON parsing fails or VLM is not installed, fall back deterministically to heuristic sharpness/face rank + extracted title keywords.

[← Back to PRD Index](../README.md)
