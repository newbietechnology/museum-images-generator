use image::{DynamicImage, GrayImage, ImageFormat, Luma, Rgb, RgbImage, Rgba, RgbaImage};
use museum_image_generator_lib::commands::ai_ops::{
    enqueue_inpaint_job_with_runtime, enqueue_remove_bg_job_with_runtime,
    enqueue_upscale_job_with_runtime, validate_inpaint_payload, validate_remove_bg_payload,
    validate_upscale_payload,
};
use museum_image_generator_lib::features::erase_object::dto::{
    EraseItemResult, EraseMaskSource, MIGAN_MODEL_ID,
};
use museum_image_generator_lib::features::erase_object::pipeline::InpaintModelSpec;
use museum_image_generator_lib::features::erase_object::service::InpaintSession;
use museum_image_generator_lib::features::remove_bg::dto::{
    BIREFNET_LITE_MODEL_ID, RemoveBgBackgroundMode, RemoveBgBatchResult, RemoveBgMask,
    RemoveBgOptions, RemoveBgOutputFormat, RemoveBgWarning,
};
use museum_image_generator_lib::features::remove_bg::pipeline::RemoveBgModelSpec;
use museum_image_generator_lib::features::remove_bg::service::SegmentationSession;
use museum_image_generator_lib::features::upscale::dto::{
    REALESR_GENERAL_X4V3_MODEL_ID, UpscaleItemResult, UpscaleOptions, UpscaleOutputFormat,
    UpscaleScale,
};
use museum_image_generator_lib::features::upscale::pipeline::UpscaleModelSpec;
use museum_image_generator_lib::features::upscale::service::SuperResolutionSession;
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
        companions: Vec::new(),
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

