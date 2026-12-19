use crate::model::error::AppError;
use crate::model::job::{
    JOB_PROGRESS_EVENT, JobHandle, JobKind, JobPayload, JobProgressEvent, JobStatus, JobSummary,
    MessageParam,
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
pub const MIN_CONCURRENT_JOBS: usize = 1;
/// Maximum allowed concurrent jobs (`settings.max_concurrent_jobs` upper bound).
pub const MAX_CONCURRENT_JOBS: usize = 4;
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
        let bounded = max_concurrent_jobs.clamp(MIN_CONCURRENT_JOBS, MAX_CONCURRENT_JOBS);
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
                                TerminalOutcome::failed("ErrQueueClosed"),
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
                    finalize_job(
                        &registry,
                        &emitter,
                        &task_job_id,
                        TerminalOutcome::failed(err.code()),
                    );
                }
                Err(_) => {
                    finalize_job(
                        &registry,
                        &emitter,
                        &task_job_id,
                        TerminalOutcome::failed("ErrWorkerPanicked"),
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
    })
}

struct TerminalOutcome {
    status: JobStatus,
    progress_override: Option<f32>,
    message_key: &'static str,
    result: JobResultMap,
    error_code: Option<String>,
}

impl TerminalOutcome {
    fn completed(result: JobResultMap) -> Self {
        Self {
            status: JobStatus::Completed,
            progress_override: Some(1.0),
            message_key: "job_completed",
            result,
            error_code: None,
        }
    }

    fn cancelled() -> Self {
        Self {
            status: JobStatus::Cancelled,
            progress_override: None,
            message_key: "job_cancelled",
            result: None,
            error_code: Some(AppError::ErrCancelled.code().to_string()),
        }
    }

    fn failed(error_code: &str) -> Self {
        Self {
            status: JobStatus::Failed,
            progress_override: None,
            message_key: "job_failed",
            result: None,
            error_code: Some(error_code.to_string()),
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
        }
    };

    emitter.emit_progress(event);
}

