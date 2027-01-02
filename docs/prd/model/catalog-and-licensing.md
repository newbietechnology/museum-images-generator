# Model: Local AI Catalog, Licensing & Manifest Schema

| Field | Value |
| :--- | :--- |
| **Domain** | `model/` · [PRD Index](../README.md) |
| **Scope** | 100% local/offline principles, curated OSI-permissive model catalog (`<= 6 GB` GPU VRAM budget), disk footprint, commercial-safe licensing policy, and `manifest.json` schema |

**Related docs**: [Inference Pipelines](./inference-pipelines.md) · [Hardware & Budgets](./hardware-and-budgets.md) · [Sidecars, Storage & Security](../backend/sidecars-storage-security.md) · [Settings Feature](../features/settings.md)

---

## 1. AI Architecture Principles

1. **100% Local / Offline Inference**: Every neural network runs locally via ONNX Runtime (`ort`), `llama.cpp` (GGUF), or optional `P1` `stable-diffusion.cpp` (GGUF). No cloud AI endpoints, telemetry, or external API keys exist.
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
| **Erase / Inpaint** | LaMa ONNX (`Carve/LaMa-ONNX` `lama_fp32.onnx`, Opset 17) | ONNX | ~208 MB | Apache-2.0 | **Yes** | High-quality large-mask fill (replaces Opset 18 dynamo `lama.onnx` export). |
| **Erase / Inpaint** | LaMa Manga ONNX (`mayocream/lama-manga-onnx`) | ONNX | ~207 MB | Apache-2.0 | No (Variant) | Manga/illustration variant; falls back cleanly to CPU if DirectML rejects 5D `MatMul`. |
| **Erase / Inpaint** | MI-GAN | ONNX | ~30 MB | MIT | No (Light) | Fast, lightweight object removal on CPU/GPU (supported via import/custom catalog). |
| **YT Face Scoring** | YuNet (`opencv/face_detection_yunet`) | ONNX | ~0.23 MB | MIT | **Yes** | `< 0.1 GB` VRAM; fast expression/face framing score. |
| **YT Context VLM** | SmolVLM-500M-Instruct (`ggml-org/SmolVLM-500M-Instruct-GGUF`) | GGUF (`Q8_0`) | ~437 MB | Apache-2.0 | **Yes** | `~1.0–1.5 GB` VRAM; ultra-light CPU/iGPU default for ranking, N blueprints & headlines. |
| **YT Context VLM** | SmolVLM2-2.2B-Instruct (`ggml-org/SmolVLM2-2.2B-Instruct-GGUF`) | GGUF (`Q4_K_M` + `mmproj`) | ~1.1 GB | Apache-2.0 | No (Recommended Video) | `~2.5–3.5 GB` VRAM; video-native multi-frame VLM within `<= 6 GB` VRAM. |
| **YT Context VLM** | Qwen3-VL-2B-Instruct (`Qwen/Qwen3-VL-2B-Instruct-GGUF`) | GGUF (`Q4_K_M` + `mmproj Q8_0`) | ~1.56 GB | Apache-2.0 | No (Recommended `id`/`en`) | `~3.0–4.5 GB` VRAM; strong bilingual (`id`/`en`) blueprint, `Edit With AI`, and title generation. |
| **YT Context VLM** | Qwen3-VL-4B-Instruct (`Qwen/Qwen3-VL-4B-Instruct-GGUF`) | GGUF (`Q4_K_M` + `mmproj Q8_0`) | ~3.1 GB | Apache-2.0 | No (Quality `6 GB`) | `~4.8–5.8 GB` VRAM (bounded context); optional high-accuracy tier for 6 GB+ GPUs. |
| **YT Generative Mode (P1)** | FLUX.2-klein-4B (`unsloth/FLUX.2-klein-4B-GGUF` `flux-2-klein-4b-Q4_K_M.gguf` + companions `Qwen/Qwen3-4B-GGUF` `Qwen3-4B-Q4_K_M.gguf` & `Comfy-Org/flux2-klein-4B` `flux2-vae.safetensors`) | GGUF (`Q4_K_M`) via `stable-diffusion.cpp` (`master-1352-400a530`) | ~5.06 GiB total (`2.43` + `2.33` + `0.32` GiB) | Apache-2.0 | Yes (`yt_generative`, optional) | `~4.8–5.8 GB` VRAM sequential peak with `--vae-tiling --offload-to-cpu --mmap`; `ModelManager` downloads, SHA-256 verifies, gates `Installed` status, migrates, and deletes primary + companions as a single unit. |

> *Note: Local `whisper.cpp` (`yt_transcript`) audio transcription packs and models were removed from the runtime and model manifests; `/thumbnail` context uses YouTube title, description, chapters, and captions.*