fn setup_model_env(
    feature: ModelFeature,
    model_id: &str,
    install_model: bool,
) -> (TempTestDir, ConfigStore, ModelManager) {
    let temp = TempTestDir::new("ai-ops-model");
    let settings_path = temp.path().join("settings.json");
    let models_dir = temp.path().join("models");
    fs::create_dir_all(&models_dir).expect("create models dir");

    let weights = format!("synthetic-{model_id}-onnx-payload").into_bytes();
    let entry = ModelManifestEntry {
        id: model_id.to_string(),
        name: model_id.to_string(),
        feature,
        format: ModelFormat::Onnx,
        version: "1.0.0".to_string(),
        url: format!("https://example.invalid/{model_id}.onnx"),
        sha256: sha256_hex(&weights),
        size_bytes: weights.len() as u64,
        license: "MIT".to_string(),
        default: true,
        min_ram_mb: 1024,
        companions: Vec::new(),
    };

    if install_model {
        fs::write(models_dir.join(entry.filename()), &weights).expect("write test model");
    }

    let manifest = ModelManifest {
        manifest_version: 1,
        updated_at: "2026-12-28T00:00:00Z".to_string(),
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

struct MockSuperResolutionSession {
    delay: Duration,
    calls: Arc<AtomicUsize>,
}

impl SuperResolutionSession for MockSuperResolutionSession {
    fn run_tile(
        &mut self,
        tile: &RgbImage,
        spec: &UpscaleModelSpec,
    ) -> Result<RgbImage, OrtInferenceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        let scale = spec.native_scale;
        let out_w = tile.width() * scale;
        let out_h = tile.height() * scale;
        let mut out = RgbImage::new(out_w, out_h);
        for y in 0..out_h {
            for x in 0..out_w {
                out.put_pixel(x, y, *tile.get_pixel(x / scale, y / scale));
            }
        }
        Ok(out)
    }
}

#[derive(Clone)]
struct MockUpscaleOrtFactory {
    delay: Duration,
    calls: Arc<AtomicUsize>,
}

impl MockUpscaleOrtFactory {
    fn new(delay: Duration) -> Self {
        Self {
            delay,
            calls: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl OrtSessionFactory for MockUpscaleOrtFactory {
    type Session = MockSuperResolutionSession;

    fn directml_supported(&self) -> bool {
        false
    }

    fn create_session(
        &self,
        _model_path: &Path,
        _provider: ActiveExecutionProvider,
        _config: &OrtRuntimeConfig,
    ) -> Result<Self::Session, String> {
        Ok(MockSuperResolutionSession {
            delay: self.delay,
            calls: self.calls.clone(),
        })
    }
}

#[test]
fn validate_upscale_payload_enforces_single_input_and_options() {
    let empty = JobPayload::default();
    assert!(matches!(
        validate_upscale_payload(&empty),
        Err(AppError::ErrValidation(_))
    ));

    let multi = JobPayload {
        inputs: vec!["a.png".to_string(), "b.png".to_string()],
        output_dir: None,
        options: Map::new(),
    };
    assert!(matches!(
        validate_upscale_payload(&multi),
        Err(AppError::ErrValidation(_))
    ));

    let blank = JobPayload {
        inputs: vec!["   ".to_string()],
        output_dir: None,
        options: Map::new(),
    };
    assert!(matches!(
        validate_upscale_payload(&blank),
        Err(AppError::ErrValidation(_))
    ));

    let mut bad_opts = Map::new();
    bad_opts.insert("scale".to_string(), Value::String("3x".to_string()));
    let bad_scale = JobPayload {
        inputs: vec!["a.png".to_string()],
        output_dir: None,
        options: bad_opts,
    };
    assert!(matches!(
        validate_upscale_payload(&bad_scale),
        Err(AppError::ErrValidation(_))
    ));

    let mut valid_opts = Map::new();
    valid_opts.insert("scale".to_string(), Value::String("6x".to_string()));
    let valid = JobPayload {
        inputs: vec!["a.png".to_string()],
        output_dir: None,
        options: valid_opts,
    };
    let parsed = validate_upscale_payload(&valid).expect("valid upscale payload");
    assert_eq!(parsed.scale, UpscaleScale::X6);
}

#[tokio::test]
async fn enqueue_upscale_job_emits_tile_progress_and_writes_output() {
    let (temp, store, manager) =
        setup_model_env(ModelFeature::Upscale, REALESR_GENERAL_X4V3_MODEL_ID, true);
    let factory = MockUpscaleOrtFactory::new(Duration::ZERO);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory.clone(),
    );
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());

    let input_path = temp.path().join("photo.png");
    write_subject_png(&input_path, 128, 128);
    let out_dir = temp.path().join("out");

    let opts = UpscaleOptions {
        scale: UpscaleScale::X4,
        tile_size: Some(64),
        tile_pad: 8,
        output_format: UpscaleOutputFormat::Png,
        ..UpscaleOptions::default()
    };
    let opts_map = match serde_json::to_value(&opts).expect("serialize upscale opts") {
        Value::Object(map) => map,
        _ => unreachable!(),
    };

    let handle = enqueue_upscale_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![input_path.to_string_lossy().into_owned()],
            output_dir: Some(out_dir.to_string_lossy().into_owned()),
            options: opts_map,
        },
        emitter.clone(),
    )
    .expect("enqueue upscale job");

    let status = wait_for_terminal_job(&queue, &handle.job_id, Duration::from_secs(5)).await;
    assert_eq!(status, JobStatus::Completed);

    let events = emitter.snapshot();
    let tile_events: Vec<&JobProgressEvent> = events
        .iter()
        .filter(|e| e.message_key == "job_upscale_tile")
        .collect();
    assert_eq!(tile_events.len(), 4);
    for (idx, event) in tile_events.iter().enumerate() {
        let expected_tile = idx + 1;
        assert_eq!(event.kind, JobKind::Upscale);
        assert_eq!(event.item_index, expected_tile);
        assert_eq!(event.item_total, 4);
        let params = event.message_params.as_ref().expect("tile message params");
        assert_eq!(
            params.get("label"),
            Some(&MessageParam::Text(format!("Tile {expected_tile}/4")))
        );
    }

    let completed = events
        .iter()
        .find(|e| e.status == JobStatus::Completed)
        .expect("completed event");
    let item: UpscaleItemResult =
        serde_json::from_value(Value::Object(completed.result.clone().expect("result")))
            .expect("deserialize UpscaleItemResult");
    assert_eq!(item.source_width, 128);
    assert_eq!(item.source_height, 128);
    assert_eq!(item.output_width, 512);
    assert_eq!(item.output_height, 512);
    assert_eq!(item.tile_count, 4);
    let output_path = PathBuf::from(item.output_path.expect("output path"));
    assert!(output_path.is_file());
}

