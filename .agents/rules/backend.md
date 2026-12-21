---
trigger: model_decision
description: Rust and Tauri 2 backend rules for src-tauri/ covering strict module boundaries (commands, features, services, model, utils), async Tokio/Rayon job queues, typed AppError handling, atomic file writes, batch scope, and sidecar temp hygiene.
---

# Backend Rules (Tauri 2 & Rust)

Apply these rules whenever creating, editing, or reviewing Rust code or configuration under `src-tauri/`.

**PRD Context**: [backend/architecture-and-modules.md](../../docs/prd/backend/architecture-and-modules.md) · [backend/ipc-commands-and-events.md](../../docs/prd/backend/ipc-commands-and-events.md) · [backend/job-queue-and-errors.md](../../docs/prd/backend/job-queue-and-errors.md) · [backend/image-pipeline.md](../../docs/prd/backend/image-pipeline.md)

---

## 1. Strict Rust Module Boundaries (`commands` / `features` / `services` / `model` / `utils`)

| Module (`src-tauri/src/`) | Responsibility | Forbidden |
| :--- | :--- | :--- |
| `commands/` | Thin `#[tauri::command]` controllers: validate args, grab `tauri::State`, delegate to `features/` (tool workflows) or `services/` (shared platform infra), return `Result<T, AppError>` | Heavy codec/AI logic, direct raw file mutation loops, inline tool DTOs |
| `features/<tool>/` | Tool-specific vertical slices (`compress`, `convert`, `remove_bg`, `upscale`, `erase_object`, `thumbnail`), each owning its pure `serde` `dto.rs` (zero I/O) and window-independent `service.rs` (plus sub-modules like `codecs.rs`, `target_size.rs`) | Cross-feature tight coupling, Tauri Webview DOM coupling, hardcoded UI strings, or putting tool-specific DTOs in `model/` |
| `services/` | Shared cross-cutting platform & infra engines ONLY (`job_queue`, `file_ops`, `image_ops`, `ort_runtime`, `vlm_runtime`, `sidecar_yt`, `model_manager`, `runtime_manager`, `config_store`, `logger`, `support`) | Tool-specific feature pipelines (`compress`, `convert`, etc.), tool DTOs, or Tauri Webview DOM coupling |
| `model/` | Shared core platform `serde` DTOs ONLY (`job`, `settings`, `image`, `catalog`, `runtime`, `provider`, `support`), `ExecutionProvider`, and `AppError` | Tool-specific DTOs (keep in `features/<tool>/dto.rs`), side effects, I/O, or network calls |
| `utils/` | Pure, stateless helper functions reused by **2 or more Rust files** (e.g., filename/path sanitization, hashing, byte/string formatting, pure math) | Business state, `tauri::State`, IPC commands, heavy domain orchestration, or `.unwrap()`/`.expect()`/`panic!()` |

- **ALWAYS** keep tool-specific DTOs (`dto.rs`, pure `serde` with zero I/O) and tool engines (`service.rs`) co-located inside `src-tauri/src/features/<tool>/`, reserving `model/` and `services/` strictly for shared cross-cutting platform concerns.
- **ALWAYS** extract pure, stateless Rust helpers used across **2 or more files** into `src-tauri/src/utils/` instead of duplicating helper logic across `commands/`, `features/`, or `services/`. Keep unit tests for `utils/` in `src-tauri/tests/` (zero inline `#[cfg(test)]`).

---

## 2. Typed Error Handling & Zero Runtime Panics

- **ALWAYS** return `Result<T, AppError>` (`thiserror` + `serde::Serialize` with stable machine-readable `code`) from every Tauri command.
- **NEVER** use `.unwrap()`, `.expect()`, `panic!()`, or `todo!()` anywhere under `src-tauri/src/**` runtime paths (allowed **only** inside dedicated test files under `src-tauri/tests/`). *Reason: An unhandled Rust panic terminates the entire desktop process.*
- **NEVER** place inline `#[cfg(test)]` modules inside `src-tauri/src/**`; put all Rust unit and integration tests in `src-tauri/tests/` (see [testing.md](./testing.md)).
- **NEVER** swallow `Result` errors silently or log raw image contents, personal directory listings, or session cookies; log only error codes, job IDs, timings, and sanitized paths.
- **ALWAYS** route backend `AppError` events through the unified `services/logger.rs` file logger (`app_local_data_dir()/logs/app.log`, `[BE]` tag) via explicit `.logged(source)` / `log_with_context(source, route)` hooks with secret sanitization, CR/LF stripping, and size/line rotation.
- **NEVER** hardcode SMTP credentials, API keys, or support secrets in client code; outbound support reporting must use the `SupportTransport` trait (`MIG_SUPPORT_ENDPOINT` env var for live `reqwest`, mock fallback when unset).

---

## 3. Concurrency, Cancellation & v1.0 Batch Scope

- **ALWAYS** execute image codecs, ONNX/GGUF inference, and sidecar subprocesses off the main thread via Tokio `spawn_blocking` / Rayon bounded by `settings.max_concurrent_jobs` (`Semaphore`).
- **ALWAYS** check `CancellationToken` between batch items, between Real-ESRGAN upscale tiles, and terminate child sidecar PIDs on cancel (target cancel response `<= 1s`).
- **ALWAYS** enforce v1.0 batch scope boundaries:
  - **Batch + Folder supported**: Compress (`/compress`), Convert (`/convert`), Remove Background (`/remove-bg`).
  - **Single-image only**: Upscale (`/enhance`), Erase Object (`/remove-object`).

---

## 4. Atomic I/O, Storage & Sidecar Hygiene

- **ALWAYS** write processed image files and `$APPCONFIG/settings.json` atomically (`<target>.tmp` → rename) while honoring the configured conflict policy (`Auto-rename (1)` default). **NEVER** silently overwrite original source images.
- **ALWAYS** isolate downloaded YouTube temp videos in `$APPCACHE/yt_sessions/<uuid>/` with a `Drop` guard / cleanup hook that deletes temp video streams immediately on completion, cancel, error, or shutdown.
- **ALWAYS** treat `model_storage_dir` in `$APPCONFIG/settings.json` as the **single canonical base path** for storing downloaded AI models and resolving model files during rendering across `config_store.rs`, `model_manager.rs`, `ort_runtime.rs`, and `vlm_runtime.rs` (defaulting to `$APPDATA/models/` only when unset).
- **ALWAYS** block `delete_model` (and active runtime pack removal/replacement) while any active job holds a session on that model or runtime.
- **ALWAYS** unload idle ONNX sessions (`120s` default) and release `llama.cpp` VLM context immediately after `/thumbnail` analysis so peak RAM stays safe on 8 GB laptops.

**Related rules**: [security-ai.md](./security-ai.md) · [testing.md](./testing.md) · [core-workflow.md](./core-workflow.md)
