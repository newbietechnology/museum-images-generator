# Backend: Sidecars, Model/Config Storage, Runtime Hooks & Security

| Field | Value |
| :--- | :--- |
| **Domain** | `backend/` · [PRD Index](../README.md) |
| **Scope** | `ort_runtime`/`vlm_runtime` integration hooks, `yt-dlp`/LGPL `ffmpeg` sidecar hygiene, `model_manager.rs`, `config_store.rs`, and Tauri security capabilities/CSP |

**Related docs**: [Model Catalog & Licensing](../model/catalog-and-licensing.md) · [Inference Pipelines](../model/inference-pipelines.md) · [Hardware & Budgets](../model/hardware-and-budgets.md) · [YouTube Thumbnail Feature](../features/youtube-thumbnail.md) · [Settings Feature](../features/settings.md)

---

## 1. Inference & VLM Runtimes (Backend Integration Overview)

- **`ort_runtime.rs`**: Caches loaded `ort::Session` instances keyed by `(model_id, execution_provider)`. Selects **DirectML → CPU** automatically on Windows (`Auto` mode) and unloads idle sessions after a configurable timeout (default `120s`) or memory pressure.
- **`vlm_runtime.rs`**: Runs quantized GGUF Vision-Language Models via `llama.cpp` (`llama-cpp-2` crate or managed `llama-server` sidecar) solely during `/thumbnail` analysis, then unloads the context immediately when done.
- *Full model specs, pre/post-processing, tiling, and prompt templates are detailed in [Inference Pipelines](../model/inference-pipelines.md) and [Model Catalog & Licensing](../model/catalog-and-licensing.md).*

---

## 2. Sidecar Orchestration & Temp Hygiene (`services/sidecar_yt.rs`)

- **Configuration**: Register `yt-dlp` and an **LGPL-compiled `ffmpeg`** (without `--enable-gpl` codecs) under `bundle.externalBin` in `tauri.conf.json` using `tauri-plugin-shell`.
- **Temp Directory Hygiene**: Each `/thumbnail` session creates an isolated UUID directory under `app_cache_dir/yt_sessions/<uuid>/`. A `Drop` guard + session cleanup hook deletes the downloaded `<= 720p` video file immediately on completion, cancellation, error, or app shutdown.
- **Sidecar Updating**: `update_ytdlp` runs `yt-dlp -U` (or fetches verified binary release into writable app data bin folder so updates work without admin elevation in `Program Files`).

---

## 3. Model Manager, Runtime Extension Packs & Config Persistence

- **Model Manager (`model_manager.rs`)**: Reads embedded/updatable `manifest.json` catalog, downloads weights with `reqwest` streaming (`Range` header resume support), computes streaming **SHA-256** (`sha2` crate), and verifies checksum before promoting `.part` into the canonical `model_storage_dir`.
- **Canonical `model_storage_dir` Single Source of Truth**: `settings.json` (`model_storage_dir`) is locked as the **single canonical base path** for storing downloaded AI models and resolving model files during rendering (`model_manager.rs`, `ort_runtime.rs`, and `vlm_runtime.rs`). When `model_storage_dir` is unset, it defaults to `$APPDATA/models/`; changing the folder via Settings → Model (**Change Folder**) migrates or re-indexes models and updates `settings.json` atomically.
- **Runtime Manager (`runtime_manager.rs`)**: Manages third-party downloadable runtime extension packs (`CPU llama.cpp`, `ROCm llama.cpp`, `Vulkan llama.cpp`, `CUDA llama.cpp`) across `Stable` and `Beta` update channels, runs the host `GPU survey` and CPU architecture/SIMD (`x86_64`, `AVX`, `AVX2`) + RAM/VRAM probe, and enforces mandatory **SHA-256 verification before archive extraction or binary execution** (deleting tampered `.part`/archives immediately on mismatch). Verified packs are installed into isolated versioned folders under `$APPDATA/runtimes/<runtime_id>/<version>/`.
- **Config Persistence (`config_store.rs`)**: Stores `settings.json` atomically in `app.path().app_config_dir()` (theme, locale, font size, execution provider, canonical `model_storage_dir`, active runtime selection, runtime auto-update toggle & update channel, default output dir, suffix pattern, max concurrent jobs, recent history metadata).

---

## 4. Security, Capabilities & `tauri.conf.json` Hardening

- **Capabilities (`src-tauri/capabilities/default.json`)**: Currently uses broad defaults (`fs:default`, `dialog:default`, `opener:default`). Harden to least privilege:
  - Scope `fs` access strictly to `$APPDATA/**`, `$APPCACHE/**`, `$APPCONFIG/**`, and paths explicitly granted by user interaction via `tauri-plugin-dialog` / drag-and-drop.
  - Add scoped `shell:allow-execute` permissions strictly for the `yt-dlp` and `ffmpeg` sidecar names.
- **Content Security Policy (`src-tauri/tauri.conf.json`)**: Currently `"csp": null`. Configure an explicit strict CSP allowing `self`, `asset:` / `http://asset.localhost` (for `convertFileSrc` image previews), and `ipc:` while blocking arbitrary remote scripts.

[← Back to PRD Index](../README.md)