#[tokio::test]
async fn enqueue_upscale_job_rejects_oversized_webp_and_missing_model() {
    // 1) WebP output > 16,383 px fails fast with ErrValidation before tile inference.
    let (temp, store, manager) =
        setup_model_env(ModelFeature::Upscale, REALESR_GENERAL_X4V3_MODEL_ID, true);
    let factory = MockUpscaleOrtFactory::new(Duration::ZERO);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory.clone(),
    );
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());

    let wide_path = temp.path().join("wide.png");
    write_subject_png(&wide_path, 2048, 8);
    let opts = UpscaleOptions {
        scale: UpscaleScale::X8,
        output_format: UpscaleOutputFormat::Webp,
        ..UpscaleOptions::default()
    };
    let opts_map = match serde_json::to_value(&opts).expect("serialize opts") {
        Value::Object(map) => map,
        _ => unreachable!(),
    };

    let handle = enqueue_upscale_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![wide_path.to_string_lossy().into_owned()],
            output_dir: Some(temp.path().join("out").to_string_lossy().into_owned()),
            options: opts_map,
        },
        emitter.clone(),
    )
    .expect("enqueue oversized webp upscale");

    let status = wait_for_terminal_job(&queue, &handle.job_id, Duration::from_secs(5)).await;
    assert_eq!(status, JobStatus::Failed);
    let failed = emitter
        .snapshot()
        .into_iter()
        .find(|e| e.status == JobStatus::Failed)
        .expect("failed event");
    assert_eq!(failed.error_code.as_deref(), Some("ErrValidation"));
    assert_eq!(factory.calls.load(Ordering::SeqCst), 0);

    // 2) Missing model fails fast with ErrModelMissing.
    let (temp_missing, store_missing, manager_missing) =
        setup_model_env(ModelFeature::Upscale, REALESR_GENERAL_X4V3_MODEL_ID, false);
    let runtime_missing = OrtRuntimeCore::with_factory(
        store_missing.clone(),
        manager_missing.clone(),
        OrtRuntimeConfig::default(),
        MockUpscaleOrtFactory::new(Duration::ZERO),
    );
    let queue_missing = JobQueue::new(1);
    let emitter_missing = Arc::new(RecordingJobEmitter::default());
    let small_path = temp_missing.path().join("small.png");
    write_subject_png(&small_path, 32, 32);

    let handle_missing = enqueue_upscale_job_with_runtime(
        &queue_missing,
        &store_missing,
        &manager_missing,
        &runtime_missing,
        JobPayload {
            inputs: vec![small_path.to_string_lossy().into_owned()],
            output_dir: None,
            options: Map::new(),
        },
        emitter_missing.clone(),
    )
    .expect("enqueue missing model upscale");

    let status_missing = wait_for_terminal_job(
        &queue_missing,
        &handle_missing.job_id,
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(status_missing, JobStatus::Failed);
    let failed_missing = emitter_missing
        .snapshot()
        .into_iter()
        .find(|e| e.status == JobStatus::Failed)
        .expect("failed event");
    assert_eq!(
        failed_missing.error_code.as_deref(),
        Some("ErrModelMissing")
    );
}

