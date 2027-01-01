# Model: Pre- & Post-Processing Inference Pipelines & VLM Prompts

| Field | Value |
| :--- | :--- |
| **Domain** | `model/` · [PRD Index](../README.md) |
| **Scope** | Tensor normalization, tiling math, mask compositing, GGUF VLM blueprint/edit/title prompts, face harmonization, and optional `P1` generative pipeline (`<= 6 GB` VRAM) |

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

## 4. YouTube Context VLM (`SmolVLM-500M` / `SmolVLM2-2.2B` / `Qwen3-VL-2B` / `Qwen3-VL-4B`)

- **Input**: Top 6–10 heuristic/YuNet-scored scanned frames (resized to `512px` width) + video title + truncated description/chapters + condensed YouTube captions excerpt (max ~500 tokens; no local audio transcription) + optional user **Custom Instructions** + requested output count `N` (`1`–`10`) + `has_custom_face` boolean.
- **Prompt Template A — Multi-Output Thumbnail Blueprints (`process 4`)**:
  ```text
  System: You are a YouTube thumbnail strategist. Output valid JSON only.
  User:
  Video Title: "{title}"
  Language: "{id_or_en}"
  Context & Captions Summary: "{context_snippet}"
  Custom Instructions: "{custom_instructions_or_none}"
  Custom User Face Provided: {true_or_false}
  Requested Variants: {N}
  Attached are {K} candidate video frames indexed 0..{K-1}.
  Return JSON with exactly {N} distinct thumbnail blueprints:
  {
    "concepts": [
      {
        "frame_index": int,
        "headline": "2-5 punchy words in {id_or_en}",
        "template_id": "bold_left | bold_right | split_reaction | center_drama",
        "face_placement": "left | right | none",
        "color_grade": "vibrant | cinematic_warm | high_contrast | cool_tech",
        "accent_hex": "#RRGGBB"
      }
    ]
  }
  ```
- **Prompt Template B — `Edit With AI` & `Generate Video Title` (`Edit`)**:
  - `Edit With AI`: Receives the active thumbnail blueprint JSON + current rendered preview (`512px`) + user refinement prompt, returning a mutated blueprint JSON (updated headline, layout, face placement/scale, color grade, or aspect-ratio framing for `16:9`/`9:16`).
  - `Generate Video Title`: Receives video context + active thumbnail headline/preview, returning 3–5 high-CTR YouTube video title candidates in `{id_or_en}`.
- **Fallback & Unload**: Unload `llama.cpp` context immediately upon response or cancel so VRAM is freed before face cutout/upscale/rendering. If JSON parsing fails or no VLM is installed, fall back deterministically to top-`N` heuristic/YuNet frames + template rotation + extracted title/chapter headlines.

---

## 5. User Face Harmonization & Optional `P1` Generative Mode (`<= 6 GB` VRAM)

- **Default v1.0 Face Integration & Harmonization (Zero New Runtime, `<= 1.2 GB` VRAM)**:
  1. **Cutout (`BiRefNet-lite` / `IS-Net`, ONNX)**: Segment user face/portrait photo (`JPEG`/`PNG`/`WebP`) with clean hair/shoulder alpha matte; unload session if memory-constrained.
  2. **Quality Recovery (`RealPLKSR x2/x4` or `realesr-general-x4v3`, ONNX)**: Upscale low-resolution face crops so cutout resolution matches target canvas (`1280×720` or `720×1280`) before compositing.
  3. **Deterministic Rust Harmonization (`0 GB` VRAM, `< 50 ms`)**:
     - Sample target background frame's ambient color temperature and luminance percentiles around the chosen `face_placement` region.
     - Apply **CIELAB / Reinhard color & luminance transfer** (blended at `0.45–0.65` strength to preserve natural skin tones while removing warm/cool cast mismatch), shadow/highlight contrast matching, subtle directional rim-light matching the scene key light, and `1–2 px` edge-decontaminated feathered alpha compositing.
  4. **Deterministic Multi-Variant Render**: Render all `N` blueprints into `1280×720` preview/export rasters (and editable Konva layer trees for `Edit`).
- **Optional `P1` Advanced Generative Mode (`FLUX.2-klein-4B` GGUF via `stable-diffusion.cpp`, `<= 6 GB` VRAM)**:
  - Runs strictly **after** `llama.cpp` VLM and ONNX sessions are unloaded (`ensure_clean_vram_before_sd` + shared `runtime_manager.vram_gate()`).
  - Uses curated `unsloth/FLUX.2-klein-4B-GGUF` (`flux-2-klein-4b-Q4_K_M.gguf`, **Apache-2.0**) with SHA-256-verified companions `Qwen/Qwen3-4B-GGUF` (`Qwen3-4B-Q4_K_M.gguf`, `--llm`) and `Comfy-Org/flux2-klein-4B` (`flux2-vae.safetensors`, `--vae`), invoking `sd-cli.exe` (`leejet/stable-diffusion.cpp` `master-1352-400a530`, `MIT`) with `--steps 4|6`, `--cfg-scale 1.0`, `--sampling-method euler`, `--vae-tiling`, `--offload-to-cpu`, and `--mmap` to keep peak VRAM within `4.8–5.8 GB` (`<= 6 GB`).
  - **Runtime Ranking & Fallback (`runtime_manager.rs` & `sd_runtime.rs`)**: On Windows AMD GPUs, automatic `stable_diffusion` ranking prefers self-contained `Vulkan` (`sd-cpp-vulkan-win-x64`) over `ROCm` (`sd-cpp-rocm-win-x64`) unless `rocblas.dll`/`hipblas.dll` is present in the ROCm pack. If an explicitly selected GPU pack (`ROCm`/`CUDA`) fails at launch/loader time (e.g., Windows `0xC0000135` / `STATUS_DLL_NOT_FOUND`), `sd_runtime` automatically falls back to an installed `Vulkan` pack before falling back to `CPU` (`sd-cpp-cpu-win-x64`), returning `ErrGpuExecution` with the actual failing pack ID and exit code/stderr summary only if no fallback succeeds.
  - Accepts selected video frame + optional harmonized user face reference (`-r`) + VLM/masked prompt to synthesize or re-edit pixels (`process 4` & `Edit With AI`); in masked `Edit With AI`, composites generated pixels strictly inside the feathered 1:1 logical brush/marquee mask over the base frame (`composite_masked_edit_rgb`) while preserving unselected pixels and Konva vector headline typography.

[← Back to PRD Index](../README.md)
