use crate::features::erase_object::dto::{EraseJobOptions, EraseMaskSource, EraseOptions};
use crate::features::erase_object::service::{InpaintSession, run_inpaint_job};
use crate::features::remove_bg::dto::RemoveBgOptions;
use crate::features::remove_bg::service::{SegmentationSession, run_remove_bg_job};
use crate::features::upscale::dto::UpscaleOptions;
use crate::features::upscale::service::{SuperResolutionSession, run_upscale_job};
use crate::model::error::AppError;
use crate::model::job::{JobHandle, JobKind, JobPayload};
use crate::services::config_store::ConfigStore;
use crate::services::job_queue::{JobQueue, ProgressEmitter};
use crate::services::model_manager::ModelManager;
use crate::services::ort_runtime::{OrtRuntime, OrtRuntimeCore, OrtSessionFactory};
use serde_json::Value;
use std::sync::Arc;

/// Validates a Remove Background job payload in memory before enqueueing it on the job queue.
pub fn validate_remove_bg_payload(payload: &JobPayload) -> Result<RemoveBgOptions, AppError> {
    if payload.inputs.is_empty() {
        return Err(AppError::ErrValidation(
            "Remove Background job requires at least one input file or folder".to_string(),
        ));
    }

    if payload.inputs.iter().any(|input| input.trim().is_empty()) {
        return Err(AppError::ErrValidation(
            "Remove Background job input paths must not be empty".to_string(),
        ));
    }

    let options: RemoveBgOptions =
        serde_json::from_value(Value::Object(payload.options.clone()))
            .map_err(|err| AppError::ErrValidation(format!("Invalid remove_bg options: {err}")))?;
    options.validate()?;
    Ok(options)
}

/// Enqueues a single or batch Remove Background job onto the shared `JobQueue` using the
/// production ONNX Runtime (`OrtRuntime`).
pub fn enqueue_remove_bg_job(
    queue: &JobQueue,
    config: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntime,
    payload: JobPayload,
    emitter: Arc<dyn ProgressEmitter>,
) -> Result<JobHandle, AppError> {
    enqueue_remove_bg_job_with_runtime(queue, config, model_manager, ort_runtime, payload, emitter)
}

/// Generic entry point for enqueueing a Remove Background job against any [`OrtSessionFactory`],
/// enabling integration tests in `src-tauri/tests/` to exercise the command handler end-to-end.
pub fn enqueue_remove_bg_job_with_runtime<F>(
    queue: &JobQueue,
    config: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntimeCore<F>,
    payload: JobPayload,
    emitter: Arc<dyn ProgressEmitter>,
) -> Result<JobHandle, AppError>
where
    F: OrtSessionFactory + 'static,
    F::Session: SegmentationSession,
{
    let _ = validate_remove_bg_payload(&payload)?;

    let default_output = config.get()?.output;
    let config_store = config.clone();
    let manager = model_manager.clone();
    let runtime = ort_runtime.clone();

    queue.enqueue_with_runner(
        JobKind::RemoveBg,
        payload,
        emitter,
        move |ctx, job_payload| {
            run_remove_bg_job(
                ctx,
                job_payload,
                default_output,
                config_store,
                manager,
                runtime,
            )
        },
    )
}

/// Validates a single-image Upscale (`/enhance`) job payload in memory before enqueueing.
pub fn validate_upscale_payload(payload: &JobPayload) -> Result<UpscaleOptions, AppError> {
    if payload.inputs.len() != 1 {
        return Err(AppError::ErrValidation(
            "Upscale job requires exactly one input image file".to_string(),
        ));
    }

    if payload.inputs[0].trim().is_empty() {
        return Err(AppError::ErrValidation(
            "Upscale job input path must not be empty".to_string(),
        ));
    }

    let options: UpscaleOptions = serde_json::from_value(Value::Object(payload.options.clone()))
        .map_err(|err| AppError::ErrValidation(format!("Invalid upscale options: {err}")))?;
    options.validate()?;
    Ok(options)
}

/// Enqueues a single-image Upscale (`/enhance`) job onto the shared `JobQueue` using the
/// production ONNX Runtime (`OrtRuntime`).
pub fn enqueue_upscale_job(
    queue: &JobQueue,
    config: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntime,
    payload: JobPayload,
    emitter: Arc<dyn ProgressEmitter>,
) -> Result<JobHandle, AppError> {
    enqueue_upscale_job_with_runtime(queue, config, model_manager, ort_runtime, payload, emitter)
}

/// Generic entry point for enqueueing an Upscale job against any [`OrtSessionFactory`].
pub fn enqueue_upscale_job_with_runtime<F>(
    queue: &JobQueue,
    config: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntimeCore<F>,
    payload: JobPayload,
    emitter: Arc<dyn ProgressEmitter>,
) -> Result<JobHandle, AppError>
where
    F: OrtSessionFactory + 'static,
    F::Session: SuperResolutionSession,
{
    let _ = validate_upscale_payload(&payload)?;

    let default_output = config.get()?.output;
    let config_store = config.clone();
    let manager = model_manager.clone();
    let runtime = ort_runtime.clone();

    queue.enqueue_with_runner(
        JobKind::Upscale,
        payload,
        emitter,
        move |ctx, job_payload| {
            run_upscale_job(
                ctx,
                job_payload,
                default_output,
                config_store,
                manager,
                runtime,
            )
        },
    )
}

/// Validates a single-image Erase Object (`/remove-object`) job payload in memory before enqueueing.
pub fn validate_inpaint_payload(
    payload: &JobPayload,
) -> Result<(EraseOptions, EraseMaskSource), AppError> {
    if payload.inputs.len() != 1 {
        return Err(AppError::ErrValidation(
            "Erase Object job requires exactly one input image file".to_string(),
        ));
    }

    if payload.inputs[0].trim().is_empty() {
        return Err(AppError::ErrValidation(
            "Erase Object job input path must not be empty".to_string(),
        ));
    }

    let job_options: EraseJobOptions =
        serde_json::from_value(Value::Object(payload.options.clone())).map_err(|err| {
            AppError::ErrValidation(format!("Invalid erase_object options: {err}"))
        })?;
    let mask_source = job_options.resolve_mask_source()?;
    Ok((job_options.erase, mask_source))
}

/// Enqueues a single-image Erase Object (`/remove-object`) job onto the shared `JobQueue` using
/// the production ONNX Runtime (`OrtRuntime`).
pub fn enqueue_inpaint_job(
    queue: &JobQueue,
    config: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntime,
    payload: JobPayload,
    emitter: Arc<dyn ProgressEmitter>,
) -> Result<JobHandle, AppError> {
    enqueue_inpaint_job_with_runtime(queue, config, model_manager, ort_runtime, payload, emitter)
}

/// Generic entry point for enqueueing an Erase Object job against any [`OrtSessionFactory`].
pub fn enqueue_inpaint_job_with_runtime<F>(
    queue: &JobQueue,
    config: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntimeCore<F>,
    payload: JobPayload,
    emitter: Arc<dyn ProgressEmitter>,
) -> Result<JobHandle, AppError>
where
    F: OrtSessionFactory + 'static,
    F::Session: InpaintSession,
{
    let _ = validate_inpaint_payload(&payload)?;

    let default_output = config.get()?.output;
    let config_store = config.clone();
    let manager = model_manager.clone();
    let runtime = ort_runtime.clone();

    queue.enqueue_with_runner(
        JobKind::Inpaint,
        payload,
        emitter,
        move |ctx, job_payload| {
            run_inpaint_job(
                ctx,
                job_payload,
                default_output,
                config_store,
                manager,
                runtime,
            )
        },
    )
}