#[tokio::test]
async fn enqueue_upscale_job_cancels_mid_tile_without_writing_output() {
    let (temp, store, manager) =
        setup_model_env(ModelFeature::Upscale, REALESR_GENERAL_X4V3_MODEL_ID, true);
    let factory = MockUpscaleOrtFactory::new(Duration::from_millis(60));
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory.clone(),
    );
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());

    let input_path = temp.path().join("tiled.png");
    write_subject_png(&input_path, 192, 192);
    let out_dir = temp.path().join("out");

    let opts = UpscaleOptions {
        scale: UpscaleScale::X4,
        tile_size: Some(64),
        tile_pad: 8,
        output_format: UpscaleOutputFormat::Png,
        ..UpscaleOptions::default()
    };
    let opts_map = match serde_json::to_value(&opts).expect("serialize opts") {
        Value::Object(map) => map,
        _ => unreachable!(),
    };

    let handle = enqueue_upscale_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![input_path.to_string_lossy().into_owned()],
            output_dir: Some(out_dir.to_string_lossy().into_owned()),
            options: opts_map,
        },
        emitter.clone(),
    )
    .expect("enqueue cancellable upscale");

    tokio::time::sleep(Duration::from_millis(30)).await;
    let emitter_trait: Arc<dyn ProgressEmitter> = emitter.clone();
    assert!(queue.cancel_job(&handle.job_id, &emitter_trait));

    let status = wait_for_terminal_job(&queue, &handle.job_id, Duration::from_secs(5)).await;
    assert_eq!(status, JobStatus::Cancelled);
    assert!(factory.calls.load(Ordering::SeqCst) < 9);
    let written_files = fs::read_dir(&out_dir)
        .map(|entries| entries.count())
        .unwrap_or(0);
    assert_eq!(written_files, 0);
}

fn encode_test_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn write_gray_mask_png(path: &Path, width: u32, height: u32, fill_center: bool) {
    let mut mask = GrayImage::from_pixel(width, height, Luma([0]));
    if fill_center {
        for y in (height / 4)..((height * 3) / 4) {
            for x in (width / 4)..((width * 3) / 4) {
                mask.put_pixel(x, y, Luma([255]));
            }
        }
    }
    DynamicImage::ImageLuma8(mask)
        .save_with_format(path, ImageFormat::Png)
        .expect("save gray mask png");
}

fn encode_alpha_mask_png_data_url(width: u32, height: u32, fill_center: bool) -> String {
    let mut rgba = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));
    if fill_center {
        for y in (height / 4)..((height * 3) / 4) {
            for x in (width / 4)..((width * 3) / 4) {
                rgba.put_pixel(x, y, Rgba([236, 72, 153, 255]));
            }
        }
    }
    let mut bytes = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut bytes);
    DynamicImage::ImageRgba8(rgba)
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("encode alpha mask png");
    format!("data:image/png;base64,{}", encode_test_base64(&bytes))
}

struct MockInpaintSession {
    delay: Duration,
    calls: Arc<AtomicUsize>,
}

impl InpaintSession for MockInpaintSession {
    fn run_inpaint(
        &mut self,
        crop_rgb: &RgbImage,
        crop_mask: &GrayImage,
        _spec: &InpaintModelSpec,
    ) -> Result<RgbImage, OrtInferenceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        let mut out = crop_rgb.clone();
        for (x, y, px) in out.enumerate_pixels_mut() {
            if crop_mask.get_pixel(x, y).0[0] >= 128 {
                *px = Rgb([15, 15, 15]);
            }
        }
        Ok(out)
    }
}

#[derive(Clone)]
struct MockInpaintOrtFactory {
    delay: Duration,
    calls: Arc<AtomicUsize>,
}

