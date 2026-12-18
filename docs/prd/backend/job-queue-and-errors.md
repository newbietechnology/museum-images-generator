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
}
```

Frontend maps each `code` directly to localized Paraglide strings in `languages/{locale}/errors.json`.

[← Back to PRD Index](../README.md)
