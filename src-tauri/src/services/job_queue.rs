use crate::model::error::AppError;
use crate::model::job::{
    JOB_PROGRESS_EVENT, JobHandle, JobKind, JobPayload, JobProgressEvent, JobStatus, JobSummary,
    MessageParam,
};
use crate::utils::concurrency::{
    MAX_CONCURRENT_JOBS as SHARED_MAX_CONCURRENT_JOBS,
    MIN_CONCURRENT_JOBS as SHARED_MIN_CONCURRENT_JOBS, clamp_concurrent_jobs,
};
use rayon::prelude::*;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Minimum allowed concurrent jobs.
pub const MIN_CONCURRENT_JOBS: usize = SHARED_MIN_CONCURRENT_JOBS as usize;
/// Maximum allowed concurrent jobs (`settings.max_concurrent_jobs` upper bound).
pub const MAX_CONCURRENT_JOBS: usize = SHARED_MAX_CONCURRENT_JOBS as usize;
/// Default concurrent job limit (safe for 8 GB laptops / AI VRAM contention).
pub const DEFAULT_CONCURRENT_JOBS: usize = 1;

/// Output type produced by a job runner upon successful completion.
pub type JobResultMap = Option<Map<String, Value>>;

/// Sink for `job://progress` events, decoupled from Tauri's `AppHandle` for unit testing.
pub trait ProgressEmitter: Send + Sync + 'static {
    fn emit_progress(&self, event: JobProgressEvent);
}

/// Production emitter backed by Tauri's event bus (`job://progress`).
pub struct TauriProgressEmitter {
    app: AppHandle,
}

impl TauriProgressEmitter {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl ProgressEmitter for TauriProgressEmitter {
    fn emit_progress(&self, event: JobProgressEvent) {
        let _ = self.app.emit(JOB_PROGRESS_EVENT, event);
    }
}

struct JobRecord {
    job_id: String,
    kind: JobKind,
    status: JobStatus,
    progress: f32,
    message_key: String,
    item_index: usize,
    item_total: usize,
    error_code: Option<String>,
    token: CancellationToken,
    terminal_emitted: bool,
}

impl JobRecord {
    fn to_summary(&self) -> JobSummary {
        JobSummary {
            job_id: self.job_id.clone(),
            kind: self.kind,
            status: self.status,
            progress: self.progress,
            message_key: self.message_key.clone(),
            item_index: self.item_index,
            item_total: self.item_total,
            error_code: self.error_code.clone(),
        }
    }
}

#[derive(Default)]
struct JobRegistry {
    order: Vec<String>,
    records: HashMap<String, JobRecord>,
}

/// Execution context passed into every background job worker.
#[derive(Clone)]
pub struct JobContext {
    job_id: String,
    kind: JobKind,
    token: CancellationToken,
    registry: Arc<Mutex<JobRegistry>>,
    emitter: Arc<dyn ProgressEmitter>,
}

impl JobContext {
    /// Returns the unique job identifier.
    pub fn job_id(&self) -> &str {
        &self.job_id
    }

    /// Returns the job kind.
    pub fn kind(&self) -> JobKind {
        self.kind
    }

    /// Returns `true` if cancellation has been requested for this job.
    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    /// Returns a cloned `CancellationToken` for child tasks or sidecar watchers.
    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }

    /// Updates tracked progress and emits a `job://progress` event if the job is still running.
    pub fn report_progress(
        &self,
        progress: f32,
        message_key: impl Into<String>,
        message_params: Option<BTreeMap<String, MessageParam>>,
        item_index: usize,
        item_total: usize,
    ) {
        let clamped_progress = progress.clamp(0.0, 1.0);
        let key = message_key.into();

        let event = {
            let mut guard = self
                .registry
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(record) = guard.records.get_mut(&self.job_id) else {
                return;
            };
            if record.status.is_terminal() {
                return;
            }
            record.progress = clamped_progress;
            record.message_key = key.clone();
            record.item_index = item_index;
            record.item_total = item_total;

            JobProgressEvent {
                job_id: self.job_id.clone(),
                kind: self.kind,
                status: record.status,
                progress: clamped_progress,
                message_key: key,
                message_params,
                item_index,
                item_total,
                result: None,
                error_code: None,
                error_message: None,
            }
        };

        self.emitter.emit_progress(event);
    }

