use crate::model::error::AppError;
use crate::model::job::{JobHandle, JobKind, JobPayload, JobSummary};
use crate::services::job_queue::{JobQueue, ProgressEmitter, TauriProgressEmitter};
use std::sync::Arc;
use tauri::{AppHandle, State};

/// Enqueues a background job onto the shared Tokio/Rayon job queue.
#[tauri::command]
pub async fn enqueue_job(
    app: AppHandle,
    queue: State<'_, JobQueue>,
    kind: JobKind,
    payload: JobPayload,
) -> Result<JobHandle, AppError> {
    let emitter: Arc<dyn ProgressEmitter> = Arc::new(TauriProgressEmitter::new(app));
    queue
        .enqueue(kind, payload, emitter)
        .map_err(|err| err.logged("commands::jobs::enqueue_job"))
}

/// Requests cancellation of an active or queued job by its `job_id`.
#[tauri::command]
pub async fn cancel_job(
    app: AppHandle,
    queue: State<'_, JobQueue>,
    job_id: String,
) -> Result<bool, AppError> {
    let trimmed = job_id.trim();
    if trimmed.is_empty() {
        return Err(
            AppError::ErrValidation("job_id must not be empty".to_string())
                .logged("commands::jobs::cancel_job"),
        );
    }

    let emitter: Arc<dyn ProgressEmitter> = Arc::new(TauriProgressEmitter::new(app));
    Ok(queue.cancel_job(trimmed, &emitter))
}

/// Lists all tracked background jobs in enqueue order.
#[tauri::command]
pub fn list_jobs(queue: State<'_, JobQueue>) -> Result<Vec<JobSummary>, AppError> {
    Ok(queue.list_jobs())
}
