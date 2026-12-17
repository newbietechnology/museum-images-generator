# 05 — Backend Architecture (Tauri 2 & Rust)

| Field | Value |
| :--- | :--- |
| **Module** | `05-backend-rust` |
| **Version** | 0.1 |
| **Status** | Draft |
| **Owner Role** | Backend / Rust Lead |
| **Last Updated** | 2026-12-17 |

**Purpose & Audience**: Defines the Rust/Tauri 2 backend architecture, module layout, IPC command catalog, async job queue, event contracts, image codec pipeline, sidecar orchestration, Model Manager, config persistence, error model, security capabilities, and Cargo dependencies. Intended for Rust Backend Engineers and Full-Stack Engineers.

**Related documents**: [README Index](./README.md) · [02 Features](./02-features.md) · [04 Frontend (Svelte)](./04-frontend-svelte.md) · [06 AI Models](./06-ai-models.md) · [07 Testing, QA & CI/CD](./07-testing-qa-cicd.md) · [ROADMAP](./ROADMAP.md)

---

## 1. Architecture Principles & System Diagram

1. **No Bundled AI Weights**: Installer stays `< 40 MB`; models download on demand via `reqwest` with SHA-256 verification.
2. **Rust-Native Processing & Inference**: Image I/O, compression, format conversion, ONNX Runtime (`ort`), and local VLM (`llama.cpp`) all execute in Rust background threads.
3. **Isolated Sidecars**: `yt-dlp` and LGPL `ffmpeg` run as managed Tauri external binaries (`externalBin`) with cancellation support and automatic temp cleanup.

```mermaid
flowchart TD
    UI["Svelte 5 UI (Routes, Konva Canvas, Paraglide i18n)"]
    IPC["Tauri 2 IPC (Commands + job://progress Events)"]
    QUEUE["Rust Job Queue & Cancellation Manager"]
    IMG["Rust Image Services (image, mozjpeg, oxipng, libwebp, ravif)"]
    ORT["ONNX Runtime via ort Crate (DirectML GPU / CPU)"]
    LLM["llama.cpp Runtime (GGUF Vision-Language Model)"]
    MOD["Model Manager (reqwest Download, SHA-256 Verify, Registry)"]
    SIDE["Managed Sidecars (yt-dlp, LGPL ffmpeg)"]
    FS["Local Filesystem (AppData Models, Temp Dir, User Output)"]

    UI <--> IPC
    IPC --> QUEUE
    IPC --> MOD
    QUEUE --> IMG
    QUEUE --> ORT
    QUEUE --> LLM
    QUEUE --> SIDE
    IMG --> FS
    ORT --> FS
    LLM --> FS
    MOD --> FS
    SIDE --> FS
```

---

## 2. Backend Module Layout (`src-tauri/src/`)

Aligning with the existing folders in `src-tauri/src/`:

```text
src-tauri/src/
├── lib.rs                      # Tauri Builder, managed state registration, invoke_handler
├── main.rs                     # Desktop entrypoint
├── commands/
│   ├── mod.rs
│   ├── jobs.rs                 # enqueue_job, cancel_job, list_jobs
│   ├── image_ops.rs            # get_image_info, preview generation
│   ├── ai_ops.rs               # Direct AI capability checks / hardware probe
│   ├── thumbnail.rs            # yt_fetch_metadata, yt_download_official_thumbnail
│   ├── models.rs               # list_models, download_model, cancel_model_download, delete_model, set_default_model, import_model
│   └── settings.rs             # get_settings, update_settings, get_hardware_info, clear_cache, update_ytdlp
├── services/
│   ├── mod.rs
│   ├── job_queue.rs            # Tokio semaphore + Rayon blocking workers + CancellationToken
│   ├── compress.rs             # mozjpeg, oxipng, libwebp, ravif pipelines + EXIF strip + resize
│   ├── convert.rs              # Cross-format conversion, alpha fill, multi-res ICO builder
│   ├── ort_runtime.rs          # ONNX Runtime session cache, DirectML -> CPU fallback, idle unload
│   ├── vlm_runtime.rs          # llama.cpp GGUF VLM inference for frame ranking & headlines
│   ├── sidecar_yt.rs           # yt-dlp & LGPL ffmpeg wrappers + temp video hygiene
│   ├── model_manager.rs        # Manifest registry, resumable reqwest download, SHA-256 verify
│   └── config_store.rs         # Atomic JSON config read/write in app_config_dir
└── model/
    ├── mod.rs
    ├── provider.rs             # Repurposed from cloud provider stub -> ExecutionProvider & HardwareInfo structs
    ├── catalog.rs              # ModelManifest, ModelEntry, ModelStatus DTOs
    ├── job.rs                  # JobKind, JobRequest, JobProgressEvent, JobHandle
    ├── settings.rs             # AppSettings, OutputConfig, ThemeMode, Locale
    └── error.rs                # Typed AppError enum with serde error_code mapping
```

---

## 3. Tauri IPC Command Catalog

