use crate::commands::ai_ops::{enqueue_inpaint_job, enqueue_remove_bg_job, enqueue_upscale_job};
use crate::commands::thumbnail::{YtAnalyzeEnqueueContext, enqueue_yt_analyze_job};
use crate::features::compress::service::run_compress_job;
use crate::features::convert::service::run_convert_job;
use crate::features::thumbnail::service::YtSessionStore;
use crate::model::error::AppError;
use crate::model::job::{JobHandle, JobKind, JobPayload, JobSummary};
use crate::services::config_store::ConfigStore;
use crate::services::file_ops::AppCacheDir;
use crate::services::job_queue::{JobQueue, ProgressEmitter, TauriProgressEmitter};
use crate::services::model_manager::ModelManager;
use crate::services::ort_runtime::OrtRuntime;
use crate::services::sd_runtime::SdRuntime;
use crate::services::vlm_runtime::VlmRuntime;
use crate::services::whisper_runtime::WhisperRuntime;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

/// Enqueues a background job onto the shared Tokio/Rayon job queue.
#[tauri::command]
pub async fn enqueue_job(
    app: AppHandle,
    queue: State<'_, JobQueue>,
    config: State<'_, ConfigStore>,
    model_manager: State<'_, ModelManager>,
    ort_runtime: State<'_, OrtRuntime>,
    kind: JobKind,
    payload: JobPayload,
) -> Result<JobHandle, AppError> {
    let emitter: Arc<dyn ProgressEmitter> = Arc::new(TauriProgressEmitter::new(app.clone()));

    let is_mock_job = payload.options.contains_key("mock_step_delay_ms");
    let result = match (kind, is_mock_job) {
        (JobKind::Compress, false) => {
            let default_output = config
                .get()
                .map_err(|err| err.logged("commands::jobs::enqueue_job"))?
                .output;
            queue.enqueue_with_runner(kind, payload, emitter, move |ctx, job_payload| {
                run_compress_job(ctx, job_payload, default_output)
            })
        }
        (JobKind::Convert, false) => {
            let default_output = config
                .get()
                .map_err(|err| err.logged("commands::jobs::enqueue_job"))?
                .output;
            queue.enqueue_with_runner(kind, payload, emitter, move |ctx, job_payload| {
                run_convert_job(ctx, job_payload, default_output)
            })
        }
        (JobKind::RemoveBg, false) => enqueue_remove_bg_job(
            queue.inner(),
            config.inner(),
            model_manager.inner(),
            ort_runtime.inner(),
            payload,
            emitter,
        ),
        (JobKind::Upscale, false) => enqueue_upscale_job(
            queue.inner(),
            config.inner(),
            model_manager.inner(),
            ort_runtime.inner(),
            payload,
            emitter,
        ),
        (JobKind::Inpaint, false) => enqueue_inpaint_job(
            queue.inner(),
            config.inner(),
            model_manager.inner(),
            ort_runtime.inner(),
            payload,
            emitter,
        ),
        (JobKind::YtAnalyze, false) => {
            let cache_dir = app.state::<AppCacheDir>().path().to_path_buf();
            let vlm_runtime = app.state::<VlmRuntime>();
            let whisper_runtime = app.state::<WhisperRuntime>();
            let sd_runtime = app.state::<SdRuntime>();
            let session_store = app.state::<YtSessionStore>();
            enqueue_yt_analyze_job(
                YtAnalyzeEnqueueContext {
                    app: app.clone(),
                    queue: queue.inner(),
                    cache_dir,
                    config: config.inner(),
                    model_manager: model_manager.inner(),
                    ort_runtime: ort_runtime.inner(),
                    vlm_runtime: vlm_runtime.inner(),
                    whisper_runtime: whisper_runtime.inner(),
                    sd_runtime: sd_runtime.inner(),
                    session_store: session_store.inner(),
                },
                payload,
                emitter,
            )
        }
        _ => queue.enqueue(kind, payload, emitter),
    };

    result.map_err(|err| err.logged("commands::jobs::enqueue_job"))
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