> **Core Pack Footprint**: Default image-editing models (`BiRefNet-lite` + `realesr-general-x4v3` + `MI-GAN`) total **~215 MB** (well below the **< 500 MB** budget). Adding `YuNet` + `SmolVLM-500M` brings the full suite including YouTube VLM to **~565–665 MB**.

---

## 3. Model Licensing Rules

- **Strict Commercial-Safe Default Policy**: All default models must use permissive OSI-approved licenses (`MIT`, `Apache-2.0`, `BSD-3-Clause`).
- **Explicit Exclusions**: **Never ship or index** non-commercial or research-restricted models:
  - **`RMBG-1.4` / `RMBG-2.0`** (non-commercial license)
  - **`Qwen2.5-VL-3B-Instruct`** (verified under *Qwen Research License Agreement*, not Apache-2.0 — replaced by Apache-2.0 `Qwen3-VL-2B` / `Qwen3-VL-4B` & `SmolVLM2-2.2B`)
  - **`ZHKKKe/Harmonizer`** (CC BY-NC-SA 4.0 non-commercial — face harmonization uses deterministic Rust CIELAB/Reinhard color & exposure matching instead)
- **VRAM & Multi-File Gate**: Every `/thumbnail` model pack must stay strictly within **<= 6 GB GPU VRAM** when run sequentially with unload-after-stage guarantees. Multi-file packs (e.g., GGUF + `mmproj`, or `FLUX.2-klein-4B` + pruned `Qwen3-4B` encoder + VAE) must pin per-file SHA-256 checksums before promotion.
- **UI Transparency**: Every entry in Model Manager renders its exact license string (`MIT`, `Apache-2.0`, `BSD-3-Clause`).

---

## 4. Model Manifest Schema (`src-tauri/resources/model_manifest.json`) & 3-Tier Sync Strategy

Because this repository is public, `src-tauri/resources/model_manifest.json` serves as the single source of truth for the curated model catalog and is auto-updated via a weekly GitHub Action (`.github/workflows/update-model-manifest.yml`) running `scripts/sync_model_manifest.mjs`. The sync script combines stable pinned default seeds (`scripts/model_sources.json`, including `flux2-klein-4b-q4km` with verified `companions`) with dynamic Hugging Face Hub API discovery (`https://huggingface.co/api/models`) across `upscale`, `remove_bg`, `erase_object`, `yt_face_scoring`, and `yt_context_vlm`, enforcing the OSI-permissive license allowlist (excluding `RMBG-1.4` / `RMBG-2.0`), a `<= 2 GiB` desktop size cap (`<= 3 GiB` per file for `yt_generative` via `feature_max_size_bytes`), SHA-256 deduplication, and mandatory 64-char hex LFS SHA-256 verification on both primary and companion files (skipping unverified candidates) before opening a Pull Request (never auto-pushing to `main`).

### 3-Tier Manifest Loading Strategy (`services/model_manager/manifest.rs`)

1. **Embedded Fallback**: `src-tauri/resources/model_manifest.json` compiled into the Rust binary via `include_str!` so first-run and 100% offline launches always have a verified catalog.
2. **Local Cache**: `$APPDATA/models/manifest_cache.json` — loaded automatically when present, schema-valid, license/SHA-256 compliant, and carrying a newer `manifest_version` than the embedded fallback.
3. **Public Remote Sync**: Unauthenticated raw fetch from `https://raw.githubusercontent.com/newbietechnology/museum-images-generator/main/src-tauri/resources/model_manifest.json` (no auth token or backend server required). On success, validates schema, license allowlist, and SHA-256 format before atomically updating `$APPDATA/models/manifest_cache.json`.

### Schema

```json
{
  "manifest_version": 1,
  "updated_at": "2026-12-25T00:00:00Z",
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

- **`manifest_version`** *(integer, monotonic)*: Incremented whenever model entries change so clients only promote newer cached/remote manifests.
- **`updated_at`** *(ISO-8601 UTC string)*: Timestamp of the last manifest update.
- **`models[].sha256`** *(required 64-char lowercase hex)*: Mandatory digest verified against downloaded `.part` files before atomic promotion.
- **`models[].companions`** *(optional array of `{ filename, url, sha256, size_bytes }`)*: Companion weights downloaded/verified alongside the primary file (e.g., `Qwen3-4B-Q4_K_M.gguf` and `flux2-vae.safetensors` for `flux2-klein-4b-q4km`). Each companion enforces safe filename validation (no path traversal), `https://` URL, positive `size_bytes`, and 64-char lowercase hex SHA-256; `ModelInfo.size_bytes` reports combined primary + companion bytes, and `Installed` status requires all files on disk.
- **`models[].license`** *(required OSI-permissive allowlist)*: Must be one of `MIT`, `Apache-2.0`, `BSD-3-Clause`; non-commercial models (`RMBG-1.4`, `RMBG-2.0`) are strictly rejected.

[← Back to PRD Index](../README.md)