    /// Executes CPU-bound batch work across Rayon's thread pool while checking cancellation
    /// before every item and emitting per-item `job://progress` updates.
    pub fn run_parallel_items<T, R, F>(&self, items: Vec<T>, op: F) -> Result<Vec<R>, AppError>
    where
        T: Send + Sync,
        R: Send,
        F: Fn(&T, &JobContext) -> Result<R, AppError> + Send + Sync,
    {
        let total = items.len();
        if total == 0 {
            return Ok(Vec::new());
        }

        let completed = AtomicUsize::new(0);

        items
            .par_iter()
            .map(|item| {
                if self.is_cancelled() {
                    return Err(AppError::ErrCancelled);
                }

                let output = op(item, self)?;

                if self.is_cancelled() {
                    return Err(AppError::ErrCancelled);
                }

                let done = completed.fetch_add(1, Ordering::SeqCst) + 1;
                let mut params = BTreeMap::new();
                params.insert("current".to_string(), MessageParam::Uint(done as u64));
                params.insert("total".to_string(), MessageParam::Uint(total as u64));

                self.report_progress(
                    done as f32 / total as f32,
                    "job_processing_item",
                    Some(params),
                    done,
                    total,
                );

                Ok(output)
            })
            .collect()
    }
}

/// Asynchronous Tokio + Rayon background job queue with bounded concurrency and cancellation.
#[derive(Clone)]
pub struct JobQueue {
    semaphore: Arc<Semaphore>,
    max_concurrent_jobs: usize,
    registry: Arc<Mutex<JobRegistry>>,
}

impl Default for JobQueue {
    fn default() -> Self {
        Self::new(DEFAULT_CONCURRENT_JOBS)
    }
}

impl JobQueue {
    /// Creates a new queue bounded to `max_concurrent_jobs` clamped within `1..=4`.
    pub fn new(max_concurrent_jobs: usize) -> Self {
        let bounded = clamp_concurrent_jobs(max_concurrent_jobs);
        Self {
            semaphore: Arc::new(Semaphore::new(bounded)),
            max_concurrent_jobs: bounded,
            registry: Arc::new(Mutex::new(JobRegistry::default())),
        }
    }

    /// Returns the configured maximum number of concurrent workers.
    pub fn max_concurrent_jobs(&self) -> usize {
        self.max_concurrent_jobs
    }

    /// Enqueues a job using the default cancellable Rayon item runner.
    pub fn enqueue(
        &self,
        kind: JobKind,
        payload: JobPayload,
        emitter: Arc<dyn ProgressEmitter>,
    ) -> Result<JobHandle, AppError> {
        self.enqueue_with_runner(kind, payload, emitter, default_job_runner)
    }

    /// Enqueues a job with a custom blocking runner executed off the main thread.
    pub fn enqueue_with_runner<F>(
        &self,
        kind: JobKind,
        payload: JobPayload,
        emitter: Arc<dyn ProgressEmitter>,
        runner: F,
    ) -> Result<JobHandle, AppError>
    where
        F: FnOnce(JobContext, JobPayload) -> Result<JobResultMap, AppError> + Send + 'static,
    {
        if !kind.is_batch_supported() && payload.inputs.len() > 1 {
            return Err(AppError::ErrValidation(format!(
                "Batch execution is not supported for {kind:?} jobs"
            )));
        }

        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| AppError::ErrValidation("Async runtime is not available".to_string()))?;

        let job_id = Uuid::new_v4().to_string();
        let item_total = payload.inputs.len();
        let token = CancellationToken::new();

        let queued_event = JobProgressEvent {
            job_id: job_id.clone(),
            kind,
            status: JobStatus::Queued,
            progress: 0.0,
            message_key: "job_queued".to_string(),
            message_params: None,
            item_index: 0,
            item_total,
            result: None,
            error_code: None,
            error_message: None,
        };

        {
            let mut guard = self
                .registry
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.order.push(job_id.clone());
            guard.records.insert(
                job_id.clone(),
                JobRecord {
                    job_id: job_id.clone(),
                    kind,
                    status: JobStatus::Queued,
                    progress: 0.0,
                    message_key: "job_queued".to_string(),
                    item_index: 0,
                    item_total,
                    error_code: None,
                    token: token.clone(),
                    terminal_emitted: false,
                },
            );
        }

