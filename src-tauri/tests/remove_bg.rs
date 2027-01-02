use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use museum_image_generator_lib::features::remove_bg::composite::{
    composite_custom_image, composite_solid_color, composite_transparent, scale_background_cover,
};
use museum_image_generator_lib::features::remove_bg::dto::{
    BIREFNET_LITE_MODEL_ID, ISNET_GENERAL_MODEL_ID, MAX_EDGE_FEATHER_PX, RemoveBgBackgroundMode,
    RemoveBgBatchResult, RemoveBgMask, RemoveBgModelProfile, RemoveBgOptions, RemoveBgOutputFormat,
    RemoveBgWarning, RgbColor,
};
use museum_image_generator_lib::features::remove_bg::pipeline::{
    IMAGENET_MEAN, IMAGENET_STD, ISNET_MEAN, ISNET_STD, MaskOutputActivation, RemoveBgModelSpec,
    postprocess_mask_tensor, preprocess_rgb_to_nchw_f32, resolve_input_dimensions,
};
use museum_image_generator_lib::features::remove_bg::refine::{
    decontaminate_foreground, feather_mask, refine_and_composite,
};
use museum_image_generator_lib::features::remove_bg::service::{
    SegmentationSession, remove_bg_image, remove_bg_to_memory, run_remove_bg_job,
};
use museum_image_generator_lib::model::catalog::{
    ModelDownloadProgressEvent, ModelFeature, ModelFormat, ModelManifest, ModelManifestEntry,
    ModelManifestUpdatedEvent,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::job::{JobKind, JobPayload, JobProgressEvent, JobStatus};
use museum_image_generator_lib::model::provider::ExecutionProvider;
use museum_image_generator_lib::model::settings::{OutputConfig, PartialAppSettings};
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::job_queue::{JobQueue, ProgressEmitter};
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    DiskSpaceChecker, ModelDownloadEmitter,
};
use museum_image_generator_lib::services::model_manager::manifest::load_embedded_manifest;
use museum_image_generator_lib::services::ort_runtime::{
    ActiveExecutionProvider, OrtInferenceError, OrtRuntime, OrtRuntimeConfig, OrtRuntimeCore,
    OrtSessionFactory,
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

fn push_varint(buf: &mut Vec<u8>, mut value: u64) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn push_len_delimited(buf: &mut Vec<u8>, field_number: u32, payload: &[u8]) {
    push_varint(buf, ((field_number as u64) << 3) | 2);
    push_varint(buf, payload.len() as u64);
    buf.extend_from_slice(payload);
}

fn push_varint_field(buf: &mut Vec<u8>, field_number: u32, value: u64) {
    push_varint(buf, (field_number as u64) << 3);
    push_varint(buf, value);
}

fn encode_value_info(name: &str, dims: &[u64]) -> Vec<u8> {
    let mut shape = Vec::new();
    for &dim in dims {
        let mut dim_proto = Vec::new();
        push_varint_field(&mut dim_proto, 1, dim);
        push_len_delimited(&mut shape, 1, &dim_proto);
    }

    let mut tensor_type = Vec::new();
    push_varint_field(&mut tensor_type, 1, 1); // FLOAT = 1
    push_len_delimited(&mut tensor_type, 2, &shape);

    let mut type_proto = Vec::new();
    push_len_delimited(&mut type_proto, 1, &tensor_type);

    let mut value_info = Vec::new();
    push_len_delimited(&mut value_info, 1, name.as_bytes());
    push_len_delimited(&mut value_info, 2, &type_proto);
    value_info
}

fn encode_int_attr(name: &str, value: u64) -> Vec<u8> {
    let mut attr = Vec::new();
    push_len_delimited(&mut attr, 1, name.as_bytes());
    push_varint_field(&mut attr, 3, value); // i
    push_varint_field(&mut attr, 20, 2); // AttributeType::INT = 2
    attr
}

fn encode_ints_attr(name: &str, values: &[u64]) -> Vec<u8> {
    let mut attr = Vec::new();
    push_len_delimited(&mut attr, 1, name.as_bytes());
    for &v in values {
        push_varint_field(&mut attr, 8, v); // ints = field 8 in ONNX AttributeProto
    }
    push_varint_field(&mut attr, 20, 7); // AttributeType::INTS = 7
    attr
}

/// Builds a real valid ONNX IR v7 / Opset 11 segmentation model taking `[1, 3, h, w]` float32
/// RGB input and producing `[1, 1, h, w]` float32 mask output via `ReduceMean(axes=[1], keepdims=1)`
/// plus optional baked `Sigmoid` (matching pre-activated `IS-Net` vs raw-logit `BiRefNet-lite`).
fn build_segmentation_onnx_bytes(
    input_name: &str,
    output_name: &str,
    height: u64,
    width: u64,
    apply_baked_sigmoid: bool,
) -> Vec<u8> {
    let reduce_output = if apply_baked_sigmoid {
        "logits"
    } else {
        output_name
    };

    let mut reduce_node = Vec::new();
    push_len_delimited(&mut reduce_node, 1, input_name.as_bytes());
    push_len_delimited(&mut reduce_node, 2, reduce_output.as_bytes());
    push_len_delimited(&mut reduce_node, 4, b"ReduceMean");
    push_len_delimited(&mut reduce_node, 5, &encode_ints_attr("axes", &[1]));
    push_len_delimited(&mut reduce_node, 5, &encode_int_attr("keepdims", 1));

    let mut graph = Vec::new();
    push_len_delimited(&mut graph, 1, &reduce_node);

    if apply_baked_sigmoid {
        let mut sigmoid_node = Vec::new();
        push_len_delimited(&mut sigmoid_node, 1, b"logits");
        push_len_delimited(&mut sigmoid_node, 2, output_name.as_bytes());
        push_len_delimited(&mut sigmoid_node, 4, b"Sigmoid");
        push_len_delimited(&mut graph, 1, &sigmoid_node);
    }

    let input = encode_value_info(input_name, &[1, 3, height, width]);
    let output = encode_value_info(output_name, &[1, 1, height, width]);

    push_len_delimited(&mut graph, 2, b"remove_bg_test_graph");
    push_len_delimited(&mut graph, 11, &input);
    push_len_delimited(&mut graph, 12, &output);

    let mut opset = Vec::new();
    push_varint_field(&mut opset, 2, 11);

    let mut model = Vec::new();
    push_varint_field(&mut model, 1, 7); // ir_version = 7
    push_len_delimited(&mut model, 7, &graph);
    push_len_delimited(&mut model, 8, &opset);
    model
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn remove_bg_manifest_entry(
    id: &str,
    name: &str,
    license: &str,
    bytes: &[u8],
    default: bool,
) -> ModelManifestEntry {
    ModelManifestEntry {
        id: id.to_string(),
        name: name.to_string(),
        feature: ModelFeature::RemoveBg,
        version: "1.0.0".to_string(),
        format: ModelFormat::Onnx,
        url: format!("https://example.invalid/{id}.onnx"),
        sha256: sha256_hex(bytes),
        size_bytes: bytes.len() as u64,
        license: license.to_string(),
        default,
        min_ram_mb: 1024,
        companions: Vec::new(),
    }
}

fn setup_env(
    entries: Vec<(ModelManifestEntry, Option<Vec<u8>>)>,
) -> (TempTestDir, ConfigStore, ModelManager) {
    let temp = TempTestDir::new("remove-bg");
    let settings_path = temp.path().join("settings.json");
    let models_dir = temp.path().join("models");
    fs::create_dir_all(&models_dir).expect("create models dir");

    let mut models = Vec::new();
    for (entry, payload) in entries {
        if let Some(bytes) = payload {
            fs::write(models_dir.join(entry.filename()), &bytes).expect("write test model");
        }
        models.push(entry);
    }

    let manifest = ModelManifest {
        manifest_version: 1,
        updated_at: "2026-12-26T00:00:00Z".to_string(),
        models,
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

/// Builds a high-contrast synthetic subject image: bright white rectangle in the center
/// surrounded by a black background border.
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
                Rgb([255, 255, 255])
            } else {
                Rgb([0, 0, 0])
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

struct MockFallbackSession {
    provider: ActiveExecutionProvider,
    fail_dml_runtime: Arc<AtomicBool>,
    delay: Duration,
    calls: Arc<AtomicUsize>,
}

impl SegmentationSession for MockFallbackSession {
    fn run_segmentation(
        &mut self,
        image: &DynamicImage,
        _spec: &RemoveBgModelSpec,
    ) -> Result<RemoveBgMask, OrtInferenceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        if self.provider == ActiveExecutionProvider::DirectMl
            && self.fail_dml_runtime.load(Ordering::SeqCst)
        {
            return Err(OrtInferenceError::Execution(
                "DirectML device lost during Remove BG inference".to_string(),
            ));
        }

        let w = image.width();
        let h = image.height();
        let mut alpha = vec![0u8; (w as usize) * (h as usize)];
        for y in (h / 4)..((h * 3) / 4) {
            for x in (w / 4)..((w * 3) / 4) {
                alpha[(y as usize) * (w as usize) + (x as usize)] = 255;
            }
        }
        Ok(RemoveBgMask::from_alpha(w, h, alpha)?)
    }
}

#[derive(Clone)]
struct MockFallbackFactory {
    fail_dml_init: Arc<AtomicBool>,
    fail_dml_runtime: Arc<AtomicBool>,
    delay: Duration,
    calls: Arc<AtomicUsize>,
}

impl MockFallbackFactory {
    fn new(fail_dml_init: bool, fail_dml_runtime: bool, delay: Duration) -> Self {
        Self {
            fail_dml_init: Arc::new(AtomicBool::new(fail_dml_init)),
            fail_dml_runtime: Arc::new(AtomicBool::new(fail_dml_runtime)),
            delay,
            calls: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl OrtSessionFactory for MockFallbackFactory {
    type Session = MockFallbackSession;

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
            return Err("DirectML OOM during session init".to_string());
        }
        Ok(MockFallbackSession {
            provider,
            fail_dml_runtime: Arc::clone(&self.fail_dml_runtime),
            delay: self.delay,
            calls: Arc::clone(&self.calls),
        })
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
fn dto_validation_rejects_invalid_options_and_transparent_jpeg() {
    assert_eq!(
        RemoveBgModelProfile::from_model_id("birefnet-lite"),
        RemoveBgModelProfile::BiRefNetLite
    );
    assert_eq!(
        RemoveBgModelProfile::from_model_id("isnet-general-use"),
        RemoveBgModelProfile::IsNet
    );
    assert_eq!(
        RemoveBgModelProfile::from_model_id("custom-IS-Net-fp16"),
        RemoveBgModelProfile::IsNet
    );

    assert!(RemoveBgOptions::default().validate().is_ok());

    let transparent_jpeg = RemoveBgOptions {
        background: RemoveBgBackgroundMode::Transparent,
        output_format: RemoveBgOutputFormat::Jpeg,
        ..Default::default()
    };
    assert!(matches!(
        transparent_jpeg.validate(),
        Err(AppError::ErrValidation(_))
    ));

    let solid_jpeg = RemoveBgOptions {
        background: RemoveBgBackgroundMode::SolidColor {
            color: RgbColor::default(),
        },
        output_format: RemoveBgOutputFormat::Jpeg,
        ..Default::default()
    };
    assert!(solid_jpeg.validate().is_ok());

    let bad_quality = RemoveBgOptions {
        quality: 0,
        ..Default::default()
    };
    assert!(matches!(
        bad_quality.validate(),
        Err(AppError::ErrValidation(_))
    ));

    let bad_png_level = RemoveBgOptions {
        png_optimization_level: Some(7),
        ..Default::default()
    };
    assert!(matches!(
        bad_png_level.validate(),
        Err(AppError::ErrValidation(_))
    ));

    let empty_custom_bg = RemoveBgOptions {
        background: RemoveBgBackgroundMode::CustomImage {
            path: "   ".to_string(),
        },
        ..Default::default()
    };
    assert!(matches!(
        empty_custom_bg.validate(),
        Err(AppError::ErrValidation(_))
    ));

    let blank_model_id = RemoveBgOptions {
        model_id: Some("  ".to_string()),
        ..Default::default()
    };
    assert!(matches!(
        blank_model_id.validate(),
        Err(AppError::ErrValidation(_))
    ));
}

#[test]
fn preprocess_normalizes_birefnet_and_isnet_nchw_layouts() {
    let mut rgb = RgbImage::new(2, 1);
    rgb.put_pixel(0, 0, Rgb([255, 128, 0]));
    rgb.put_pixel(1, 0, Rgb([0, 255, 128]));
    let image = DynamicImage::ImageRgb8(rgb);

    let birefnet_spec = RemoveBgModelSpec::for_profile(RemoveBgModelProfile::BiRefNetLite);
    assert_eq!(
        resolve_input_dimensions(&birefnet_spec, Some(&[1, 3, -1, -1])).expect("dynamic dims"),
        (1024, 1024)
    );
    assert_eq!(
        resolve_input_dimensions(&birefnet_spec, Some(&[1, 3, 512, 512])).expect("static dims"),
        (512, 512)
    );

    let birefnet_tensor =
        preprocess_rgb_to_nchw_f32(&image, 2, 1, &birefnet_spec).expect("birefnet preprocess");
    assert_eq!(birefnet_tensor.len(), 6);
    assert!((birefnet_tensor[0] - (1.0 - IMAGENET_MEAN[0]) / IMAGENET_STD[0]).abs() < 1e-5);
    assert!((birefnet_tensor[1] - (0.0 - IMAGENET_MEAN[0]) / IMAGENET_STD[0]).abs() < 1e-5);
    assert!(
        (birefnet_tensor[2] - (128.0 / 255.0 - IMAGENET_MEAN[1]) / IMAGENET_STD[1]).abs() < 1e-5
    );
    assert!((birefnet_tensor[4] - (0.0 - IMAGENET_MEAN[2]) / IMAGENET_STD[2]).abs() < 1e-5);

    let isnet_spec = RemoveBgModelSpec::for_profile(RemoveBgModelProfile::IsNet);
    let isnet_tensor =
        preprocess_rgb_to_nchw_f32(&image, 2, 1, &isnet_spec).expect("isnet preprocess");
    assert_eq!(isnet_tensor.len(), 6);
    assert!((isnet_tensor[0] - (1.0 - ISNET_MEAN[0]) / ISNET_STD[0]).abs() < 1e-5);
    assert!((isnet_tensor[1] - (0.0 - ISNET_MEAN[0]) / ISNET_STD[0]).abs() < 1e-5);
    assert!((isnet_tensor[3] - (1.0 - ISNET_MEAN[1]) / ISNET_STD[1]).abs() < 1e-5);
}

#[test]
fn postprocess_handles_logits_probabilities_blank_masks_and_resizing() {
    // BiRefNet logits: strong negative -> 0, zero -> 128, strong positive -> 255
    let logits = vec![-12.0_f32, 0.0, 12.0, f32::NAN];
    let mask = postprocess_mask_tensor(&[1, 1, 2, 2], &logits, 2, 2, MaskOutputActivation::Sigmoid)
        .expect("birefnet postprocess");
    assert_eq!(mask.alpha_at(0, 0), Some(0));
    assert_eq!(mask.alpha_at(1, 0), Some(128));
    assert_eq!(mask.alpha_at(0, 1), Some(255));
    assert_eq!(mask.alpha_at(1, 1), Some(0));

    // IS-Net pre-activated [0, 1] probabilities must NOT be double-sigmoided
    let probs = vec![0.0_f32, 0.5, 1.0, 0.25];
    let isnet_mask = postprocess_mask_tensor(
        &[1, 1, 2, 2],
        &probs,
        2,
        2,
        MaskOutputActivation::AutoSigmoidOrClamp,
    )
    .expect("isnet prob postprocess");
    assert_eq!(isnet_mask.alpha_at(0, 0), Some(0));
    assert_eq!(isnet_mask.alpha_at(1, 0), Some(128));
    assert_eq!(isnet_mask.alpha_at(0, 1), Some(255));
    assert_eq!(isnet_mask.alpha_at(1, 1), Some(64));

    // Blank / all-background and all-foreground constant masks must not divide by zero
    let blank = vec![0.0_f32; 16];
    let blank_mask = postprocess_mask_tensor(
        &[1, 1, 4, 4],
        &blank,
        20,
        12,
        MaskOutputActivation::AutoSigmoidOrClamp,
    )
    .expect("blank mask");
    assert_eq!((blank_mask.width(), blank_mask.height()), (20, 12));
    assert!(blank_mask.is_all_background());

    let full = vec![1.0_f32; 16];
    let full_mask = postprocess_mask_tensor(
        &[1, 1, 4, 4],
        &full,
        20,
        12,
        MaskOutputActivation::AutoSigmoidOrClamp,
    )
    .expect("full mask");
    assert!(full_mask.is_all_foreground());
}

#[test]
fn compositing_custom_background_uses_centered_cover_fit_without_distortion() {
    // Wide 30x10 background: left third red, center third green, right third blue.
    // Cover-fitting to 20x20 scales 30x10 -> 60x20 and center-crops x=[20..40], leaving ONLY green!
    let mut wide_bg = RgbImage::new(30, 10);
    for y in 0..10 {
        for x in 0..30 {
            let color = if x < 10 {
                Rgb([240, 10, 10])
            } else if x < 20 {
                Rgb([10, 220, 20])
            } else {
                Rgb([10, 20, 240])
            };
            wide_bg.put_pixel(x, y, color);
        }
    }
    let fitted = scale_background_cover(&DynamicImage::ImageRgb8(wide_bg.clone()), 20, 20)
        .expect("cover-fit wide bg");
    assert_eq!(fitted.dimensions(), (20, 20));
    let center_bg = fitted.get_pixel(10, 10).0;
    assert!(center_bg[1] > 200 && center_bg[0] < 40 && center_bg[2] < 40);
    let corner_bg = fitted.get_pixel(1, 1).0;
    assert!(corner_bg[1] > 200 && corner_bg[0] < 40 && corner_bg[2] < 40);

    // Foreground: solid magenta 20x20 with mask opaque in center 10x10, transparent outside.
    let fg = DynamicImage::ImageRgb8(RgbImage::from_pixel(20, 20, Rgb([200, 40, 180])));
    let mut alpha = vec![0u8; 400];
    for y in 5..15 {
        for x in 5..15 {
            alpha[y * 20 + x] = 255;
        }
    }
    let mask = RemoveBgMask::from_alpha(20, 20, alpha).expect("valid mask");

    let composited =
        composite_custom_image(&fg, &mask, &DynamicImage::ImageRgb8(wide_bg)).expect("composite");
    assert_eq!(composited.get_pixel(10, 10).0, [200, 40, 180]);
    let bg_px = composited.get_pixel(1, 1).0;
    assert!(bg_px[1] > 200 && bg_px[0] < 40);

    // Solid color & transparent blending check at 50% semi-transparent edge
    let fg_edge = DynamicImage::ImageRgba8(RgbaImage::from_pixel(2, 1, Rgba([200, 100, 50, 255])));
    let half_mask = RemoveBgMask::from_alpha(2, 1, vec![128, 0]).expect("half mask");
    let solid = composite_solid_color(
        &fg_edge,
        &half_mask,
        RgbColor {
            r: 255,
            g: 255,
            b: 255,
        },
    )
    .expect("solid composite");
    assert_eq!(solid.get_pixel(1, 0).0, [255, 255, 255]);
    let blended = solid.get_pixel(0, 0).0;
    assert!((225..=230).contains(&blended[0]));
    assert!((175..=180).contains(&blended[1]));
    assert!((150..=155).contains(&blended[2]));

    let transparent = composite_transparent(&fg_edge, &half_mask).expect("transparent composite");
    assert_eq!(transparent.get_pixel(0, 0).0, [200, 100, 50, 128]);
    assert_eq!(transparent.get_pixel(1, 0).0, [200, 100, 50, 0]);
}

#[test]
fn real_ort_birefnet_transparent_png_and_webp_outputs() {
    let birefnet_onnx = build_segmentation_onnx_bytes("input_image", "output_image", 16, 16, false);
    let entry = remove_bg_manifest_entry(
        BIREFNET_LITE_MODEL_ID,
        "BiRefNet-lite",
        "MIT",
        &birefnet_onnx,
        true,
    );
    let (temp, store, manager) = setup_env(vec![(entry, Some(birefnet_onnx))]);

    store
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Cpu),
            ..Default::default()
        })
        .expect("set CPU EP");

    let input_path = temp.path().join("subject.png");
    write_subject_png(&input_path, 64, 48);

    let runtime = OrtRuntime::new(store.clone(), manager.clone());

    let png_opts = RemoveBgOptions {
        background: RemoveBgBackgroundMode::Transparent,
        output_format: RemoveBgOutputFormat::Png,
        ..Default::default()
    };
    let png_result = remove_bg_to_memory(&input_path, &png_opts, &store, &manager, &runtime)
        .expect("BiRefNet transparent PNG should succeed");

    assert_eq!(png_result.model_id, BIREFNET_LITE_MODEL_ID);
    assert_eq!(png_result.model_profile, RemoveBgModelProfile::BiRefNetLite);
    assert_eq!(png_result.active_provider, ExecutionProvider::Cpu);
    assert!(!png_result.fallback_to_cpu);
    assert_eq!((png_result.width, png_result.height), (64, 48));
    assert_eq!(runtime.cached_session_count(), 1);

    let decoded_png = image::load_from_memory_with_format(&png_result.bytes, ImageFormat::Png)
        .expect("decode output PNG")
        .to_rgba8();
    assert_eq!(decoded_png.dimensions(), (64, 48));
    assert!(
        decoded_png.get_pixel(32, 24).0[3] > 210,
        "center foreground should have high alpha, got {}",
        decoded_png.get_pixel(32, 24).0[3]
    );
    assert!(
        decoded_png.get_pixel(2, 2).0[3] < 45,
        "corner background should have low alpha, got {}",
        decoded_png.get_pixel(2, 2).0[3]
    );

    let webp_opts = RemoveBgOptions {
        background: RemoveBgBackgroundMode::Transparent,
        output_format: RemoveBgOutputFormat::Webp,
        lossless: true,
        ..Default::default()
    };
    let webp_result = remove_bg_to_memory(&input_path, &webp_opts, &store, &manager, &runtime)
        .expect("BiRefNet transparent WebP should succeed");
    let decoded_webp = image::load_from_memory_with_format(&webp_result.bytes, ImageFormat::WebP)
        .expect("decode output WebP")
        .to_rgba8();
    assert_eq!(decoded_webp.dimensions(), (64, 48));
    assert!(decoded_webp.get_pixel(32, 24).0[3] > 210);
    assert!(decoded_webp.get_pixel(2, 2).0[3] < 45);
}

#[test]
fn real_ort_isnet_solid_color_and_custom_image_compositing() {
    let isnet_onnx = build_segmentation_onnx_bytes("input", "output", 16, 16, true);
    let entry = remove_bg_manifest_entry(
        ISNET_GENERAL_MODEL_ID,
        "IS-Net General Use",
        "Apache-2.0",
        &isnet_onnx,
        false,
    );
    let (temp, store, manager) = setup_env(vec![(entry, Some(isnet_onnx))]);

    store
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Cpu),
            ..Default::default()
        })
        .expect("set CPU EP");

    let input_path = temp.path().join("subject.png");
    write_subject_png(&input_path, 40, 40);

    let runtime = OrtRuntime::new(store.clone(), manager.clone());

    // Solid color compositing exported to JPEG
    let solid_opts = RemoveBgOptions {
        model_profile: Some(RemoveBgModelProfile::IsNet),
        background: RemoveBgBackgroundMode::SolidColor {
            color: RgbColor {
                r: 20,
                g: 120,
                b: 240,
            },
        },
        output_format: RemoveBgOutputFormat::Jpeg,
        quality: 95,
        ..Default::default()
    };
    let solid_res = remove_bg_to_memory(&input_path, &solid_opts, &store, &manager, &runtime)
        .expect("IS-Net solid JPEG should succeed");
    assert_eq!(solid_res.model_id, ISNET_GENERAL_MODEL_ID);
    assert_eq!(solid_res.model_profile, RemoveBgModelProfile::IsNet);

    let decoded_jpg = image::load_from_memory_with_format(&solid_res.bytes, ImageFormat::Jpeg)
        .expect("decode JPEG")
        .to_rgb8();
    assert_eq!(decoded_jpg.dimensions(), (40, 40));
    let corner = decoded_jpg.get_pixel(2, 2).0;
    let center = decoded_jpg.get_pixel(20, 20).0;
    // Center white foreground should remain significantly brighter than corner blue background
    assert!(center[0] > 140 && center[1] > 180 && center[2] > 220);
    assert!(corner[2] > corner[0] + 80);

    // Custom background image compositing via disk file
    let custom_bg_path = temp.path().join("custom_bg.png");
    let bg_img = RgbImage::from_pixel(16, 8, Rgb([30, 210, 60]));
    DynamicImage::ImageRgb8(bg_img)
        .save_with_format(&custom_bg_path, ImageFormat::Png)
        .expect("save custom bg");

    let custom_opts = RemoveBgOptions {
        model_id: Some(ISNET_GENERAL_MODEL_ID.to_string()),
        background: RemoveBgBackgroundMode::CustomImage {
            path: custom_bg_path.to_string_lossy().into_owned(),
        },
        output_format: RemoveBgOutputFormat::Png,
        ..Default::default()
    };
    let out_dir = temp.path().join("out");
    let item = remove_bg_image(
        &input_path,
        Some(&out_dir),
        &custom_opts,
        &OutputConfig::default(),
        &store,
        &manager,
        &runtime,
    )
    .expect("IS-Net custom image export should succeed");

    let saved_path = PathBuf::from(item.output_path.expect("output path"));
    assert!(saved_path.is_file());
    let decoded_custom = image::open(&saved_path)
        .expect("open composited png")
        .to_rgb8();
    assert_eq!(decoded_custom.dimensions(), (40, 40));
    let bg_corner = decoded_custom.get_pixel(2, 2).0;
    assert!(bg_corner[1] > bg_corner[0] + 60);
}