impl MockInpaintOrtFactory {
    fn new(delay: Duration) -> Self {
        Self {
            delay,
            calls: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl OrtSessionFactory for MockInpaintOrtFactory {
    type Session = MockInpaintSession;

    fn directml_supported(&self) -> bool {
        false
    }

    fn create_session(
        &self,
        _model_path: &Path,
        _provider: ActiveExecutionProvider,
        _config: &OrtRuntimeConfig,
    ) -> Result<Self::Session, String> {
        Ok(MockInpaintSession {
            delay: self.delay,
            calls: self.calls.clone(),
        })
    }
}

#[test]
fn validate_inpaint_payload_enforces_single_input_and_exclusive_mask_source() {
    let empty = JobPayload::default();
    assert!(matches!(
        validate_inpaint_payload(&empty),
        Err(AppError::ErrValidation(_))
    ));

    let multi = JobPayload {
        inputs: vec!["a.png".to_string(), "b.png".to_string()],
        output_dir: None,
        options: Map::new(),
    };
    assert!(matches!(
        validate_inpaint_payload(&multi),
        Err(AppError::ErrValidation(_))
    ));

    let missing_mask = JobPayload {
        inputs: vec!["a.png".to_string()],
        output_dir: None,
        options: Map::new(),
    };
    assert!(matches!(
        validate_inpaint_payload(&missing_mask),
        Err(AppError::ErrValidation(_))
    ));

    let mut both_masks = Map::new();
    both_masks.insert(
        "mask_path".to_string(),
        Value::String("mask.png".to_string()),
    );
    both_masks.insert(
        "mask_png_base64".to_string(),
        Value::String("AAAA".to_string()),
    );
    let conflict = JobPayload {
        inputs: vec!["a.png".to_string()],
        output_dir: None,
        options: both_masks,
    };
    assert!(matches!(
        validate_inpaint_payload(&conflict),
        Err(AppError::ErrValidation(_))
    ));

    let mut valid_opts = Map::new();
    valid_opts.insert(
        "mask_path".to_string(),
        Value::String("mask.png".to_string()),
    );
    let valid = JobPayload {
        inputs: vec!["a.png".to_string()],
        output_dir: None,
        options: valid_opts,
    };
    let (_, source) = validate_inpaint_payload(&valid).expect("valid inpaint payload");
    assert_eq!(source, EraseMaskSource::Path(PathBuf::from("mask.png")));
}

#[tokio::test]
async fn enqueue_inpaint_job_ingests_mask_path_and_writes_output() {
    let (temp, store, manager) = setup_model_env(ModelFeature::EraseObject, MIGAN_MODEL_ID, true);
    let factory = MockInpaintOrtFactory::new(Duration::ZERO);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory.clone(),
    );
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());

    let input_path = temp.path().join("scene.png");
    let mask_path = temp.path().join("mask.png");
    let out_dir = temp.path().join("out");
    write_subject_png(&input_path, 32, 32);
    write_gray_mask_png(&mask_path, 32, 32, true);

    let mut options = Map::new();
    options.insert(
        "mask_path".to_string(),
        Value::String(mask_path.to_string_lossy().into_owned()),
    );

    let handle = enqueue_inpaint_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![input_path.to_string_lossy().into_owned()],
            output_dir: Some(out_dir.to_string_lossy().into_owned()),
            options,
        },
        emitter.clone(),
    )
    .expect("enqueue inpaint job via mask_path");

    let status = wait_for_terminal_job(&queue, &handle.job_id, Duration::from_secs(5)).await;
    assert_eq!(status, JobStatus::Completed);

    let completed = emitter
        .snapshot()
        .into_iter()
        .find(|e| e.status == JobStatus::Completed)
        .expect("completed event");
    let item: EraseItemResult =
        serde_json::from_value(Value::Object(completed.result.expect("result")))
            .expect("deserialize EraseItemResult");
    assert_eq!(item.width, 32);
    assert_eq!(item.height, 32);
    assert!(item.mask_coverage > 0.0);
    let output_path = PathBuf::from(item.output_path.expect("output path"));
    assert!(output_path.is_file());
    assert_eq!(factory.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn enqueue_inpaint_job_ingests_data_url_alpha_png_base64_mask() {
    let (temp, store, manager) = setup_model_env(ModelFeature::EraseObject, MIGAN_MODEL_ID, true);
    let factory = MockInpaintOrtFactory::new(Duration::ZERO);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory.clone(),
    );
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());

    let input_path = temp.path().join("scene_b64.png");
    let out_dir = temp.path().join("out");
    write_subject_png(&input_path, 32, 32);

    let mut options = Map::new();
    options.insert(
        "mask_png_base64".to_string(),
        Value::String(encode_alpha_mask_png_data_url(32, 32, true)),
    );

    let handle = enqueue_inpaint_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![input_path.to_string_lossy().into_owned()],
            output_dir: Some(out_dir.to_string_lossy().into_owned()),
            options,
        },
        emitter.clone(),
    )
    .expect("enqueue inpaint job via mask_png_base64");

    let status = wait_for_terminal_job(&queue, &handle.job_id, Duration::from_secs(5)).await;
    assert_eq!(status, JobStatus::Completed);

    let completed = emitter
        .snapshot()
        .into_iter()
        .find(|e| e.status == JobStatus::Completed)
        .expect("completed event");
    let item: EraseItemResult =
        serde_json::from_value(Value::Object(completed.result.expect("result")))
            .expect("deserialize EraseItemResult");
    assert_eq!(item.width, 32);
    assert_eq!(item.height, 32);
    assert!((item.mask_coverage - 0.25).abs() < 0.01);
    assert!(PathBuf::from(item.output_path.expect("output path")).is_file());
}

