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

## 3. Erase / Inpaint (`MI-GAN` / `LaMa`)

- **Input**:
  - `MI-GAN`: Crops bounding box around painted mask with context margin (e.g., `512×512` patch), passes normalized RGB `[-1, 1]` (or `[0, 1]` per ONNX export spec) + binary mask (`0`/`1`), composites output patch back with feathered mask edge to preserve untouched pixels at 100% fidelity.
  - `LaMa`: Pads/resizes image + binary mask to multiples of `8` (or `512×512` for fixed-shape ONNX) and blends masked region back onto full-resolution source.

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