#[test]
fn directml_fallback_surfaces_non_fatal_warning_and_completes_on_cpu() {
    let dummy_onnx = b"dummy-onnx-weights".to_vec();
    let entry = remove_bg_manifest_entry(
        BIREFNET_LITE_MODEL_ID,
        "BiRefNet-lite",
        "MIT",
        &dummy_onnx,
        true,
    );
    let (temp, store, manager) = setup_env(vec![(entry, Some(dummy_onnx))]);

    let input_path = temp.path().join("subject.png");
    write_subject_png(&input_path, 32, 32);

    // Case 1: DirectML init error falls back to CPU with non-fatal warning
    let init_factory = MockFallbackFactory::new(true, false, Duration::ZERO);
    let init_runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        init_factory,
    );
    let init_res = remove_bg_to_memory(
        &input_path,
        &RemoveBgOptions::default(),
        &store,
        &manager,
        &init_runtime,
    )
    .expect("DirectML init failure must fall back to CPU");
    assert_eq!(init_res.active_provider, ExecutionProvider::Cpu);
    assert!(init_res.fallback_to_cpu);
    assert!(
        init_res
            .warnings
            .contains(&RemoveBgWarning::DirectMlFallbackToCpu)
    );

    // Case 2: DirectML runtime GPU error falls back to CPU with non-fatal warning
    let run_factory = MockFallbackFactory::new(false, true, Duration::ZERO);
    let run_runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        run_factory,
    );
    let run_res = remove_bg_to_memory(
        &input_path,
        &RemoveBgOptions::default(),
        &store,
        &manager,
        &run_runtime,
    )
    .expect("DirectML runtime failure must fall back to CPU");
    assert_eq!(run_res.active_provider, ExecutionProvider::Cpu);
    assert!(run_res.fallback_to_cpu);
    assert!(
        run_res
            .warnings
            .contains(&RemoveBgWarning::DirectMlFallbackToCpu)
    );
}

