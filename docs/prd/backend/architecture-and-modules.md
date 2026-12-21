# Backend: Rust Architecture, Module Layout & Cargo Dependencies

| Field | Value |
| :--- | :--- |
| **Domain** | `backend/` · [PRD Index](../README.md) |
| **Scope** | Core backend principles, system architecture Mermaid, `src-tauri/src/` folder structure, and planned `Cargo.toml` changes |

**Related docs**: [IPC Commands & Events](./ipc-commands-and-events.md) · [Job Queue & Errors](./job-queue-and-errors.md) · [Architecture Plan](../../ARCHITECTURE.md)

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

Separating **tool-specific vertical slices** (`features/<tool>/`) from **shared platform infrastructure** (`services/`) and **shared core models** (`model/`):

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
│   ├── runtimes.rs             # list_runtimes, install_runtime, set_active_runtime, check_runtime_updates
│   ├── settings.rs             # get_settings, update_settings, get_hardware_info, clear_cache, update_ytdlp
│   └── support.rs              # log_frontend_error, submit_support_ticket
├── features/                   # Tool-specific vertical slices (each owns pure serde dto.rs + engine service.rs)
│   ├── mod.rs
│   ├── compress/               # mod.rs, dto.rs, service.rs (+ codecs.rs / target_size.rs): mozjpeg, oxipng, libwebp, ravif, EXIF strip, resize
│   ├── convert/                # mod.rs, dto.rs, service.rs: 8x8 format matrix, alpha fill, multi-res ICO builder
│   ├── remove_bg/              # mod.rs, dto.rs, service.rs: BiRefNet-lite / IS-Net segmentation + compositing
│   ├── upscale/                # mod.rs, dto.rs, service.rs: tiled Real-ESRGAN super-resolution + overlap blending
│   ├── erase_object/           # mod.rs, dto.rs, service.rs: MI-GAN / LaMa inpainting + feathered mask compositing
│   └── thumbnail/              # mod.rs, dto.rs, service.rs: YouTube frame extraction, YuNet scoring & VLM ranking workflow
├── services/                   # Shared cross-cutting platform & infrastructure services ONLY
│   ├── mod.rs
│   ├── job_queue.rs            # Tokio semaphore + Rayon blocking workers + CancellationToken
│   ├── file_ops.rs             # Output path resolution, suffix templates, conflict protection, atomic writes, cache clear
│   ├── image_ops.rs            # Image metadata inspection & downscaled preview cache
│   ├── ort_runtime.rs          # ONNX Runtime session cache, DirectML -> CPU fallback, idle unload
│   ├── vlm_runtime.rs          # llama.cpp GGUF VLM inference runtime
│   ├── sidecar_yt.rs           # yt-dlp & LGPL ffmpeg wrappers + temp video hygiene
│   ├── model_manager.rs        # Manifest registry, resumable reqwest download, SHA-256 verify (canonical model_storage_dir)
│   ├── runtime_manager.rs      # Runtime pack manifest, SHA-256 verify before extract/exec, GPU survey & CPU SIMD probe
│   ├── config_store.rs         # Atomic JSON config read/write in app_config_dir (locks model_storage_dir & runtime config)
│   ├── logger.rs               # Unified rotating file logger (app.log) with secret sanitization
│   └── support.rs              # Support ticket transport (Discord webhook / generic multipart / mock fallback)
├── model/                      # Shared core platform DTOs ONLY (zero tool-specific DTOs)
│   ├── mod.rs
│   ├── image.rs                # ImageInfo metadata & preview path DTO
│   ├── provider.rs             # ExecutionProvider & HardwareInfo (CPU SIMD, RAM/VRAM, GPUs)
│   ├── catalog.rs              # ModelManifest, ModelEntry, ModelStatus DTOs
│   ├── runtime.rs              # RuntimePackInfo, RuntimeChannel (Stable/Beta), RuntimeCompatibility, RuntimeProgressEvent
│   ├── job.rs                  # JobKind, JobPayload, JobProgressEvent, JobHandle, JobSummary
│   ├── settings.rs             # AppSettings, OutputConfig, ThemeMode, Locale, model_storage_dir, active runtime config
│   ├── support.rs              # SupportTicketRequest, SupportDiagnostics DTOs
│   └── error.rs                # Typed AppError enum with serde error_code mapping
└── utils/
    └── mod.rs                  # Pure, stateless helpers reused by 2+ Rust files (path/filename helpers, concurrency bounds, hashing)
src-tauri/tests/                # Dedicated Rust unit & integration tests (zero inline #[cfg(test)] in src/)
├── app_baseline.rs             # Baseline crate & PNG round-trip tests
├── model_error.rs              # AppError serialization & code mapping tests
├── model_job.rs                # Job DTO & batch-scope tests
├── model_provider.rs           # ExecutionProvider & HardwareInfo tests
├── job_queue.rs                # Tokio/Rayon JobQueue, Semaphore & CancellationToken tests
└── fixtures/                   # Golden test images for format round-trip regression suites
```

> **Architectural Boundaries (`features/` vs `services/` vs `model/` vs `utils/`)**:
> - Keep **tool-specific** DTOs (`dto.rs`, pure `serde` with zero I/O) and tool processing pipelines (`service.rs` + focused sub-modules) isolated inside `src-tauri/src/features/<tool>/`.
> - Reserve `src-tauri/src/services/` strictly for **shared cross-cutting platform infrastructure** (job queue, file ops, preview cache, ONNX/VLM runtimes, sidecars, model/runtime managers, config, logger) and `src-tauri/src/model/` strictly for **shared core platform DTOs** and `AppError`.
> - Extract pure, stateless helper functions reused across **2 or more Rust files** (with zero business state or IPC coupling) into `src-tauri/src/utils/`, and test them in `src-tauri/tests/` (zero inline `#[cfg(test)]`).

---

## 3. Planned `Cargo.toml` Changes

- **Remove**: `keyring = "4.2.0"` (no cloud AI API keys in v1.0).
- **Keep**: `tauri`, `tauri-plugin-dialog`, `tauri-plugin-fs`, `tauri-plugin-opener`, `image = "0.25.10"`, `serde`, `serde_json`, `reqwest` (add `stream` feature for chunked downloads).
- **Add**:
  - Async & utilities: `tokio`, `tokio-util` (`CancellationToken`), `rayon`, `uuid`, `thiserror`, `sha2`, `hex`.
  - Codecs: `mozjpeg`, `oxipng`, `webp` (libwebp), `ravif`.
  - AI & Sidecars: `ort` (with `directml` / `load-dynamic` features), `tauri-plugin-shell`, and `llama-cpp-2` (or managed `llama-server` sidecar binary).
  - *P1*: `tauri-plugin-updater` (for `FR-SET-07`).

> **Dependency Security & Supply-Chain Policy**: Every crate added to `src-tauri/Cargo.toml` must be a verified, widely adopted, actively maintained `crates.io` package (no untrusted Git URLs or unverified binaries), pinned via committed `src-tauri/Cargo.lock`, verified against typosquatting/publisher identity, audited cleanly (`cargo audit` / `cargo deny` with zero Critical/High CVEs), and explicitly approved with name, purpose, official source, license, and security justification before installation. See [Sidecars, Storage & Security §5](./sidecars-storage-security.md#5-dependency-security--supply-chain-integrity).

[← Back to PRD Index](../README.md)