#[tokio::test]
async fn enqueue_inpaint_job_rejects_mismatched_empty_malformed_mask_and_missing_model() {
    let (temp, store, manager) = setup_model_env(ModelFeature::EraseObject, MIGAN_MODEL_ID, true);
    let factory = MockInpaintOrtFactory::new(Duration::ZERO);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory.clone(),
    );
    let queue = JobQueue::new(1);

    let input_path = temp.path().join("scene_err.png");
    write_subject_png(&input_path, 32, 32);

    // 1) Mismatched dimensions -> ErrValidation
    let wrong_mask = temp.path().join("wrong_dim.png");
    write_gray_mask_png(&wrong_mask, 16, 16, true);
    let emitter_dim = Arc::new(RecordingJobEmitter::default());
    let mut opts_dim = Map::new();
    opts_dim.insert(
        "mask_path".to_string(),
        Value::String(wrong_mask.to_string_lossy().into_owned()),
    );
    let h_dim = enqueue_inpaint_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![input_path.to_string_lossy().into_owned()],
            output_dir: None,
            options: opts_dim,
        },
        emitter_dim.clone(),
    )
    .expect("enqueue wrong dim");
    assert_eq!(
        wait_for_terminal_job(&queue, &h_dim.job_id, Duration::from_secs(5)).await,
        JobStatus::Failed
    );
    assert_eq!(
        emitter_dim
            .snapshot()
            .into_iter()
            .find(|e| e.status == JobStatus::Failed)
            .and_then(|e| e.error_code)
            .as_deref(),
        Some("ErrValidation")
    );

    // 2) Empty all-zero mask -> ErrValidation
    let emitter_empty = Arc::new(RecordingJobEmitter::default());
    let mut opts_empty = Map::new();
    opts_empty.insert(
        "mask_png_base64".to_string(),
        Value::String(encode_alpha_mask_png_data_url(32, 32, false)),
    );
    let h_empty = enqueue_inpaint_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![input_path.to_string_lossy().into_owned()],
            output_dir: None,
            options: opts_empty,
        },
        emitter_empty.clone(),
    )
    .expect("enqueue empty mask");
    assert_eq!(
        wait_for_terminal_job(&queue, &h_empty.job_id, Duration::from_secs(5)).await,
        JobStatus::Failed
    );
    assert_eq!(
        emitter_empty
            .snapshot()
            .into_iter()
            .find(|e| e.status == JobStatus::Failed)
            .and_then(|e| e.error_code)
            .as_deref(),
        Some("ErrValidation")
    );

    // 3) Malformed base64 -> ErrValidation
    let emitter_bad = Arc::new(RecordingJobEmitter::default());
    let mut opts_bad = Map::new();
    opts_bad.insert(
        "mask_png_base64".to_string(),
        Value::String("not-valid-base64!!!".to_string()),
    );
    let h_bad = enqueue_inpaint_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![input_path.to_string_lossy().into_owned()],
            output_dir: None,
            options: opts_bad,
        },
        emitter_bad.clone(),
    )
    .expect("enqueue bad base64");
    assert_eq!(
        wait_for_terminal_job(&queue, &h_bad.job_id, Duration::from_secs(5)).await,
        JobStatus::Failed
    );
    assert_eq!(
        emitter_bad
            .snapshot()
            .into_iter()
            .find(|e| e.status == JobStatus::Failed)
            .and_then(|e| e.error_code)
            .as_deref(),
        Some("ErrValidation")
    );
    assert_eq!(factory.calls.load(Ordering::SeqCst), 0);

    // 4) Missing model -> ErrModelMissing
    let (temp_missing, store_missing, manager_missing) =
        setup_model_env(ModelFeature::EraseObject, MIGAN_MODEL_ID, false);
    let runtime_missing = OrtRuntimeCore::with_factory(
        store_missing.clone(),
        manager_missing.clone(),
        OrtRuntimeConfig::default(),
        MockInpaintOrtFactory::new(Duration::ZERO),
    );
    let queue_missing = JobQueue::new(1);
    let emitter_missing = Arc::new(RecordingJobEmitter::default());
    let missing_input = temp_missing.path().join("missing.png");
    write_subject_png(&missing_input, 32, 32);
    let mut opts_missing = Map::new();
    opts_missing.insert(
        "mask_png_base64".to_string(),
        Value::String(encode_alpha_mask_png_data_url(32, 32, true)),
    );
    let h_missing = enqueue_inpaint_job_with_runtime(
        &queue_missing,
        &store_missing,
        &manager_missing,
        &runtime_missing,
        JobPayload {
            inputs: vec![missing_input.to_string_lossy().into_owned()],
            output_dir: None,
            options: opts_missing,
        },
        emitter_missing.clone(),
    )
    .expect("enqueue missing model inpaint");
    assert_eq!(
        wait_for_terminal_job(&queue_missing, &h_missing.job_id, Duration::from_secs(5)).await,
        JobStatus::Failed
    );
    assert_eq!(
        emitter_missing
            .snapshot()
            .into_iter()
            .find(|e| e.status == JobStatus::Failed)
            .and_then(|e| e.error_code)
            .as_deref(),
        Some("ErrModelMissing")
    );
}