#[test]
fn missing_model_returns_err_model_missing() {
    let birefnet_onnx = build_segmentation_onnx_bytes("input", "output", 8, 8, false);
    let entry = remove_bg_manifest_entry(
        BIREFNET_LITE_MODEL_ID,
        "BiRefNet-lite",
        "MIT",
        &birefnet_onnx,
        true,
    );
    // Registered in manifest, NOT written to disk
    let (temp, store, manager) = setup_env(vec![(entry, None)]);
    let input_path = temp.path().join("subject.png");
    write_subject_png(&input_path, 16, 16);

    let runtime = OrtRuntime::new(store.clone(), manager.clone());
    let err = remove_bg_to_memory(
        &input_path,
        &RemoveBgOptions::default(),
        &store,
        &manager,
        &runtime,
    )
    .expect_err("uninstalled model must return ErrModelMissing");
    assert!(matches!(err, AppError::ErrModelMissing(_)));
}

#[tokio::test]
async fn batch_job_mirrors_folders_isolates_item_errors_and_cancels_cleanly() {
    let dummy_onnx = b"dummy-onnx-weights".to_vec();
    let entry = remove_bg_manifest_entry(
        BIREFNET_LITE_MODEL_ID,
        "BiRefNet-lite",
        "MIT",
        &dummy_onnx,
        true,
    );
    let (temp, store, manager) = setup_env(vec![(entry, Some(dummy_onnx))]);

    let input_root = temp.path().join("batch_in");
    let sub_a = input_root.join("gallery").join("room_a");
    let sub_b = input_root.join("gallery").join("room_b");
    write_subject_png(&sub_a.join("good_1.png"), 24, 24);
    write_subject_png(&sub_b.join("good_2.png"), 24, 24);
    fs::write(sub_b.join("corrupt.png"), b"not-a-valid-png").expect("write corrupt file");

    let output_root = temp.path().join("batch_out");
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());
    let factory = MockFallbackFactory::new(true, false, Duration::ZERO);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory,
    );

    let mut options = Map::new();
    options.insert("preserve_folder_structure".to_string(), Value::Bool(true));
    options.insert(
        "suffix_pattern".to_string(),
        Value::String("_nobg".to_string()),
    );

    let payload = JobPayload {
        inputs: vec![input_root.to_string_lossy().into_owned()],
        output_dir: Some(output_root.to_string_lossy().into_owned()),
        options,
    };

    let store_clone = store.clone();
    let manager_clone = manager.clone();
    let runtime_clone = runtime.clone();
    let handle = queue
        .enqueue_with_runner(
            JobKind::RemoveBg,
            payload,
            emitter.clone(),
            move |ctx, job_payload| {
                run_remove_bg_job(
                    ctx,
                    job_payload,
                    OutputConfig::default(),
                    store_clone,
                    manager_clone,
                    runtime_clone,
                )
            },
        )
        .expect("enqueue remove_bg batch job");

    let status = wait_for_terminal_job(&queue, &handle.job_id, Duration::from_secs(10)).await;
    assert_eq!(status, JobStatus::Completed);

    let events = emitter.snapshot();
    let completed = events
        .iter()
        .find(|e| e.status == JobStatus::Completed)
        .expect("completed event");
    let result_map = completed.result.clone().expect("batch result map");
    let batch: RemoveBgBatchResult =
        serde_json::from_value(Value::Object(result_map)).expect("deserialize batch result");

    assert_eq!(batch.processed_count, 2);
    assert_eq!(batch.failed_count, 1);
    assert_eq!(batch.skipped_count, 0);
    assert!(batch.fallback_to_cpu);
    assert!(
        output_root
            .join("gallery")
            .join("room_a")
            .join("good_1_nobg.png")
            .is_file()
    );
    assert!(
        output_root
            .join("gallery")
            .join("room_b")
            .join("good_2_nobg.png")
            .is_file()
    );
    assert!(
        batch
            .items
            .iter()
            .any(|item| item.error_code.as_deref() == Some("ErrImageDecode"))
    );

    // Mid-batch cancellation check: slow mock session + 6 images, cancel after first item starts
    let cancel_in = temp.path().join("cancel_in");
    for i in 0..6 {
        write_subject_png(&cancel_in.join(format!("img_{i}.png")), 16, 16);
    }
    let cancel_out = temp.path().join("cancel_out");
    let slow_factory = MockFallbackFactory::new(true, false, Duration::from_millis(80));
    let slow_runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        slow_factory,
    );
    let cancel_emitter = Arc::new(RecordingJobEmitter::default());
    let cancel_payload = JobPayload {
        inputs: vec![cancel_in.to_string_lossy().into_owned()],
        output_dir: Some(cancel_out.to_string_lossy().into_owned()),
        options: Map::new(),
    };

    let cancel_handle = queue
        .enqueue_with_runner(
            JobKind::RemoveBg,
            cancel_payload,
            cancel_emitter.clone(),
            move |ctx, job_payload| {
                run_remove_bg_job(
                    ctx,
                    job_payload,
                    OutputConfig::default(),
                    store,
                    manager,
                    slow_runtime,
                )
            },
        )
        .expect("enqueue cancellable batch");

    tokio::time::sleep(Duration::from_millis(50)).await;
    let emitter_dyn: Arc<dyn ProgressEmitter> = cancel_emitter.clone();
    assert!(queue.cancel_job(&cancel_handle.job_id, &emitter_dyn));

    let cancel_status =
        wait_for_terminal_job(&queue, &cancel_handle.job_id, Duration::from_secs(5)).await;
    assert_eq!(cancel_status, JobStatus::Cancelled);

    // Ensure zero leftover .tmp files exist in cancel_out
    if cancel_out.exists() {
        for entry in fs::read_dir(&cancel_out).expect("read cancel_out") {
            let path = entry.expect("dir entry").path();
            assert!(
                path.extension().and_then(|e| e.to_str()) != Some("tmp"),
                "Found leftover .tmp file after cancellation: {}",
                path.display()
            );
        }
    }
}