| Command | Parameters | Returns | Emits Events |
| :--- | :--- | :--- | :--- |
| `enqueue_job` | `kind: JobKind, payload: JobPayload` | `JobHandle { job_id }` | `job://progress` |
| `cancel_job` | `job_id: String` | `bool` | `job://progress` (`cancelled`) |
| `list_jobs` | *(none)* | `Vec<JobSummary>` | — |
| `get_image_info` | `path: String` | `ImageInfo { width, height, format, size_bytes, has_alpha, preview_path }` | — |
| `list_models` | *(none)* | `Vec<ModelInfo>` | — |
| `download_model` | `model_id: String` | `()` | `model://download-progress` |
| `cancel_model_download` | `model_id: String` | `bool` | `model://download-progress` |
| `delete_model` | `model_id: String` | `()` | — |
| `set_default_model` | `feature: String, model_id: String` | `()` | — |
| `import_model` | `feature: String, source_path: String` | `ModelInfo` | — |
| `get_settings` | *(none)* | `AppSettings` | — |
| `update_settings` | `patch: PartialAppSettings` | `AppSettings` | — |
| `get_hardware_info` | *(none)* | `HardwareInfo { cpu, ram_mb, gpu_name, directml_available, active_ep }` | — |
| `yt_fetch_metadata` | `url: String` | `YtMetadata { id, title, description, duration_sec, chapters, thumbnails }` | — |
| `yt_download_official_thumbnail` | `url: String, quality: String, output_dir: String` | `String` (saved path) | — |
| `clear_cache` | *(none)* | `u64` (bytes freed) | — |
| `update_ytdlp` | *(none)* | `String` (new version) | — |

---

## 4. Job Queue & State Machine

- **Execution Model**: `JobQueue` manages a Tokio `Semaphore` bounded by `settings.max_concurrent_jobs` (`1–4`, default `1` for AI jobs to prevent VRAM/RAM contention, up to `4` for Compress/Convert). CPU/GPU work executes inside `tokio::task::spawn_blocking` / Rayon pools.
- **Cancellation**: Every job owns a `tokio_util::sync::CancellationToken`. Workers poll `token.is_cancelled()` between batch items, between Real-ESRGAN tiles, and link it to child sidecar PIDs (`kill()` on cancel).

```mermaid
stateDiagram-v2
    [*] --> queued : enqueue_job()
    queued --> running : worker slot acquired
    queued --> cancelled : cancel_job()
    running --> completed : all items / tiles succeed
    running --> failed : unrecoverable AppError
    running --> cancelled : cancel_job() / CancellationToken triggered
    completed --> [*]
    failed --> [*]
    cancelled --> [*]
```

---

## 5. Event Contracts

- **`job://progress`**: Emits `JobProgressEvent` (matching Section 5 of [04 Frontend](./04-frontend-svelte.md)) on start, per batch item, per upscaling tile, on stage transition (YouTube download → ffmpeg → YuNet → VLM), and on terminal state (`completed` / `failed` / `cancelled`).
- **`model://download-progress`**:
  ```json
  {
    "model_id": "birefnet-lite",
    "status": "downloading | verifying | completed | failed | cancelled",
    "bytes_downloaded": 52428800,
    "total_bytes": 188743680,
    "speed_bps": 12500000,
    "error_code": null
  }
  ```

---

## 6. Image Processing Pipeline (`services/compress.rs` & `convert.rs`)

1. **Decode**: Read source via `image` crate (`0.25.10`) with AVIF decoder support; normalize CMYK/16-bit inputs cleanly to 8-bit `RgbaImage` / `RgbImage` in sRGB.
2. **Transform**: Optional proportional downscale (`Lanczos3` filter) if `max_dimension` is set; alpha compositing against user fill color when targeting non-alpha formats (`JPEG`, `BMP`).
3. **Encode**:
   - **JPEG**: `mozjpeg` crate (progressive, chroma subsampling, trellis quantization, no EXIF when strip enabled).
   - **PNG**: `oxipng` optimization pass on lossless PNG buffers.
   - **WebP**: `webp` (`libwebp` wrapper) supporting both lossy quality and lossless modes.
   - **AVIF**: `ravif` encoder with configurable quality/speed trade-off.
   - **ICO**: Multi-resolution `.ico` writer embedding selected sizes (`16, 32, 48, 64, 128, 256px`).
   - **BMP / TIFF / GIF**: Standard `image` encoders (first frame for GIF).
4. **Atomic Write**: Write to `<output>.tmp` then rename to final path honoring conflict policy (`Auto-rename (1)`, `Ask`, or `Overwrite`).

---

## 7. Inference & VLM Runtimes (Brief Overview)

- **`ort_runtime.rs`**: Caches loaded `ort::Session` instances keyed by `(model_id, execution_provider)`. Selects **DirectML → CPU** automatically on Windows (`Auto` mode) and unloads idle sessions after a configurable timeout (default `120s`) or memory pressure.
- **`vlm_runtime.rs`**: Runs quantized GGUF Vision-Language Models via `llama.cpp` (`llama-cpp-2` crate or managed `llama-server` sidecar) solely during `/thumbnail` analysis, then unloads the context immediately when done.
- *Full model specs, pre/post-processing, tiling, and prompt templates are detailed in [06 AI Models](./06-ai-models.md).*