#[tokio::test]
async fn enqueue_inpaint_job_cancels_without_writing_output() {
    let (temp, store, manager) = setup_model_env(ModelFeature::EraseObject, MIGAN_MODEL_ID, true);
    let factory = MockInpaintOrtFactory::new(Duration::from_millis(120));
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory,
    );
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());

    let input_path = temp.path().join("cancel_inpaint.png");
    let out_dir = temp.path().join("out");
    write_subject_png(&input_path, 32, 32);

    let mut options = Map::new();
    options.insert(
        "mask_png_base64".to_string(),
        Value::String(encode_alpha_mask_png_data_url(32, 32, true)),
    );

    let handle = enqueue_inpaint_job_with_runtime(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![input_path.to_string_lossy().into_owned()],
            output_dir: Some(out_dir.to_string_lossy().into_owned()),
            options,
        },
        emitter.clone(),
    )
    .expect("enqueue cancellable inpaint");

    tokio::time::sleep(Duration::from_millis(30)).await;
    let emitter_trait: Arc<dyn ProgressEmitter> = emitter.clone();
    assert!(queue.cancel_job(&handle.job_id, &emitter_trait));

    let status = wait_for_terminal_job(&queue, &handle.job_id, Duration::from_secs(5)).await;
    assert_eq!(status, JobStatus::Cancelled);
    let written_files = fs::read_dir(&out_dir)
        .map(|entries| entries.count())
        .unwrap_or(0);
    assert_eq!(written_files, 0);
}
