# Backend: Job Queue, Cancellation & Typed Error Model

| Field | Value |
| :--- | :--- |
| **Domain** | `backend/` · [PRD Index](../README.md) |
| **Scope** | Tokio/Rayon background job execution (`services/job_queue.rs`), job lifecycle state machine, and typed `AppError` (`model/error.rs`) |

**Related docs**: [IPC Commands & Events](./ipc-commands-and-events.md) · [Frontend State & IPC](../frontend/state-and-ipc.md) · [Core Workspace Feature](../features/core-workspace.md)

---

## 1. Job Queue & State Machine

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

## 2. Error Model (`model/error.rs`)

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
    #[error("Validation failed: {0}")]
    ErrValidation(String),
    #[error("Failed to submit support ticket: {0}")]
    ErrSupportSubmit(String),
}
```

> **Crate & Error-Logging Policy**: `thiserror = "2"` (MIT OR Apache-2.0) is the crate for `AppError`. All backend `AppError` events expose `code(&self) -> &'static str` and route through `services/logger.rs` via explicit `.logged(source)` / `log_with_context(source, route)` hooks in `commands/` and `services/` (avoiding duplicate logging inside `Serialize::serialize`). In `services/job_queue.rs`, every failed background job (`Ok(Err(err))`) calls `err.log_with_context("services::job_queue::<JobKind>", None)` and attaches a sanitized single-line `error_message` (`<= 320` chars) alongside `error_code` on the terminal `failed` `JobProgressEvent` so both `app.log` and UI alerts can surface actionable runtime failure details (such as failing GPU runtime pack IDs and exit codes).

Frontend maps each `code` directly to localized Paraglide strings in `languages/{locale}/errors.json` using static `m.*()` lookups (with backend-agnostic wording on `ErrGpuExecution` covering ONNX DirectML, `llama.cpp`, and `stable-diffusion.cpp` GPU runtimes, plus optional `error_message` detail display).

---

## 3. Unified File-Based Error Logging (`services/logger.rs`)

Both backend (`[BE]`) and frontend (`[FE]`) errors are persisted to a single local log file so support tickets can attach recent diagnostics without asking the user to browse for logs.

- **Log Path**: `app_local_data_dir()/logs/app.log` (initialized once in `lib.rs` `.setup()` via `OnceLock<PathBuf>`).
- **Zero-Panic & Thread Safety**: Writes and rotations are serialized by `Mutex<()>` (poison-recovered with `unwrap_or_else(|e| e.into_inner())`). Never panics or calls `.unwrap()`/`.expect()` on runtime paths.
- **Line Format** (single line, UTC ISO-8601 via pure-Rust `std::time::SystemTime`, no `chrono` dependency):
  - `2026-12-19T04:10:00.123Z [BE] [ERROR] [ErrImageDecode] route=/compress msg=Failed to decode...`
  - `2026-12-19T04:10:01.456Z [FE] [ERROR] [window.error] route=/ msg=TypeError: ...`
- **Sanitization (`sanitize_message`)**:
  - Replaces `\r` and `\n` with spaces to prevent multi-line log injection.
  - Redacts sensitive values case-insensitively (`bearer <token>`, `sk-...`, `api_key=...`, `apikey=...`, `password=...`, `secret=...`, `token=...`, `cookie=...`, `authorization=...`) with `[REDACTED]`.
  - Truncates messages exceeding `2048` characters along UTF-8 char boundaries.
- **Rotation**: Before appending, if `app.log` exceeds **2 MB** (`2 * 1024 * 1024` bytes) or **5,000 lines**, rename `app.log` → `app.log.1` (single backup file; ~4 MB maximum disk footprint).
- **Tail Reader (`read_log_tail`)**: Safely reads up to the latest **500 lines / 100 KB** from `app.log` for support tickets; returns an empty string if the file does not exist yet.

---

## 4. Support & Logging IPC Commands (`commands/support.rs`)

### `log_frontend_error(level, source, route, message) -> Result<(), AppError>`
- Appends a sanitized `[FE]` entry to `app.log`.
- Normalizes `level` to `ERROR`, `WARN`, or `INFO`.
- Frontend callers (`src/lib/ipc/client.ts`) must invoke this command **directly** (bypassing `safeInvoke()`) inside `try/catch` with an `isLogging` re-entrancy guard to prevent infinite error loops.

### `submit_support_ticket(request: SupportTicketRequest) -> Result<SupportTicketResponse, AppError>`
- **Request DTO (`camelCase`)**: `{ email, description, imagePath?, activeRoute, includeLog, activeLanguage?, activeTheme?, activeProfile? }`.
- **Response DTO**: `{ ticketId: string, mode: "live" | "mock" }`.
- **Validation**:
  - `email`: non-empty, valid basic format (`@`, domain contains `.`), max `254` chars (`ErrValidation`).
  - `description`: non-empty trimmed, max `4,000` chars (`ErrValidation`).
  - `imagePath` *(optional)*: must exist, be a regular file, have extension `png` / `jpg` / `jpeg` / `webp`, and be `<= 10 MB` (`ErrValidation`).
- **Automatic Attachment (`includeLog: true`)**: Attaches the sanitized `app.log` tail (`read_log_tail`) plus zero-extra-dependency diagnostics (`app_version`, `os` and `arch` via `std::env::consts`, logical CPU count via `std::thread::available_parallelism()`, safe fallbacks for RAM/GPU without adding `sysinfo`, plus active profile/language/theme). Never attaches API keys, passwords, cookies, or unrelated user files.
- **Transport Contract (`SupportTransport` trait)**:
  - **Live (`ReqwestSupportTransport`)**: Enabled when runtime env var `MIG_SUPPORT_ENDPOINT` is set to a valid `https://` (or `http://localhost`) URL. Sends `multipart/form-data` via `reqwest`. **Never hardcode SMTP credentials, API keys, or secret tokens in the desktop client.**
  - **Mock (`MockSupportTransport`)**: Clean fallback when `MIG_SUPPORT_ENDPOINT` is unset. Logs a sanitized `[BE] [INFO] [support.mock]` summary (ticket ID, route, whether log/image were attached — never raw user email/description) and returns `{ ticketId, mode: "mock" }`.

[← Back to PRD Index](../README.md)
