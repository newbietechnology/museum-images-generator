# Model: Local AI Catalog, Licensing & Manifest Schema

| Field | Value |
| :--- | :--- |
| **Domain** | `model/` · [PRD Index](../README.md) |
| **Scope** | 100% local/offline principles, 11-model curated catalog, disk footprint, commercial-safe licensing policy, and `manifest.json` schema |

**Related docs**: [Inference Pipelines](./inference-pipelines.md) · [Hardware & Budgets](./hardware-and-budgets.md) · [Sidecars, Storage & Security](../backend/sidecars-storage-security.md) · [Settings Feature](../features/settings.md)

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
| **Erase / Inpaint** | LaMa ONNX (`Carve/LaMa-ONNX` `lama_fp32.onnx`, Opset 17) | ONNX | ~208 MB | Apache-2.0 | **Yes** | High-quality large-mask fill (replaces Opset 18 dynamo `lama.onnx` export). |
| **Erase / Inpaint** | LaMa Manga ONNX (`mayocream/lama-manga-onnx`) | ONNX | ~207 MB | Apache-2.0 | No (Variant) | Manga/illustration variant; falls back cleanly to CPU if DirectML rejects 5D `MatMul`. |
| **Erase / Inpaint** | MI-GAN | ONNX | ~30 MB | MIT | No (Light) | Fast, lightweight object removal on CPU/GPU (supported via import/custom catalog). |
| **YT Face Scoring** | YuNet (`face_detection_yunet`) | ONNX | ~0.3 MB | MIT | **Yes** | Bundled or tiny auto-download for expression/face framing score. |
| **YT Context VLM** | SmolVLM-500M-Instruct (or Moondream2) | GGUF (Q4_K_M) | ~350–450 MB | Apache-2.0 | **Yes** | Lightweight vision-language ranking & headline generation. |
| **YT Context VLM** | Qwen2.5-VL-3B-Instruct | GGUF (Q4_K_M) | ~2.1 GB | Qwen Research / Apache-2.0* | No (Quality) | Optional high-accuracy multilingual (`id`/`en`) VLM. *(Verify exact Qwen2.5-VL-3B Apache-2.0 license on HuggingFace repo before shipping.)* |
| **YT Transcript (P1)** | Whisper `tiny` / `base` | GGML / GGUF | ~75–145 MB | MIT | No (P1) | Optional audio context when video description is empty. |

> **Core Pack Footprint**: Default image-editing models (`BiRefNet-lite` + `realesr-general-x4v3` + `MI-GAN`) total **~215 MB** (well below the **< 500 MB** budget). Adding `YuNet` + `SmolVLM-500M` brings the full suite including YouTube VLM to **~565–665 MB**.

---

## 3. Model Licensing Rules

- **Strict Commercial-Safe Default Policy**: All default models must use permissive OSI-approved licenses (`MIT`, `Apache-2.0`, `BSD-3-Clause`).
- **Explicit Exclusion**: **Never ship or index `RMBG-1.4` or `RMBG-2.0`** (non-commercial license) while commercial/mixed distribution remains possible.
- **Verification Gate**: Verify exact license metadata for `Qwen2.5-VL-3B-Instruct` GGUF conversions before adding to production `manifest.json`.
- **UI Transparency**: Every entry in Model Manager renders its exact license string (`MIT`, `Apache-2.0`, `BSD-3-Clause`).

---

## 4. Model Manifest Schema (`src-tauri/resources/model_manifest.json`) & 3-Tier Sync Strategy

Because this repository is public, `src-tauri/resources/model_manifest.json` serves as the single source of truth for the curated model catalog and is auto-updated via a weekly GitHub Action (`.github/workflows/update-model-manifest.yml`) running `scripts/sync_model_manifest.mjs`. The sync script combines stable pinned default seeds (`scripts/model_sources.json`) with dynamic Hugging Face Hub API discovery (`https://huggingface.co/api/models`) across `upscale`, `remove_bg`, `erase_object`, `yt_face_scoring`, and `yt_context_vlm`, enforcing the OSI-permissive license allowlist (excluding `RMBG-1.4` / `RMBG-2.0`), a `<= 2 GiB` desktop size cap (`min_ram_mb <= 4096`), SHA-256 deduplication, and mandatory 64-char hex LFS SHA-256 verification (skipping unverified candidates) before opening a Pull Request (never auto-pushing to `main`).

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
- **`models[].license`** *(required OSI-permissive allowlist)*: Must be one of `MIT`, `Apache-2.0`, `BSD-3-Clause`; non-commercial models (`RMBG-1.4`, `RMBG-2.0`) are strictly rejected.

[← Back to PRD Index](../README.md)