#[test]
fn edge_refine_options_validate_bounds_and_serde_defaults() {
    let from_empty: RemoveBgOptions =
        serde_json::from_str("{}").expect("empty options JSON should deserialize with defaults");
    assert_eq!(from_empty.edge_feather_px, 0);
    assert!(from_empty.edge_decontaminate);
    assert!(from_empty.validate().is_ok());

    let max_valid = RemoveBgOptions {
        edge_feather_px: MAX_EDGE_FEATHER_PX,
        edge_decontaminate: true,
        ..Default::default()
    };
    assert!(max_valid.validate().is_ok());

    let too_high = RemoveBgOptions {
        edge_feather_px: MAX_EDGE_FEATHER_PX + 1,
        ..Default::default()
    };
    assert!(matches!(
        too_high.validate(),
        Err(AppError::ErrValidation(_))
    ));
}

#[test]
fn feather_mask_softens_hard_edges_and_preserves_uniform_masks() {
    let width = 16u32;
    let height = 16u32;
    let mut step = vec![0u8; (width * height) as usize];
    for y in 0..height {
        for x in 8..width {
            step[(y * width + x) as usize] = 255;
        }
    }
    let mask = RemoveBgMask::from_alpha(width, height, step).expect("step mask");

    // Radius 0 is an exact no-op
    let identity = feather_mask(&mask, 0).expect("radius 0 feather");
    assert_eq!(identity, mask);

    // Radius 2 softens the step boundary while preserving far exterior/interior
    let feathered = feather_mask(&mask, 2).expect("radius 2 feather");
    assert_eq!(feathered.alpha_at(0, 8), Some(0));
    assert_eq!(feathered.alpha_at(15, 8), Some(255));
    let left_edge = feathered.alpha_at(7, 8).expect("left edge");
    let right_edge = feathered.alpha_at(8, 8).expect("right edge");
    assert!(
        left_edge > 0 && left_edge < 255,
        "expected softened left boundary, got {left_edge}"
    );
    assert!(
        right_edge > 0 && right_edge < 255,
        "expected softened right boundary, got {right_edge}"
    );
    assert!(right_edge > left_edge);

    // Uniform masks remain exact
    let all_zero = RemoveBgMask::from_alpha(4, 4, vec![0; 16]).expect("all zero");
    assert_eq!(
        feather_mask(&all_zero, 4).expect("feather all zero"),
        all_zero
    );
    let all_full = RemoveBgMask::from_alpha(4, 4, vec![255; 16]).expect("all full");
    assert_eq!(
        feather_mask(&all_full, 4).expect("feather all full"),
        all_full
    );

    // Out-of-bounds radius rejected
    assert!(matches!(
        feather_mask(&mask, MAX_EDGE_FEATHER_PX + 1),
        Err(AppError::ErrValidation(_))
    ));
}

