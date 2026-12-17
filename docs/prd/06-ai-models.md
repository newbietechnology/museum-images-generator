# 06 — Local AI Models & Inference Architecture

| Field | Value |
| :--- | :--- |
| **Module** | `06-ai-models` |
| **Version** | 0.1 |
| **Status** | Draft |
| **Owner Role** | AI / Rust Lead |
| **Last Updated** | 2026-12-17 |

**Purpose & Audience**: Specifies the local-only AI model catalog, pre/post-processing pipelines, tiled inference math, GGUF VLM prompting, DirectML/CPU execution provider fallback, performance budgets, licensing compliance rules, and the Model Manifest schema. Intended for AI/ML and Rust Engineers.

**Related documents**: [README Index](./README.md) · [02 Features](./02-features.md) · [05 Backend (Rust)](./05-backend-rust.md) · [07 Testing, QA & CI/CD](./07-testing-qa-cicd.md) · [ROADMAP](./ROADMAP.md) · [09 Risks & Dependencies](./09-risks-dependencies.md)

---

## 1. AI Architecture Principles

1. **100% Local / Offline Inference**: Every neural network runs locally via ONNX Runtime (`ort`) or `llama.cpp` (GGUF). No cloud AI endpoints, telemetry, or external API keys exist.
2. **On-Demand Downloads**: Zero model weights ship inside the installer (`< 40 MB`). Models are downloaded per feature in Settings (`/settings`) or via inline prompts (`ModelRequiredBanner`) and verified via SHA-256.
3. **Graceful Degradation**: Every AI feature defaults to a lightweight model capable of running on an 8 GB RAM CPU-only Windows laptop, while exposing optional higher-quality models for users with GPUs or extra disk space.

---

## 2. Curated Local AI Model Catalog (v1.0)

| Feature | Model Name | Format | Approx. Size | License | Default? | Notes |
| :--- | :--- | :--- | :---: | :--- | :---: | :--- |
| **Remove BG** | BiRefNet-lite (dynamic/512–1024) | ONNX (FP16/INT8) | ~180 MB | MIT | **Yes** | High accuracy on hair/edges; commercially safe. |
| **Remove BG** | IS-Net (`isnet-general-use`) / U²-Net-p | ONNX | ~45–170 MB | Apache-2.0 / MIT | No (Light) | Fast CPU fallback for low-RAM machines. |
| **Upscale** | `realesr-general-x4v3` | ONNX (FP16) | ~5 MB | BSD-3-Clause | **Yes** | Ultra-light, fast 2x/4x general photo enhancement. |
| **Upscale** | `RealESRGAN_x4plus` | ONNX (FP16) | ~67 MB | BSD-3-Clause | No (Quality) | Richer texture detail; higher compute cost. |
| **Upscale** | `RealESRGAN_x4plus_anime_6B` | ONNX (FP16) | ~18 MB | BSD-3-Clause | No (P1) | Optimized for illustrations, anime, and vector-like art. |
| **Erase / Inpaint** | MI-GAN | ONNX | ~30 MB | MIT | **Yes** | Fast, lightweight object removal on CPU/GPU. |
| **Erase / Inpaint** | LaMa (Large Mask Inpainting) | ONNX | ~200 MB | Apache-2.0 | No (Quality) | Superior structural fill for large erased areas. |
| **YT Face Scoring** | YuNet (`face_detection_yunet`) | ONNX | ~0.3 MB | MIT | **Yes** | Bundled or tiny auto-download for expression/face framing score. |
| **YT Context VLM** | SmolVLM-500M-Instruct (or Moondream2) | GGUF (Q4_K_M) | ~350–450 MB | Apache-2.0 | **Yes** | Lightweight vision-language ranking & headline generation. |
| **YT Context VLM** | Qwen2.5-VL-3B-Instruct | GGUF (Q4_K_M) | ~2.1 GB | Qwen Research / Apache-2.0* | No (Quality) | Optional high-accuracy multilingual (`id`/`en`) VLM. *(Verify exact Qwen2.5-VL-3B Apache-2.0 license on HuggingFace repo before shipping.)* |
| **YT Transcript (P1)** | Whisper `tiny` / `base` | GGML / GGUF | ~75–145 MB | MIT | No (P1) | Optional audio context when video description is empty. |

> **Core Pack Footprint**: Default image-editing models (`BiRefNet-lite` + `realesr-general-x4v3` + `MI-GAN`) total **~215 MB** (well below the **< 500 MB** budget). Adding `YuNet` + `SmolVLM-500M` brings the full suite including YouTube VLM to **~565–665 MB**.

---

## 3. Pre- & Post-Processing Specifications

