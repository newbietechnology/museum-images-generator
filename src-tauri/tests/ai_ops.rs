use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use museum_image_generator_lib::commands::ai_ops::{
    enqueue_remove_bg_job_with_runtime, validate_remove_bg_payload,
};
use museum_image_generator_lib::features::remove_bg::dto::{
    BIREFNET_LITE_MODEL_ID, RemoveBgBackgroundMode, RemoveBgBatchResult, RemoveBgMask,
    RemoveBgOptions, RemoveBgOutputFormat, RemoveBgWarning,
};
use museum_image_generator_lib::features::remove_bg::pipeline::RemoveBgModelSpec;
use museum_image_generator_lib::features::remove_bg::service::SegmentationSession;
use museum_image_generator_lib::model::catalog::{
    ModelDownloadProgressEvent, ModelFeature, ModelFormat, ModelManifest, ModelManifestEntry,
    ModelManifestUpdatedEvent,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::job::{
    JobKind, JobPayload, JobProgressEvent, JobStatus, MessageParam,
};
use museum_image_generator_lib::model::provider::ExecutionProvider;
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::job_queue::{JobQueue, ProgressEmitter};
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    DiskSpaceChecker, ModelDownloadEmitter,
};
use museum_image_generator_lib::services::ort_runtime::{
    ActiveExecutionProvider, OrtInferenceError, OrtRuntimeConfig, OrtRuntimeCore, OrtSessionFactory,
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-{prefix}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct NoopModelEmitter;

impl ModelDownloadEmitter for NoopModelEmitter {
    fn emit_progress(&self, _event: ModelDownloadProgressEvent) {}
    fn emit_manifest_updated(&self, _event: ModelManifestUpdatedEvent) {}
}

struct UnlimitedDiskChecker;

impl DiskSpaceChecker for UnlimitedDiskChecker {
    fn available_bytes(&self, _dir: &Path) -> Result<u64, AppError> {
        Ok(u64::MAX)
    }
}

#[derive(Default)]
struct RecordingJobEmitter {
    events: Mutex<Vec<JobProgressEvent>>,
}

impl RecordingJobEmitter {
    fn snapshot(&self) -> Vec<JobProgressEvent> {
        self.events.lock().expect("lock job events").clone()
    }
}

impl ProgressEmitter for RecordingJobEmitter {
    fn emit_progress(&self, event: JobProgressEvent) {
        self.events.lock().expect("lock job events").push(event);
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn setup_env(install_model: bool) -> (TempTestDir, ConfigStore, ModelManager) {
    let temp = TempTestDir::new("ai-ops");
    let settings_path = temp.path().join("settings.json");
    let models_dir = temp.path().join("models");
    fs::create_dir_all(&models_dir).expect("create models dir");

    let weights = b"synthetic-birefnet-onnx-payload".to_vec();
    let entry = ModelManifestEntry {
        id: BIREFNET_LITE_MODEL_ID.to_string(),
        name: "BiRefNet-lite".to_string(),
        feature: ModelFeature::RemoveBg,
        format: ModelFormat::Onnx,
        version: "1.0.0".to_string(),
        url: "https://example.invalid/birefnet-lite.onnx".to_string(),
        sha256: sha256_hex(&weights),
        size_bytes: weights.len() as u64,
        license: "MIT".to_string(),
        default: true,
        min_ram_mb: 1024,
    };

    if install_model {
        fs::write(models_dir.join(entry.filename()), &weights).expect("write test model");
    }

    let manifest = ModelManifest {
        manifest_version: 1,
        updated_at: "2026-12-26T00:00:00Z".to_string(),
        models: vec![entry],
    };

    let store = ConfigStore::with_defaults(settings_path);
    let manager = ModelManager::with_dependencies(
        store.clone(),
        models_dir,
        Some(manifest),
        Arc::new(UnlimitedDiskChecker),
        Arc::new(NoopModelEmitter),
    );
    (temp, store, manager)
}

fn write_subject_png(path: &Path, width: u32, height: u32) {
    let mut img = RgbImage::new(width, height);
    let x0 = width / 4;
    let x1 = (width * 3) / 4;
    let y0 = height / 4;
    let y1 = (height * 3) / 4;

    for y in 0..height {
        for x in 0..width {
            let is_fg = x >= x0 && x < x1 && y >= y0 && y < y1;
            let px = if is_fg {
                Rgb([240, 240, 240])
            } else {
                Rgb([15, 15, 15])
            };
            img.put_pixel(x, y, px);
        }
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    DynamicImage::ImageRgb8(img)
        .save_with_format(path, ImageFormat::Png)
        .expect("save subject png");
}

struct MockSegmentationSession {
    provider: ActiveExecutionProvider,
    delay: Duration,
    calls: Arc<AtomicUsize>,
}

impl SegmentationSession for MockSegmentationSession {
    fn run_segmentation(
        &mut self,
        image: &DynamicImage,
        _spec: &RemoveBgModelSpec,
    ) -> Result<RemoveBgMask, OrtInferenceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }

        let w = image.width();
        let h = image.height();
        let mut alpha = vec![0u8; (w as usize) * (h as usize)];
        for y in (h / 4)..((h * 3) / 4) {
            for x in (w / 4)..((w * 3) / 4) {
                alpha[(y as usize) * (w as usize) + (x as usize)] = 255;
            }
        }
        let _ = self.provider;
        Ok(RemoveBgMask::from_alpha(w, h, alpha)?)
    }
}

#[derive(Clone)]
struct MockOrtFactory {
    fail_dml_init: Arc<AtomicBool>,
    delay: Duration,
    calls: Arc<AtomicUsize>,
}

impl MockOrtFactory {
    fn new(fail_dml_init: bool, delay: Duration) -> Self {
        Self {
            fail_dml_init: Arc::new(AtomicBool::new(fail_dml_init)),
            delay,
            calls: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl OrtSessionFactory for MockOrtFactory {
    type Session = MockSegmentationSession;

    fn directml_supported(&self) -> bool {
        true
    }

    fn create_session(
        &self,
        _model_path: &Path,
        provider: ActiveExecutionProvider,
        _config: &OrtRuntimeConfig,
    ) -> Result<Self::Session, String> {
        if provider == ActiveExecutionProvider::DirectMl
            && self.fail_dml_init.load(Ordering::SeqCst)
        {
            return Err("Simulated DirectML initialization failure".to_string());
        }
        Ok(MockSegmentationSession {
            provider,
            delay: self.delay,
            calls: Arc::clone(&self.calls),
        })
    }
}

fn options_to_map(options: &RemoveBgOptions) -> Map<String, Value> {
    match serde_json::to_value(options).expect("serialize RemoveBgOptions") {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

async fn wait_for_terminal_job(queue: &JobQueue, job_id: &str, timeout: Duration) -> JobStatus {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(summary) = queue.list_jobs().into_iter().find(|j| j.job_id == job_id)
            && summary.status.is_terminal()
        {
            return summary.status;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("Timed out waiting for job {job_id} to terminate");
}

#[test]
fn validate_remove_bg_payload_rejects_empty_and_invalid_options() {
    let empty_payload = JobPayload::default();
    assert!(matches!(
        validate_remove_bg_payload(&empty_payload),
        Err(AppError::ErrValidation(_))
    ));

    let blank_input_payload = JobPayload {
        inputs: vec!["   ".to_string()],
        output_dir: None,
        options: Map::new(),
    };
    assert!(matches!(
        validate_remove_bg_payload(&blank_input_payload),
        Err(AppError::ErrValidation(_))
    ));

    let invalid_format_payload = JobPayload {
        inputs: vec!["sample.png".to_string()],
        output_dir: None,
        options: options_to_map(&RemoveBgOptions {
            background: RemoveBgBackgroundMode::Transparent,
            output_format: RemoveBgOutputFormat::Jpeg,
            ..RemoveBgOptions::default()
        }),
    };
    assert!(matches!(
        validate_remove_bg_payload(&invalid_format_payload),
        Err(AppError::ErrValidation(_))
    ));

    let valid_payload = JobPayload {
        inputs: vec!["sample.png".to_string()],
        output_dir: None,
        options: options_to_map(&RemoveBgOptions {
            background: RemoveBgBackgroundMode::Transparent,
            output_format: RemoveBgOutputFormat::Png,
            edge_feather_px: 2,
            edge_decontaminate: true,
            ..RemoveBgOptions::default()
        }),
    };
    let parsed = validate_remove_bg_payload(&valid_payload).expect("valid payload");
    assert_eq!(parsed.edge_feather_px, 2);
    assert!(parsed.edge_decontaminate);
}

#[tokio::test]
async fn enqueue_remove_bg_job_processes_single_image_and_emits_progress() {
    let (temp, store, manager) = setup_env(true);
    let factory = MockOrtFactory::new(false, Duration::ZERO);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory.clone(),
    );
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());

    let input_path = temp.path().join("single.png");
    let output_dir = temp.path().join("out");
    write_subject_png(&input_path, 32, 32);

    let payload = JobPayload {
        inputs: vec![input_path.to_string_lossy().into_owned()],
        output_dir: Some(output_dir.to_string_lossy().into_owned()),
        options: options_to_map(&RemoveBgOptions {
            background: RemoveBgBackgroundMode::Transparent,
            output_format: RemoveBgOutputFormat::Png,
            ..RemoveBgOptions::default()
        }),
    };

    let handle = enqueue_remove_bg_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        payload,
        emitter.clone(),
    )
    .expect("enqueue single remove_bg job");

    let status = wait_for_terminal_job(&queue, &handle.job_id, Duration::from_secs(5)).await;
    assert_eq!(status, JobStatus::Completed);
    assert_eq!(factory.calls.load(Ordering::SeqCst), 1);

    let events = emitter.snapshot();
    assert!(events.iter().all(|e| e.kind == JobKind::RemoveBg));
    assert!(events.iter().any(|e| e.status == JobStatus::Queued));
    assert!(events.iter().any(|e| e.status == JobStatus::Running));

    let completed = events
        .iter()
        .find(|e| e.status == JobStatus::Completed)
        .expect("completed event");
    let result_map = completed.result.clone().expect("completed result map");
    let batch: RemoveBgBatchResult =
        serde_json::from_value(Value::Object(result_map)).expect("deserialize RemoveBgBatchResult");
    assert_eq!(batch.processed_count, 1);
    assert_eq!(batch.failed_count, 0);
    assert_eq!(batch.skipped_count, 0);
    assert_eq!(batch.items.len(), 1);

    let out_path = PathBuf::from(batch.items[0].output_path.as_ref().expect("output path"));
    assert!(out_path.is_file());
    let decoded = image::open(&out_path).expect("open output png").to_rgba8();
    assert_eq!(decoded.get_pixel(0, 0).0[3], 0);
    assert_eq!(decoded.get_pixel(16, 16).0[3], 255);
}

#[tokio::test]
async fn enqueue_remove_bg_job_processes_20_image_folder_batch_with_error_isolation() {
    let (temp, store, manager) = setup_env(true);
    let factory = MockOrtFactory::new(false, Duration::ZERO);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory.clone(),
    );
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());

    let input_root = temp.path().join("batch_in");
    let output_dir = temp.path().join("batch_out");
    for idx in 0..20 {
        let subdir = if idx % 2 == 0 { "set_a" } else { "set_b" };
        write_subject_png(
            &input_root.join(subdir).join(format!("item_{idx:02}.png")),
            24,
            24,
        );
    }
    let corrupt_path = input_root.join("set_b").join("corrupt.png");
    fs::write(&corrupt_path, b"not-a-valid-png").expect("write corrupt file");

    let payload = JobPayload {
        inputs: vec![input_root.to_string_lossy().into_owned()],
        output_dir: Some(output_dir.to_string_lossy().into_owned()),
        options: options_to_map(&RemoveBgOptions {
            background: RemoveBgBackgroundMode::Transparent,
            output_format: RemoveBgOutputFormat::Png,
            preserve_folder_structure: true,
            ..RemoveBgOptions::default()
        }),
    };

    let handle = enqueue_remove_bg_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        payload,
        emitter.clone(),
    )
    .expect("enqueue batch remove_bg job");

    let status = wait_for_terminal_job(&queue, &handle.job_id, Duration::from_secs(10)).await;
    assert_eq!(status, JobStatus::Completed);
    assert_eq!(factory.calls.load(Ordering::SeqCst), 20);

    let events = emitter.snapshot();
    let item_events: Vec<&JobProgressEvent> = events
        .iter()
        .filter(|e| e.message_key == "job_processing_item")
        .collect();
    assert_eq!(item_events.len(), 21);
    assert_eq!(item_events.last().expect("last item event").item_index, 21);
    assert_eq!(item_events.last().expect("last item event").item_total, 21);
    let last_params = item_events
        .last()
        .expect("last item event")
        .message_params
        .as_ref()
        .expect("message params");
    assert_eq!(last_params.get("current"), Some(&MessageParam::Uint(21)));
    assert_eq!(last_params.get("total"), Some(&MessageParam::Uint(21)));

    let completed = events
        .iter()
        .find(|e| e.status == JobStatus::Completed)
        .expect("completed event");
    let batch: RemoveBgBatchResult =
        serde_json::from_value(Value::Object(completed.result.clone().expect("result")))
            .expect("deserialize batch result");
    assert_eq!(batch.processed_count, 20);
    assert_eq!(batch.failed_count, 1);
    assert_eq!(batch.items.len(), 21);

    let failed_item = batch
        .items
        .iter()
        .find(|item| item.error_code.is_some())
        .expect("isolated failed item");
    assert_eq!(failed_item.error_code.as_deref(), Some("ErrImageDecode"));

    let mirrored_outputs = batch
        .items
        .iter()
        .filter_map(|item| item.output_path.as_deref())
        .filter(|path| path.contains("set_a") || path.contains("set_b"))
        .count();
    assert_eq!(mirrored_outputs, 20);
}

#[tokio::test]
async fn enqueue_remove_bg_job_surfaces_directml_fallback_and_missing_model_errors() {
    // 1) DirectML init failure -> automatic CPU fallback with non-fatal warning.
    let (temp_ok, store_ok, manager_ok) = setup_env(true);
    let fallback_factory = MockOrtFactory::new(true, Duration::ZERO);
    let runtime_ok = OrtRuntimeCore::with_factory(
        store_ok.clone(),
        manager_ok.clone(),
        OrtRuntimeConfig::default(),
        fallback_factory,
    );
    let queue_ok = JobQueue::new(1);
    let emitter_ok = Arc::new(RecordingJobEmitter::default());

    let input_ok = temp_ok.path().join("fallback.png");
    write_subject_png(&input_ok, 24, 24);
    let handle_ok = enqueue_remove_bg_job_with_runtime(
        &queue_ok,
        &store_ok,
        &manager_ok,
        &runtime_ok,
        JobPayload {
            inputs: vec![input_ok.to_string_lossy().into_owned()],
            output_dir: Some(temp_ok.path().join("out").to_string_lossy().into_owned()),
            options: Map::new(),
        },
        emitter_ok.clone(),
    )
    .expect("enqueue fallback job");

    let status_ok =
        wait_for_terminal_job(&queue_ok, &handle_ok.job_id, Duration::from_secs(5)).await;
    assert_eq!(status_ok, JobStatus::Completed);
    let completed_ok = emitter_ok
        .snapshot()
        .into_iter()
        .find(|e| e.status == JobStatus::Completed)
        .expect("completed event");
    let batch_ok: RemoveBgBatchResult =
        serde_json::from_value(Value::Object(completed_ok.result.expect("result")))
            .expect("deserialize fallback result");
    assert!(batch_ok.fallback_to_cpu);
    assert_eq!(
        batch_ok.items[0].active_provider,
        Some(ExecutionProvider::Cpu)
    );
    assert!(
        batch_ok.items[0]
            .warnings
            .contains(&RemoveBgWarning::DirectMlFallbackToCpu)
    );

    // 2) Missing model weights -> job terminates as Failed with ErrModelMissing.
    let (temp_missing, store_missing, manager_missing) = setup_env(false);
    let runtime_missing = OrtRuntimeCore::with_factory(
        store_missing.clone(),
        manager_missing.clone(),
        OrtRuntimeConfig::default(),
        MockOrtFactory::new(false, Duration::ZERO),
    );
    let queue_missing = JobQueue::new(1);
    let emitter_missing = Arc::new(RecordingJobEmitter::default());

    let input_missing = temp_missing.path().join("missing_model.png");
    write_subject_png(&input_missing, 16, 16);
    let handle_missing = enqueue_remove_bg_job_with_runtime(
        &queue_missing,
        &store_missing,
        &manager_missing,
        &runtime_missing,
        JobPayload {
            inputs: vec![input_missing.to_string_lossy().into_owned()],
            output_dir: None,
            options: Map::new(),
        },
        emitter_missing.clone(),
    )
    .expect("enqueue missing-model job");

    let status_missing = wait_for_terminal_job(
        &queue_missing,
        &handle_missing.job_id,
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(status_missing, JobStatus::Failed);
    let failed_event = emitter_missing
        .snapshot()
        .into_iter()
        .find(|e| e.status == JobStatus::Failed)
        .expect("failed event");
    assert_eq!(failed_event.error_code.as_deref(), Some("ErrModelMissing"));
}

#[tokio::test]
async fn enqueue_remove_bg_job_cancels_cleanly_mid_batch() {
    let (temp, store, manager) = setup_env(true);
    let factory = MockOrtFactory::new(false, Duration::from_millis(80));
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory.clone(),
    );
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());

    let mut inputs = Vec::new();
    for idx in 0..8 {
        let path = temp.path().join(format!("cancel_{idx}.png"));
        write_subject_png(&path, 16, 16);
        inputs.push(path.to_string_lossy().into_owned());
    }

    let handle = enqueue_remove_bg_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs,
            output_dir: Some(temp.path().join("out").to_string_lossy().into_owned()),
            options: Map::new(),
        },
        emitter.clone(),
    )
    .expect("enqueue cancellable batch");

    tokio::time::sleep(Duration::from_millis(40)).await;
    let emitter_trait: Arc<dyn ProgressEmitter> = emitter.clone();
    assert!(queue.cancel_job(&handle.job_id, &emitter_trait));

    let status = wait_for_terminal_job(&queue, &handle.job_id, Duration::from_secs(5)).await;
    assert_eq!(status, JobStatus::Cancelled);
    assert!(factory.calls.load(Ordering::SeqCst) < 8);
}