---

## 8. Sidecar Orchestration & Temp Hygiene (`services/sidecar_yt.rs`)

- **Configuration**: Register `yt-dlp` and an **LGPL-compiled `ffmpeg`** (without `--enable-gpl` codecs) under `bundle.externalBin` in `tauri.conf.json` using `tauri-plugin-shell`.
- **Temp Directory Hygiene**: Each `/thumbnail` session creates an isolated UUID directory under `app_cache_dir/yt_sessions/<uuid>/`. A `Drop` guard + session cleanup hook deletes the downloaded `<= 720p` video file immediately on completion, cancellation, error, or app shutdown.
- **Sidecar Updating**: `update_ytdlp` runs `yt-dlp -U` (or fetches verified binary release into writable app data bin folder so updates work without admin elevation in `Program Files`).

---

## 9. Model Manager & Config Persistence

- **Model Manager (`model_manager.rs`)**: Reads embedded/updatable `manifest.json` catalog, downloads weights with `reqwest` streaming (`Range` header resume support), computes streaming **SHA-256** (`sha2` crate), and verifies checksum before promoting `.part` to final model path.
- **Config Persistence (`config_store.rs`)**: Stores `settings.json` in `app.path().app_config_dir()` (theme, locale, execution provider, model folder path, default output dir, suffix pattern, max concurrent jobs, recent history metadata).

---

## 10. Error Model (`model/error.rs`)

All commands return `Result<T, AppError>` serialized with a stable machine-readable `code` and optional structured context:

```rust
#[derive(Debug, thiserror::Error, serde::Serialize)]
#[serde(tag = "code", content = "details")]
pub enum AppError {
    #[error("Failed to decode image: {0}")]
    ErrImageDecode(String),
    #[error("Output directory is not writable: {0}")]
    ErrOutputNotWritable(String),
    #[error("Required AI model is not installed: {0}")]
    ErrModelMissing(String),
    #[error("Model SHA-256 checksum mismatch for {0}")]
    ErrModelChecksum(String),
    #[error("Insufficient disk space: needed {needed_mb} MB")]
    ErrDiskSpace { needed_mb: u64 },
    #[error("DirectML execution failed, CPU fallback suggested: {0}")]
    ErrGpuExecution(String),
    #[error("YouTube video unavailable or private: {0}")]
    ErrYtUnavailable(String),
    #[error("Network offline or unreachable")]
    ErrNetworkOffline,
    #[error("Operation cancelled")]
    ErrCancelled,
}
```

Frontend maps each `code` directly to localized Paraglide strings in `languages/{locale}/errors.json`.

---

## 11. Security, Capabilities & `tauri.conf.json` Hardening

- **Capabilities (`src-tauri/capabilities/default.json`)**: Currently uses broad defaults (`fs:default`, `dialog:default`, `opener:default`). Harden to least privilege:
  - Scope `fs` access strictly to `$APPDATA/**`, `$APPCACHE/**`, `$APPCONFIG/**`, and paths explicitly granted by user interaction via `tauri-plugin-dialog` / drag-and-drop.
  - Add scoped `shell:allow-execute` permissions strictly for the `yt-dlp` and `ffmpeg` sidecar names.
- **Content Security Policy (`src-tauri/tauri.conf.json`)**: Currently `"csp": null`. Configure an explicit strict CSP allowing `self`, `asset:` / `http://asset.localhost` (for `convertFileSrc` image previews), and `ipc:` while blocking arbitrary remote scripts.

---

## 12. Planned `Cargo.toml` Changes

- **Remove**: `keyring = "4.2.0"` (no cloud AI API keys in v1.0).
- **Keep**: `tauri`, `tauri-plugin-dialog`, `tauri-plugin-fs`, `tauri-plugin-opener`, `image = "0.25.10"`, `serde`, `serde_json`, `reqwest` (add `stream` feature for chunked downloads).
- **Add**:
  - Async & utilities: `tokio`, `tokio-util` (`CancellationToken`), `rayon`, `uuid`, `thiserror`, `sha2`, `hex`.
  - Codecs: `mozjpeg`, `oxipng`, `webp` (libwebp), `ravif`.
  - AI & Sidecars: `ort` (with `directml` / `load-dynamic` features), `tauri-plugin-shell`, and `llama-cpp-2` (or managed `llama-server` sidecar binary).
  - *P1*: `tauri-plugin-updater` (for `FR-SET-07`).

---

## Tasks

- Backend tasks across `M0`–`M5`: [ROADMAP.md](./ROADMAP.md) (filter `BE` area tasks: `M0-BE-01`..`M0-BE-06`, `M1-BE-01`..`M1-BE-03`, `M2-BE-01`..`M2-BE-03`, `M3-BE-01`..`M3-BE-02`, `M4-BE-01`..`M4-BE-02`, `M5-BE-01`).

[← Back to index](./README.md)