### Remove Background (`BiRefNet-lite` / `IS-Net`)
- **Input**: Resize aspect-preserving or letterbox/square to model's target (`1024×1024` or `512×512` dynamic/light), RGB float32 normalized with ImageNet mean `[0.485, 0.456, 0.406]` and std `[0.229, 0.224, 0.225]`, NCHW layout.
- **Output**: Single-channel probability mask `[1, 1, H, W]` → sigmoid/clamp `[0, 1]` → bilinear/Lanczos resize back to original source dimensions → apply as alpha channel (plus optional edge feather/decontamination in `P1`).

### Upscale (`Real-ESRGAN`)
- **Input**: RGB float32 normalized to `[0.0, 1.0]`, NCHW.
- **Tiled Inference**: Split image into `256×256` (CPU/low VRAM) or `512×512` (GPU) tiles with `16–32px` overlap padding. Run 4x inference per tile, discard edge padding, blend overlaps linearly, and check `CancellationToken` between tiles. For `2x` output, downsample 4x output via `Lanczos3`.
- **Alpha Handling**: If source image has alpha, upscale RGB via Real-ESRGAN and alpha channel via `Lanczos3`, then recombine.

### Erase / Inpaint (`MI-GAN` / `LaMa`)
- **Input**:
  - `MI-GAN`: Crops bounding box around painted mask with context margin (e.g., `512×512` patch), passes normalized RGB `[-1, 1]` (or `[0, 1]` per ONNX export spec) + binary mask (`0`/`1`), composites output patch back with feathered mask edge to preserve untouched pixels at 100% fidelity.
  - `LaMa`: Pads/resizes image + binary mask to multiples of `8` (or `512×512` for fixed-shape ONNX) and blends masked region back onto full-resolution source.

### YouTube Context VLM (`SmolVLM-500M` / `Qwen2.5-VL-3B`)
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

---

## 4. Execution Providers & Fallback Flow

```mermaid
flowchart TD
    START["Load Inference Request (Settings EP Mode)"] --> CHECK{"Settings EP Choice?"}
    CHECK -- "CPU Only" --> CPU["Initialize ort::Session with CPU EP"]
    CHECK -- "Auto or DirectML" --> DML["Try ort::Session with DirectML (Windows GPU)"]
    DML --> OK{"Init & Warmup Success?"}
    OK -- Yes --> RUN["Run Inference on DirectML"]
    OK -- "No (Driver / OOM Error)" --> FALLBACK["Log Warning + Fallback to CPU EP"]
    FALLBACK --> RUN_CPU["Run Inference on CPU"]
    RUN -- "Runtime GPU Error" --> FALLBACK
```

- **Session Caching & Unloading**: Keep at most 1–2 active `ort::Session` models resident in RAM; unload automatically after `120s` idle or before loading `llama.cpp` VLM so peak RAM stays manageable on 8 GB laptops.

---

## 5. Performance Budgets

| Operation | Reference Hardware Target (Windows 10/11, 4-core CPU, 8–16 GB RAM) | DirectML GPU Target |
| :--- | :---: | :---: |
| **Remove BG** (`1024×1024`, `BiRefNet-lite`) | `< 3.0s` | `< 1.0s` |
| **Upscale 2x** (`512px → 1024px`, `realesr-general-x4v3`) | `< 5.0s` | `< 1.5s` |
| **Inpaint** (`1024×1024`, `MI-GAN`) | `< 2.5s` | `< 0.8s` |
| **YouTube E2E Analysis** (10-min video, 720p + extraction + YuNet + `SmolVLM-500M`) | `< 45s` (incl. download) | `< 30s` |

---

## 6. Model Licensing Rules

- **Strict Commercial-Safe Default Policy**: All default models must use permissive OSI-approved licenses (`MIT`, `Apache-2.0`, `BSD-3-Clause`).
- **Explicit Exclusion**: **Never ship or index `RMBG-1.4` or `RMBG-2.0`** (non-commercial license) while commercial/mixed distribution remains possible.
- **Verification Gate**: Verify exact license metadata for `Qwen2.5-VL-3B-Instruct` GGUF conversions before adding to production `manifest.json`.
- **UI Transparency**: Every entry in Model Manager renders its exact license string (`MIT`, `Apache-2.0`, `BSD-3-Clause`).

---

## 7. Model Manifest Schema (`manifest.json`)

```json
{
  "manifest_version": 1,
  "models": [
    {
      "id": "birefnet-lite",
      "name": "BiRefNet-lite",
      "feature": "remove_bg",
      "version": "1.0.0",
      "format": "onnx",
      "url": "https://huggingface.co/.../birefnet-lite-fp16.onnx",
      "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
      "size_bytes": 188743680,
      "license": "MIT",
      "default": true,
      "min_ram_mb": 4096
    }
  ]
}
```

---

## Tasks

- AI/ML tasks across `M2`, `M3`, `M4`: [ROADMAP.md](./ROADMAP.md) (filter `AI` area tasks: `M2-AI-01`..`M2-AI-03`, `M3-AI-01`..`M3-AI-03`, `M4-AI-01`..`M4-AI-03`).

[← Back to index](./README.md)