        emitter.emit_progress(queued_event);

        let semaphore = Arc::clone(&self.semaphore);
        let registry = Arc::clone(&self.registry);
        let task_job_id = job_id.clone();

        runtime.spawn(async move {
            let permit = tokio::select! {
                biased;
                _ = token.cancelled() => {
                    finalize_job(&registry, &emitter, &task_job_id, TerminalOutcome::cancelled());
                    return;
                }
                acquired = semaphore.acquire_owned() => {
                    match acquired {
                        Ok(permit) => permit,
                        Err(_) => {
                            finalize_job(
                                &registry,
                                &emitter,
                                &task_job_id,
                                TerminalOutcome::failed("ErrQueueClosed", None),
                            );
                            return;
                        }
                    }
                }
            };

            if token.is_cancelled() {
                drop(permit);
                finalize_job(
                    &registry,
                    &emitter,
                    &task_job_id,
                    TerminalOutcome::cancelled(),
                );
                return;
            }

            if let Some(running_event) = mark_running(&registry, &task_job_id) {
                emitter.emit_progress(running_event);
            } else {
                drop(permit);
                return;
            }

            let ctx = JobContext {
                job_id: task_job_id.clone(),
                kind,
                token: token.clone(),
                registry: Arc::clone(&registry),
                emitter: Arc::clone(&emitter),
            };

            let join_result = tokio::task::spawn_blocking(move || runner(ctx, payload)).await;
            drop(permit);

            match join_result {
                Ok(Ok(_)) if token.is_cancelled() => {
                    finalize_job(
                        &registry,
                        &emitter,
                        &task_job_id,
                        TerminalOutcome::cancelled(),
                    );
                }
                Ok(Ok(result)) => {
                    finalize_job(
                        &registry,
                        &emitter,
                        &task_job_id,
                        TerminalOutcome::completed(result),
                    );
                }
                Ok(Err(AppError::ErrCancelled)) => {
                    finalize_job(
                        &registry,
                        &emitter,
                        &task_job_id,
                        TerminalOutcome::cancelled(),
                    );
                }
                Ok(Err(err)) => {
                    err.log_with_context(&format!("services::job_queue::{kind:?}"), None);
                    finalize_job(
                        &registry,
                        &emitter,
                        &task_job_id,
                        TerminalOutcome::failed(err.code(), Some(err.to_string())),
                    );
                }
                Err(_) => {
                    finalize_job(
                        &registry,
                        &emitter,
                        &task_job_id,
                        TerminalOutcome::failed("ErrWorkerPanicked", None),
                    );
                }
            }
        });

        Ok(JobHandle { job_id })
    }

    /// Requests cancellation of an active or queued job.
    ///
    /// Returns `true` if cancellation was triggered, or `false` if the job does not exist or has
    /// already reached a terminal state.
    pub fn cancel_job(&self, job_id: &str, emitter: &Arc<dyn ProgressEmitter>) -> bool {
        let immediate_event = {
            let mut guard = self
                .registry
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(record) = guard.records.get_mut(job_id) else {
                return false;
            };
            if record.status.is_terminal() {
                return false;
            }

            record.token.cancel();

            if record.status == JobStatus::Queued && !record.terminal_emitted {
                record.status = JobStatus::Cancelled;
                record.message_key = "job_cancelled".to_string();
                record.error_code = Some(AppError::ErrCancelled.code().to_string());
                record.terminal_emitted = true;

                Some(JobProgressEvent {
                    job_id: record.job_id.clone(),
                    kind: record.kind,
                    status: JobStatus::Cancelled,
                    progress: record.progress,
                    message_key: record.message_key.clone(),
                    message_params: None,
                    item_index: record.item_index,
                    item_total: record.item_total,
                    result: None,
                    error_code: record.error_code.clone(),
                    error_message: None,
                })
            } else {
                None
            }
        };

        if let Some(event) = immediate_event {
            emitter.emit_progress(event);
        }

        true
    }

    /// Lists all tracked jobs in enqueue order.
    pub fn list_jobs(&self) -> Vec<JobSummary> {
        let guard = self
            .registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .order
            .iter()
            .filter_map(|id| guard.records.get(id).map(JobRecord::to_summary))
            .collect()
    }
}