#[test]
fn decontaminate_foreground_suppresses_green_fringe_and_preserves_interior() {
    let width = 12u32;
    let height = 12u32;
    let mut rgb = RgbImage::new(width, height);
    let mut alpha = vec![0u8; (width * height) as usize];

    for y in 0..height {
        for x in 0..width {
            let idx = (y * width + x) as usize;
            if (4..8).contains(&x) && (4..8).contains(&y) {
                // Confident red foreground interior
                rgb.put_pixel(x, y, Rgb([220, 30, 30]));
                alpha[idx] = 255;
            } else if (3..9).contains(&x) && (3..9).contains(&y) {
                // Semi-transparent edge heavily contaminated by green-screen background
                rgb.put_pixel(x, y, Rgb([80, 200, 40]));
                alpha[idx] = 100;
            } else {
                // Pure green background
                rgb.put_pixel(x, y, Rgb([0, 255, 0]));
                alpha[idx] = 0;
            }
        }
    }

    let fg = DynamicImage::ImageRgb8(rgb);
    let mask = RemoveBgMask::from_alpha(width, height, alpha).expect("fringe mask");

    let cleaned = decontaminate_foreground(&fg, &mask)
        .expect("decontamination should succeed")
        .to_rgb8();

    // Confident interior pixels remain untouched at 100% fidelity
    assert_eq!(cleaned.get_pixel(5, 5).0, [220, 30, 30]);

    // Contaminated semi-transparent edge shifts strongly toward red foreground and away from green
    let edge_px = cleaned.get_pixel(3, 5).0;
    assert!(
        edge_px[0] > 170,
        "expected red foreground recovery on edge, got {edge_px:?}"
    );
    assert!(
        edge_px[1] < 90,
        "expected green fringe suppression on edge, got {edge_px:?}"
    );

    // Mask with zero confident foreground pixels returns cleanly without division-by-zero
    let faint_mask = RemoveBgMask::from_alpha(width, height, vec![64; (width * height) as usize])
        .expect("faint mask");
    let unchanged = decontaminate_foreground(&fg, &faint_mask)
        .expect("faint mask should not fail")
        .to_rgb8();
    assert_eq!(unchanged.get_pixel(3, 5).0, [80, 200, 40]);

    // RGBA source preserves its alpha channel untouched while cleaning RGB
    let mut rgba = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let p = fg.to_rgb8().get_pixel(x, y).0;
            rgba.put_pixel(x, y, Rgba([p[0], p[1], p[2], 200]));
        }
    }
    let cleaned_rgba = decontaminate_foreground(&DynamicImage::ImageRgba8(rgba), &mask)
        .expect("rgba decontamination")
        .to_rgba8();
    assert_eq!(cleaned_rgba.get_pixel(3, 5).0[3], 200);
    assert!(cleaned_rgba.get_pixel(3, 5).0[0] > 170);
}

