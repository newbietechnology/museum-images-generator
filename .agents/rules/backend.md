---
trigger: model_decision
description: Rust/Tauri 2 backend rules for src-tauri/: module boundaries, Tokio/Rayon queues, AppError, atomic I/O, batch scope, sidecar hygiene.
---

# Backend Rules (`src-tauri/`)
PRD pointers (load only what matches): `docs/prd/backend/{architecture-and-modules,ipc-commands-and-events,job-queue-and-errors,image-pipeline}.md` (e.g., `image-pipeline.md` for codecs).

## Module Boundaries (`src-tauri/src/`)
- `commands/`: Thin `#[tauri::command]` controllers (validate, `tauri::State`, delegate to `features/`/`services/`, return `Result<T, AppError>`). No codec/AI logic, file loops, or inline tool DTOs.
- `features/<tool>/`: Vertical slices (`compress`, `convert`, `remove_bg`, `upscale`, `erase_object`, `thumbnail`) owning pure `serde` `dto.rs` (zero I/O) + window-independent `service.rs` (and `codecs.rs`, `target_size.rs`, etc.). Zero cross-feature coupling, no DOM/UI strings, no tool DTOs in `model/`.
- `services/`: Shared platform infra **ONLY** (`job_queue`, `file_ops`, `image_ops`, `ort_runtime`, `vlm_runtime`, `sidecar_yt`, `model_manager`, `runtime_manager`, `config_store`, `logger`, `support`). Keep Settings in shared `config_store`, never in tool slices. No tool pipelines/DTOs.
- `model/`: Shared core `serde` DTOs **ONLY** (`job`, `settings`, `image`, `catalog`, `runtime`, `provider`, `support`), `ExecutionProvider`, `AppError`. No I/O, network, or tool DTOs.
- `utils/`: Pure stateless helpers reused in **2+ Rust files**. No state, `tauri::State`, IPC, domain orchestration, or panics.

## Errors, Logging & Zero Panics
- **DO** return `Result<T, AppError>` (`thiserror` + `serde::Serialize` with stable `code`) from all commands.
- **DON'T** use `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, or inline `#[cfg(test)]` in `src-tauri/src/**` (allowed only in `src-tauri/tests/`; put all tests in `src-tauri/tests/`).
- **DON'T** swallow errors or log raw images, directory listings, or cookies (codes, job IDs, timings, sanitized paths only).
- **DO** log backend `AppError` via `services/logger.rs` (`app_local_data_dir()/logs/app.log`, `[BE]`, `.logged(source)`/`log_with_context(source, route)`, sanitized, CR/LF stripped, rotating).
- **DON'T** hardcode support secrets; use `SupportTransport` (`MIG_SUPPORT_ENDPOINT` for live `reqwest`, mock fallback when unset).

## Concurrency, Cancellation & Batch Scope
- **DO** run codecs, ONNX/GGUF, and sidecars via Tokio `spawn_blocking`/Rayon bounded by `settings.max_concurrent_jobs` (`Semaphore`).
- **DO** check `CancellationToken` between batch items & upscale tiles; kill sidecar PIDs on cancel (`<= 1s`).
- **Batch scope (v1.0)**: Batch+Folder = Compress, Convert, Remove BG; Single-image = Upscale, Erase Object.

## Atomic I/O, Storage & Resource Hygiene
- **DO** write images & `$APPCONFIG/settings.json` atomically (`<target>.tmp` → rename) honoring conflict policy (`Auto-rename (1)` default). **DON'T** silently overwrite original sources.
- **DO** isolate YouTube temp videos in `$APPCACHE/yt_sessions/<uuid>/` with `Drop` cleanup on completion/cancel/error/shutdown.
- **DO** use `model_storage_dir` (`$APPCONFIG/settings.json`; fallback `$APPDATA/models/`) as the sole canonical model path across `config_store`, `model_manager`, `ort_runtime`, `vlm_runtime`.
- **DO** block `delete_model` and active runtime removal/replacement while any job holds a session; unload idle ONNX sessions (`120s`); release `llama.cpp` VLM context right after `/thumbnail`.
