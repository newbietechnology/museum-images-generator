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

## 3. Model Manager & Config Persistence

- **Model Manager (`model_manager.rs`)**: Reads embedded/updatable `manifest.json` catalog, downloads weights with `reqwest` streaming (`Range` header resume support), computes streaming **SHA-256** (`sha2` crate), and verifies checksum before promoting `.part` to final model path.
- **Config Persistence (`config_store.rs`)**: Stores `settings.json` in `app.path().app_config_dir()` (theme, locale, execution provider, model folder path, default output dir, suffix pattern, max concurrent jobs, recent history metadata).

---

## 4. Security, Capabilities & `tauri.conf.json` Hardening

- **Capabilities (`src-tauri/capabilities/default.json`)**: Currently uses broad defaults (`fs:default`, `dialog:default`, `opener:default`). Harden to least privilege:
  - Scope `fs` access strictly to `$APPDATA/**`, `$APPCACHE/**`, `$APPCONFIG/**`, and paths explicitly granted by user interaction via `tauri-plugin-dialog` / drag-and-drop.
  - Add scoped `shell:allow-execute` permissions strictly for the `yt-dlp` and `ffmpeg` sidecar names.
- **Content Security Policy (`src-tauri/tauri.conf.json`)**: Currently `"csp": null`. Configure an explicit strict CSP allowing `self`, `asset:` / `http://asset.localhost` (for `convertFileSrc` image previews), and `ipc:` while blocking arbitrary remote scripts.

[← Back to PRD Index](../README.md)