#[test]
fn refine_and_composite_updates_without_rerunning_inference_and_wires_into_service() {
    let dummy_onnx = b"dummy-onnx-weights".to_vec();
    let entry = remove_bg_manifest_entry(
        BIREFNET_LITE_MODEL_ID,
        "BiRefNet-lite",
        "MIT",
        &dummy_onnx,
        true,
    );
    let (temp, store, manager) = setup_env(vec![(entry, Some(dummy_onnx))]);

    let input_path = temp.path().join("subject.png");
    write_subject_png(&input_path, 32, 32);

    let factory = MockFallbackFactory::new(false, false, Duration::ZERO);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        factory,
    );

    // 1. Run inference once with default unfeathered options
    let base = remove_bg_to_memory(
        &input_path,
        &RemoveBgOptions::default(),
        &store,
        &manager,
        &runtime,
    )
    .expect("base remove_bg_to_memory");

    // 2. Post-process cached mask directly without re-running ONNX inference (FR-RB-04)
    let source_img = image::open(&input_path).expect("open source");
    let refine_opts = RemoveBgOptions {
        edge_feather_px: 2,
        edge_decontaminate: true,
        background: RemoveBgBackgroundMode::Transparent,
        ..Default::default()
    };
    let (re_refined_mask, re_composited) =
        refine_and_composite(&source_img, &base.mask, &refine_opts, None)
            .expect("mask-only refine_and_composite");
    assert_ne!(re_refined_mask, base.mask);
    assert_eq!(re_composited.width(), 32);
    assert_eq!(re_composited.height(), 32);

    // 3. End-to-end service path produces the exact same refined mask
    let refined_end_to_end =
        remove_bg_to_memory(&input_path, &refine_opts, &store, &manager, &runtime)
            .expect("refined remove_bg_to_memory");
    assert_eq!(refined_end_to_end.mask, re_refined_mask);
}

