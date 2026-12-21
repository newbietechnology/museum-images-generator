use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::job::{JobKind, JobPayload, JobProgressEvent, JobStatus};
use museum_image_generator_lib::services::job_queue::{
    JobQueue, MAX_CONCURRENT_JOBS, MIN_CONCURRENT_JOBS, ProgressEmitter,
};
use serde_json::{Map, Value};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
    let release_blocker = Arc::new(AtomicBool::new(false));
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

#[tokio::test]
async fn mock_batch_job_streams_live_progress_and_cancels_instantly_with_consistent_list_jobs() {
    let queue = JobQueue::new(1);
    let recorder = Arc::new(RecordingEmitter::default());
    let emitter: Arc<dyn ProgressEmitter> = recorder.clone();

    let mid_progress = Arc::new(tokio::sync::Notify::new());
    let mid_progress_worker = Arc::clone(&mid_progress);

    let payload = JobPayload {
        inputs: (1..=10).map(|i| format!("img-{i}.png")).collect(),
        ..Default::default()
    };

    let handle = queue
        .enqueue_with_runner(
            JobKind::Compress,
            payload,
            Arc::clone(&emitter),
            move |ctx, payload| {
                let total = payload.inputs.len();
                for idx in 1..=total {
                    if ctx.is_cancelled() {
                        return Err(AppError::ErrCancelled);
                    }
                    ctx.report_progress(
                        idx as f32 / total as f32,
                        "common_status_processing",
                        None,
                        idx,
                        total,
                    );
                    if idx == 3 {
                        mid_progress_worker.notify_one();
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Ok(Some(Map::new()))
            },
        )
        .expect("enqueue mock batch job");

    // Wait until live progress ticks have been emitted, then cancel immediately.
    mid_progress.notified().await;
    let cancel_started = Instant::now();
    assert!(queue.cancel_job(&handle.job_id, &emitter));

    let terminal = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(1)).await;
    assert_eq!(terminal, JobStatus::Cancelled);
    assert!(
        cancel_started.elapsed() < Duration::from_millis(500),
        "cancellation should be nearly instantaneous"
    );

    let events = recorder.snapshot();
    assert_eq!(events.first().map(|e| e.status), Some(JobStatus::Queued));
    let running_ticks: Vec<&JobProgressEvent> = events
        .iter()
        .filter(|e| e.status == JobStatus::Running && e.item_index > 0)
        .collect();
    assert!(
        running_ticks.len() >= 3,
        "expected at least 3 live progress ticks before cancel, got {}",
        running_ticks.len()
    );
    assert!(
        running_ticks
            .windows(2)
            .all(|pair| pair[1].progress >= pair[0].progress),
        "progress must advance monotonically"
    );

    let last = events.last().expect("terminal cancelled event");
    assert_eq!(last.status, JobStatus::Cancelled);
    assert_eq!(last.error_code.as_deref(), Some("ErrCancelled"));

    let summary = queue
        .list_jobs()
        .into_iter()
        .find(|job| job.job_id == handle.job_id)
        .expect("cancelled job should remain listed");
    assert_eq!(summary.status, JobStatus::Cancelled);
    assert_eq!(summary.error_code.as_deref(), Some("ErrCancelled"));
    assert_eq!(summary.item_total, 10);
}