fn mark_running(registry: &Arc<Mutex<JobRegistry>>, job_id: &str) -> Option<JobProgressEvent> {
    let mut guard = registry
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let record = guard.records.get_mut(job_id)?;
    if record.status.is_terminal() {
        return None;
    }

    record.status = JobStatus::Running;
    record.message_key = "job_running".to_string();

    Some(JobProgressEvent {
        job_id: record.job_id.clone(),
        kind: record.kind,
        status: JobStatus::Running,
        progress: record.progress,
        message_key: record.message_key.clone(),
        message_params: None,
        item_index: record.item_index,
        item_total: record.item_total,
        result: None,
        error_code: None,
        error_message: None,
    })
}

struct TerminalOutcome {
    status: JobStatus,
    progress_override: Option<f32>,
    message_key: &'static str,
    result: JobResultMap,
    error_code: Option<String>,
    error_message: Option<String>,
}

impl TerminalOutcome {
    fn completed(result: JobResultMap) -> Self {
        Self {
            status: JobStatus::Completed,
            progress_override: Some(1.0),
            message_key: "job_completed",
            result,
            error_code: None,
            error_message: None,
        }
    }

    fn cancelled() -> Self {
        Self {
            status: JobStatus::Cancelled,
            progress_override: None,
            message_key: "job_cancelled",
            result: None,
            error_code: Some(AppError::ErrCancelled.code().to_string()),
            error_message: None,
        }
    }

    fn failed(error_code: &str, error_message: Option<String>) -> Self {
        let sanitized = error_message
            .map(|raw| {
                let single_line: String = raw
                    .chars()
                    .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
                    .collect();
                single_line.trim().chars().take(320).collect::<String>()
            })
            .filter(|s| !s.is_empty());
        Self {
            status: JobStatus::Failed,
            progress_override: None,
            message_key: "job_failed",
            result: None,
            error_code: Some(error_code.to_string()),
            error_message: sanitized,
        }
    }
}

fn finalize_job(
    registry: &Arc<Mutex<JobRegistry>>,
    emitter: &Arc<dyn ProgressEmitter>,
    job_id: &str,
    outcome: TerminalOutcome,
) {
    let event = {
        let mut guard = registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(record) = guard.records.get_mut(job_id) else {
            return;
        };
        if record.terminal_emitted {
            return;
        }

        record.status = outcome.status;
        if let Some(p) = outcome.progress_override {
            record.progress = p.clamp(0.0, 1.0);
        }
        record.message_key = outcome.message_key.to_string();
        record.error_code = outcome.error_code.clone();
        record.terminal_emitted = true;

        let item_index = if outcome.status == JobStatus::Completed {
            record.item_total
        } else {
            record.item_index
        };
        record.item_index = item_index;

        JobProgressEvent {
            job_id: record.job_id.clone(),
            kind: record.kind,
            status: outcome.status,
            progress: record.progress,
            message_key: record.message_key.clone(),
            message_params: None,
            item_index,
            item_total: record.item_total,
            result: outcome.result,
            error_code: outcome.error_code,
            error_message: outcome.error_message,
        }
    };

    emitter.emit_progress(event);
}

const MAX_MOCK_STEP_DELAY_MS: u64 = 500;
const CANCEL_POLL_INTERVAL_MS: u64 = 10;

fn default_job_runner(ctx: JobContext, payload: JobPayload) -> Result<JobResultMap, AppError> {
    let step_delay_ms = payload
        .options
        .get("mock_step_delay_ms")
        .and_then(Value::as_u64)
        .map(|ms| ms.min(MAX_MOCK_STEP_DELAY_MS))
        .unwrap_or(0);

    let processed = ctx.run_parallel_items(payload.inputs, |input, job_ctx| {
        if step_delay_ms > 0 {
            let mut remaining = step_delay_ms;
            while remaining > 0 {
                if job_ctx.is_cancelled() {
                    return Err(AppError::ErrCancelled);
                }
                let slice = remaining.min(CANCEL_POLL_INTERVAL_MS);
                std::thread::sleep(std::time::Duration::from_millis(slice));
                remaining -= slice;
            }
        }
        Ok(input.clone())
    })?;

    let mut result = Map::new();
    result.insert(
        "processed_count".to_string(),
        Value::from(processed.len() as u64),
    );
    Ok(Some(result))
}