#[test]
fn red_background_halo_regression_cleans_wide_fringe_and_faint_alpha_tail() {
    // Horizontal slice: confident dark jacket interior on x=0..16, wide 10 px red-contaminated
    // halo on x=16..26 (including high-alpha rim and far outer halo), faint haze on x=26..30,
    // and pure red background on x=30..40.
    let width = 40u32;
    let height = 16u32;
    let mut rgb = RgbImage::new(width, height);
    let mut alpha = vec![0u8; (width * height) as usize];

    for y in 0..height {
        for x in 0..width {
            let idx = (y * width + x) as usize;
            if x < 16 {
                rgb.put_pixel(x, y, Rgb([20, 22, 26]));
                alpha[idx] = 255;
            } else if x < 26 {
                let dist = (x - 16) as f32;
                let a = (200.0 - dist * 16.0).round() as u8;
                // Heavily contaminated by studio red backdrop (#F01414)
                let bg_mix = 1.0 - (f32::from(a) / 255.0);
                let r = (20.0 * (1.0 - bg_mix) + 240.0 * bg_mix).round() as u8;
                let g = (22.0 * (1.0 - bg_mix) + 20.0 * bg_mix).round() as u8;
                let b = (26.0 * (1.0 - bg_mix) + 20.0 * bg_mix).round() as u8;
                rgb.put_pixel(x, y, Rgb([r, g, b]));
                alpha[idx] = a;
            } else if x < 30 {
                // Faint residual red haze outside silhouette
                rgb.put_pixel(x, y, Rgb([240, 20, 20]));
                alpha[idx] = 8;
            } else {
                rgb.put_pixel(x, y, Rgb([240, 20, 20]));
                alpha[idx] = 0;
            }
        }
    }

    let fg = DynamicImage::ImageRgb8(rgb);
    let mask = RemoveBgMask::from_alpha(width, height, alpha).expect("red halo mask");
    let opts = RemoveBgOptions::default();
    assert!(opts.edge_decontaminate);

    let (refined_mask, composited) =
        refine_and_composite(&fg, &mask, &opts, None).expect("default refine_and_composite");
    let out = composited.to_rgba8();

    // 1. Confident interior pixels (alpha >= 245) stay exact
    assert_eq!(out.get_pixel(8, 8).0, [20, 22, 26, 255]);

    // 2. Faint outer red haze (alpha = 8) is gated to fully transparent
    assert_eq!(refined_mask.alpha_at(27, 8), Some(0));
    assert_eq!(out.get_pixel(27, 8).0[3], 0);

    // 3. Near-rim semi-transparent pixel (x=17, alpha=184) and far outer halo pixel (x=24, alpha=72)
    //    both recover dark foreground RGB instead of glowing red
    let near_rim = out.get_pixel(17, 8).0;
    assert!(
        near_rim[0] < 55,
        "expected red spill removed on near rim, got {near_rim:?}"
    );
    let far_halo = out.get_pixel(24, 8).0;
    assert!(
        far_halo[0] < 45,
        "expected wide-reach foreground recovery on outer halo, got {far_halo:?}"
    );
}