fn default_job_runner(ctx: JobContext, payload: JobPayload) -> Result<JobResultMap, AppError> {
    let processed = ctx.run_parallel_items(payload.inputs, |input, _job_ctx| Ok(input.clone()))?;

    let mut result = Map::new();
    result.insert(
        "processed_count".to_string(),
        Value::from(processed.len() as u64),
    );
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::{JobQueue, MAX_CONCURRENT_JOBS, MIN_CONCURRENT_JOBS, ProgressEmitter};
    use crate::model::error::AppError;
    use crate::model::job::{JobKind, JobPayload, JobProgressEvent, JobStatus};
    use serde_json::{Map, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    #[derive(Default)]
    struct RecordingEmitter {
        events: Mutex<Vec<JobProgressEvent>>,
    }

    impl RecordingEmitter {
        fn snapshot(&self) -> Vec<JobProgressEvent> {
            self.events.lock().expect("recording emitter lock").clone()
        }
    }

    impl ProgressEmitter for RecordingEmitter {
        fn emit_progress(&self, event: JobProgressEvent) {
            self.events
                .lock()
                .expect("recording emitter lock")
                .push(event);
        }
    }

    async fn wait_for_terminal(queue: &JobQueue, job_id: &str, timeout: Duration) -> JobStatus {
        let start = Instant::now();
        loop {
            if let Some(summary) = queue.list_jobs().into_iter().find(|j| j.job_id == job_id)
                && summary.status.is_terminal()
            {
                return summary.status;
            }
            assert!(
                start.elapsed() < timeout,
                "timed out waiting for job {job_id} to finish"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[test]
    fn concurrency_is_clamped_to_supported_bounds() {
        assert_eq!(JobQueue::new(0).max_concurrent_jobs(), MIN_CONCURRENT_JOBS);
        assert_eq!(JobQueue::new(2).max_concurrent_jobs(), 2);
        assert_eq!(JobQueue::new(99).max_concurrent_jobs(), MAX_CONCURRENT_JOBS);
    }

    #[tokio::test]
    async fn rejects_multi_file_batch_for_single_image_tools() {
        let queue = JobQueue::default();
        let emitter: Arc<dyn ProgressEmitter> = Arc::new(RecordingEmitter::default());
        let payload = JobPayload {
            inputs: vec!["a.png".into(), "b.png".into()],
            ..Default::default()
        };

        let err = queue
            .enqueue(JobKind::Upscale, payload.clone(), Arc::clone(&emitter))
            .expect_err("Upscale must reject batch inputs");
        assert_eq!(err.code(), "ErrValidation");

        let err = queue
            .enqueue(JobKind::Inpaint, payload, emitter)
            .expect_err("Inpaint must reject batch inputs");
        assert_eq!(err.code(), "ErrValidation");
    }

    #[tokio::test]
    async fn default_batch_job_emits_queued_running_progress_and_completed() {
        let queue = JobQueue::new(2);
        let recorder = Arc::new(RecordingEmitter::default());
        let emitter: Arc<dyn ProgressEmitter> = recorder.clone();

        let payload = JobPayload {
            inputs: vec!["one.png".into(), "two.png".into(), "three.png".into()],
            ..Default::default()
        };

        let handle = queue
            .enqueue(JobKind::Compress, payload, emitter)
            .expect("enqueue should succeed");

        let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(2)).await;
        assert_eq!(status, JobStatus::Completed);

        let events = recorder.snapshot();
        assert_eq!(events.first().map(|e| e.status), Some(JobStatus::Queued));
        assert!(events.iter().any(|e| e.status == JobStatus::Running));
        let last = events.last().expect("terminal event should be emitted");
        assert_eq!(last.status, JobStatus::Completed);
        assert_eq!(last.progress, 1.0);
        assert_eq!(last.item_index, 3);
        assert_eq!(last.item_total, 3);
        assert_eq!(
            last.result
                .as_ref()
                .and_then(|r| r.get("processed_count"))
                .and_then(Value::as_u64),
            Some(3)
        );
    }

    #[tokio::test]
    async fn cancels_running_job_within_one_second() {
        let queue = JobQueue::new(1);
        let recorder = Arc::new(RecordingEmitter::default());
        let emitter: Arc<dyn ProgressEmitter> = recorder.clone();

        let started = Arc::new(tokio::sync::Notify::new());
        let started_worker = Arc::clone(&started);

        let handle = queue
            .enqueue_with_runner(
                JobKind::RemoveBg,
                JobPayload::default(),
                Arc::clone(&emitter),
                move |ctx, _payload| {
                    started_worker.notify_one();
                    for step in 0..100 {
                        if ctx.is_cancelled() {
                            return Err(AppError::ErrCancelled);
                        }
                        ctx.report_progress(step as f32 / 100.0, "working", None, step, 100);
                        std::thread::sleep(Duration::from_millis(15));
                    }
                    Ok(Some(Map::new()))
                },
            )
            .expect("enqueue should succeed");

        started.notified().await;
        let cancel_started = Instant::now();
        assert!(queue.cancel_job(&handle.job_id, &emitter));

        let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(1)).await;
        assert_eq!(status, JobStatus::Cancelled);
        assert!(cancel_started.elapsed() <= Duration::from_secs(1));

        // Cancelling an already terminal job returns false and emits no duplicate terminal event.
        assert!(!queue.cancel_job(&handle.job_id, &emitter));
        let cancelled_events = recorder
            .snapshot()
            .into_iter()
            .filter(|e| e.status == JobStatus::Cancelled)
            .count();
        assert_eq!(cancelled_events, 1);
    }

    #[tokio::test]
    async fn cancels_queued_job_before_slot_is_acquired() {
        let queue = JobQueue::new(1);
        let recorder = Arc::new(RecordingEmitter::default());
        let emitter: Arc<dyn ProgressEmitter> = recorder.clone();

        let blocker_started = Arc::new(tokio::sync::Notify::new());
        let blocker_started_worker = Arc::clone(&blocker_started);
        let release_blocker = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let release_blocker_worker = Arc::clone(&release_blocker);

        let first = queue
            .enqueue_with_runner(
                JobKind::Compress,
                JobPayload::default(),
                Arc::clone(&emitter),
                move |_ctx, _payload| {
                    blocker_started_worker.notify_one();
                    while !release_blocker_worker.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Ok(None)
                },
            )
            .expect("first job should enqueue");

        blocker_started.notified().await;

        let second = queue
            .enqueue(
                JobKind::Convert,
                JobPayload::default(),
                Arc::clone(&emitter),
            )
            .expect("second job should enqueue");

        assert!(queue.cancel_job(&second.job_id, &emitter));

        let second_status = wait_for_terminal(&queue, &second.job_id, Duration::from_secs(1)).await;
        assert_eq!(second_status, JobStatus::Cancelled);

        release_blocker.store(true, Ordering::SeqCst);
        let first_status = wait_for_terminal(&queue, &first.job_id, Duration::from_secs(2)).await;
        assert_eq!(first_status, JobStatus::Completed);

        let second_cancelled_events = recorder
            .snapshot()
            .into_iter()
            .filter(|e| e.job_id == second.job_id && e.status == JobStatus::Cancelled)
            .count();
        assert_eq!(second_cancelled_events, 1);
    }

    #[tokio::test]
    async fn enforces_semaphore_concurrency_limit() {
        let queue = JobQueue::new(2);
        let emitter: Arc<dyn ProgressEmitter> = Arc::new(RecordingEmitter::default());

        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();

        for _ in 0..4 {
            let active_ref = Arc::clone(&active);
            let peak_ref = Arc::clone(&peak);
            let handle = queue
                .enqueue_with_runner(
                    JobKind::Compress,
                    JobPayload::default(),
                    Arc::clone(&emitter),
                    move |_ctx, _payload| {
                        let current = active_ref.fetch_add(1, Ordering::SeqCst) + 1;
                        peak_ref.fetch_max(current, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(40));
                        active_ref.fetch_sub(1, Ordering::SeqCst);
                        Ok(None)
                    },
                )
                .expect("job should enqueue");
            handles.push(handle);
        }

        for handle in handles {
            let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(3)).await;
            assert_eq!(status, JobStatus::Completed);
        }

        assert!(peak.load(Ordering::SeqCst) <= 2);
    }

    #[tokio::test]
    async fn propagates_typed_app_error_code_on_failure() {
        let queue = JobQueue::new(1);
        let recorder = Arc::new(RecordingEmitter::default());
        let emitter: Arc<dyn ProgressEmitter> = recorder.clone();

        let handle = queue
            .enqueue_with_runner(
                JobKind::Convert,
                JobPayload::default(),
                emitter,
                |_ctx, _payload| Err(AppError::ErrImageDecode("corrupt header".into())),
            )
            .expect("enqueue should succeed");

        let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(2)).await;
        assert_eq!(status, JobStatus::Failed);

        let events = recorder.snapshot();
        let last = events.last().expect("failed event should be emitted");
        assert_eq!(last.status, JobStatus::Failed);
        assert_eq!(last.error_code.as_deref(), Some("ErrImageDecode"));
    }
}