#[test]
fn inner_border_despill_cleans_opaque_red_lit_hair_rim_and_preserves_skin_and_red_clothing() {
    let width = 40u32;
    let height = 36u32;
    let mut rgb = RgbImage::new(width, height);
    let mut alpha = vec![0u8; (width * height) as usize];

    // Three horizontal bands against a bright studio red backdrop (x >= 20, alpha = 0):
    // - Band 0 (y = 0..12): Dark hair [18, 18, 22] with a 3 px opaque red-lit outer rim (x = 17..20)
    // - Band 1 (y = 12..24): Warm skin [220, 175, 155] right up to the opaque edge (x = 0..20)
    // - Band 2 (y = 24..36): Red clothing [210, 28, 28] right up to the opaque edge (x = 0..20)
    for y in 0..height {
        for x in 0..width {
            let idx = (y * width + x) as usize;
            if x >= 20 {
                rgb.put_pixel(x, y, Rgb([240, 20, 20]));
                alpha[idx] = 0;
            } else if y < 12 {
                alpha[idx] = 255;
                if x >= 17 {
                    rgb.put_pixel(x, y, Rgb([215, 22, 22]));
                } else {
                    rgb.put_pixel(x, y, Rgb([18, 18, 22]));
                }
            } else if y < 24 {
                alpha[idx] = 255;
                rgb.put_pixel(x, y, Rgb([220, 175, 155]));
            } else {
                alpha[idx] = 255;
                rgb.put_pixel(x, y, Rgb([210, 28, 28]));
            }
        }
    }

    let fg = DynamicImage::ImageRgb8(rgb);
    let mask = RemoveBgMask::from_alpha(width, height, alpha).expect("opaque rim mask");
    let (_, composited) = refine_and_composite(&fg, &mask, &RemoveBgOptions::default(), None)
        .expect("refine_and_composite");
    let out = composited.to_rgba8();

    // 1. Opaque red-lit hair rim (x=18, y=5) is despilled to dark hair
    let hair_rim = out.get_pixel(18, 5).0;
    assert!(
        hair_rim[0] < 45,
        "expected opaque red-lit hair rim despilled to dark hair, got {hair_rim:?}"
    );
    // Deep hair interior remains exact
    assert_eq!(out.get_pixel(6, 5).0, [18, 18, 22, 255]);

    // 2. Skin edge (x=19, y=18) stays untouched
    assert_eq!(out.get_pixel(19, 18).0, [220, 175, 155, 255]);

    // 3. Red clothing edge (x=19, y=30) stays untouched
    assert_eq!(out.get_pixel(19, 30).0, [210, 28, 28, 255]);
}

#[test]
fn embedded_manifest_publishes_verified_remove_bg_models() {
    let manifest = load_embedded_manifest().expect("embedded model_manifest.json must be valid");
    assert!(manifest.manifest_version >= 2);

    let remove_bg_models: Vec<_> = manifest
        .models
        .iter()
        .filter(|m| m.feature == ModelFeature::RemoveBg)
        .collect();
    assert!(
        remove_bg_models.len() >= 2,
        "expected both BiRefNet-lite and IS-Net in embedded manifest"
    );

    let birefnet = remove_bg_models
        .iter()
        .find(|m| m.id == BIREFNET_LITE_MODEL_ID)
        .expect("birefnet-lite must exist in manifest");
    assert_eq!(birefnet.license, "MIT");
    assert!(birefnet.default);
    assert_eq!(birefnet.sha256.len(), 64);
    assert!(birefnet.size_bytes > 0);

    let isnet = remove_bg_models
        .iter()
        .find(|m| m.id == ISNET_GENERAL_MODEL_ID)
        .expect("isnet-general-use must exist in manifest");
    assert_eq!(isnet.license, "Apache-2.0");
    assert!(!isnet.default);
    assert_eq!(isnet.sha256.len(), 64);
    assert!(isnet.size_bytes > 0);
}
