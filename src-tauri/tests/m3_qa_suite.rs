//! M3-QA-01 verification suite:
//! - Upscale (`/enhance`) zero-seam tiling across 2x–10x & Real-ESRGAN models, alpha preservation,
//!   16,384 px / 16,383 px WebP guards, per-tile progress, mid-tile cancellation & memory budgets
//! - Erase Object (`/remove-object`) manifest v6 (`lama_fp32.onnx`, `lama-manga-onnx`, `MI-GAN`),
//!   CPU/DirectML parity with per-model fallback (`EraseWarning::CpuFallback`), `app.log` telemetry,
//!   `ErrValidation` for incompatible ONNX graphs, conservative mask/dilation/compositing & EXIF alignment
//! - Opt-in (`#[ignore]`) live real-model M3 KPI benchmark (CPU & DirectML vs hardware-and-budgets.md)

use image::{
    DynamicImage, GrayImage, ImageEncoder, ImageFormat, Luma, Rgb, RgbImage, Rgba, RgbaImage,
};
use museum_image_generator_lib::commands::ai_ops::{
    enqueue_inpaint_job, enqueue_upscale_job, enqueue_upscale_job_with_runtime,
};
use museum_image_generator_lib::features::erase_object::dto::{
    EraseJobOptions, EraseMask, EraseOptions, EraseOutputFormat, EraseWarning, InpaintModelProfile,
    MIGAN_MODEL_ID,
};
use museum_image_generator_lib::features::erase_object::pipeline::{
    InpaintModelSpec, resize_binary_mask_conservative,
};
use museum_image_generator_lib::features::erase_object::service::{
    EraseContext, InpaintSession, erase_image, erase_image_to_memory,
};
use museum_image_generator_lib::features::upscale::dto::{
    REALESR_GENERAL_X4V3_MODEL_ID, REALESRGAN_X4PLUS_ANIME_6B_MODEL_ID, REALESRGAN_X4PLUS_MODEL_ID,
    UpscaleOptions, UpscaleOutputFormat, UpscaleScale,
};
use museum_image_generator_lib::features::upscale::pipeline::UpscaleModelSpec;
use museum_image_generator_lib::features::upscale::service::{
    SuperResolutionSession, UpscaleContext, upscale_image, upscale_to_memory_with_progress,
};
use museum_image_generator_lib::model::catalog::{
    ModelDownloadProgressEvent, ModelFeature, ModelFormat, ModelManifest, ModelManifestEntry,
    ModelManifestUpdatedEvent,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::job::{
    JobPayload, JobProgressEvent, JobStatus, MessageParam,
};
use museum_image_generator_lib::model::provider::ExecutionProvider;
use museum_image_generator_lib::model::settings::{
    ConflictPolicy, OutputConfig, PartialAppSettings, PerformanceProfile,
};
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::image_ops::{
    ExtractedMetadata, PreviewCache, encode_jpeg_mozjpeg,
};
use museum_image_generator_lib::services::job_queue::{JobQueue, ProgressEmitter};
use museum_image_generator_lib::services::logger::{init_logger, read_log_tail};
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
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-m3-qa-{label}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp m3 qa dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct UnlimitedDiskChecker;

impl DiskSpaceChecker for UnlimitedDiskChecker {
    fn available_bytes(&self, _dir: &Path) -> Result<u64, AppError> {
        Ok(u64::MAX / 4)
    }
}

struct NoopModelEmitter;

impl ModelDownloadEmitter for NoopModelEmitter {
    fn emit_progress(&self, _event: ModelDownloadProgressEvent) {}
    fn emit_manifest_updated(&self, _event: ModelManifestUpdatedEvent) {}
}

#[derive(Default)]
struct RecordingJobEmitter {
    events: Mutex<Vec<JobProgressEvent>>,
}

impl RecordingJobEmitter {
    fn snapshot(&self) -> Vec<JobProgressEvent> {
        self.events.lock().expect("lock events").clone()
    }
}

impl ProgressEmitter for RecordingJobEmitter {
    fn emit_progress(&self, event: JobProgressEvent) {
        self.events.lock().expect("lock events").push(event);
    }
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

fn push_varint(buf: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if v == 0 {
            break;
        }
    }
}

fn push_varint_field(buf: &mut Vec<u8>, field: u32, v: u64) {
    push_varint(buf, u64::from(field << 3));
    push_varint(buf, v);
}

fn push_len_delimited(buf: &mut Vec<u8>, field: u32, bytes: &[u8]) {
    push_varint(buf, u64::from((field << 3) | 2));
    push_varint(buf, bytes.len() as u64);
    buf.extend_from_slice(bytes);
}

enum OnnxDim<'a> {
    Value(i64),
    Param(&'a str),
}

fn encode_value_info(name: &str, dims: &[OnnxDim<'_>]) -> Vec<u8> {
    let mut shape = Vec::new();
    for dim in dims {
        let mut d = Vec::new();
        match dim {
            OnnxDim::Value(v) => push_varint_field(&mut d, 1, *v as u64),
            OnnxDim::Param(p) => push_len_delimited(&mut d, 2, p.as_bytes()),
        }
        push_len_delimited(&mut shape, 1, &d);
    }
    let mut tensor_type = Vec::new();
    push_varint_field(&mut tensor_type, 1, 1); // FLOAT
    push_len_delimited(&mut tensor_type, 2, &shape);

    let mut type_proto = Vec::new();
    push_len_delimited(&mut type_proto, 1, &tensor_type);

    let mut vi = Vec::new();
    push_len_delimited(&mut vi, 1, name.as_bytes());
    push_len_delimited(&mut vi, 2, &type_proto);
    vi
}

fn encode_string_attr(name: &str, value: &str) -> Vec<u8> {
    let mut attr = Vec::new();
    push_len_delimited(&mut attr, 1, name.as_bytes());
    push_len_delimited(&mut attr, 4, value.as_bytes());
    push_varint_field(&mut attr, 20, 3); // AttributeType::STRING
    attr
}

fn encode_float_initializer(name: &str, dims: &[u64], values: &[f32]) -> Vec<u8> {
    let mut tensor = Vec::new();
    for &d in dims {
        push_varint_field(&mut tensor, 1, d);
    }
    push_varint_field(&mut tensor, 2, 1); // FLOAT
    let mut raw = Vec::with_capacity(values.len() * 4);
    for &v in values {
        raw.extend_from_slice(&v.to_le_bytes());
    }
    push_len_delimited(&mut tensor, 8, name.as_bytes());
    push_len_delimited(&mut tensor, 9, &raw);
    tensor
}

fn encode_int64_initializer(name: &str, values: &[i64]) -> Vec<u8> {
    let mut tensor = Vec::new();
    push_varint_field(&mut tensor, 1, values.len() as u64);
    push_varint_field(&mut tensor, 2, 7); // INT64
    for &v in values {
        push_varint_field(&mut tensor, 7, v as u64);
    }
    push_len_delimited(&mut tensor, 8, name.as_bytes());
    tensor
}

/// Dynamic 4x ONNX `Resize(nearest)` model compatible with Real-ESRGAN NCHW `[1,3,H,W] -> [1,3,4H,4W]`.
fn build_upscale_4x_onnx_bytes() -> Vec<u8> {
    let mut resize_node = Vec::new();
    push_len_delimited(&mut resize_node, 1, b"input");
    push_len_delimited(&mut resize_node, 1, b"roi");
    push_len_delimited(&mut resize_node, 1, b"scales");
    push_len_delimited(&mut resize_node, 2, b"output");
    push_len_delimited(&mut resize_node, 4, b"Resize");
    push_len_delimited(&mut resize_node, 5, &encode_string_attr("mode", "nearest"));

    let roi_init = encode_float_initializer("roi", &[0], &[]);
    let scales_init = encode_float_initializer("scales", &[4], &[1.0, 1.0, 4.0, 4.0]);
    let input = encode_value_info(
        "input",
        &[
            OnnxDim::Value(1),
            OnnxDim::Value(3),
            OnnxDim::Param("H"),
            OnnxDim::Param("W"),
        ],
    );
    let output = encode_value_info(
        "output",
        &[
            OnnxDim::Value(1),
            OnnxDim::Value(3),
            OnnxDim::Param("OH"),
            OnnxDim::Param("OW"),
        ],
    );

    let mut graph = Vec::new();
    push_len_delimited(&mut graph, 1, &resize_node);
    push_len_delimited(&mut graph, 2, b"m3_qa_upscale_4x");
    push_len_delimited(&mut graph, 5, &roi_init);
    push_len_delimited(&mut graph, 5, &scales_init);
    push_len_delimited(&mut graph, 11, &input);
    push_len_delimited(&mut graph, 12, &output);

    let mut opset = Vec::new();
    push_varint_field(&mut opset, 2, 11);

    let mut model = Vec::new();
    push_varint_field(&mut model, 1, 7);
    push_len_delimited(&mut model, 7, &graph);
    push_len_delimited(&mut model, 8, &opset);
    model
}

/// Real 2-input LaMa ONNX graph: `output = Add(image, mask)` with dynamic `[1,3,H,W]` + `[1,1,H,W]`.
fn build_lama_two_input_onnx_bytes() -> Vec<u8> {
    let mut add_node = Vec::new();
    push_len_delimited(&mut add_node, 1, b"image");
    push_len_delimited(&mut add_node, 1, b"mask");
    push_len_delimited(&mut add_node, 2, b"output");
    push_len_delimited(&mut add_node, 4, b"Add");

    let image_vi = encode_value_info(
        "image",
        &[
            OnnxDim::Value(1),
            OnnxDim::Value(3),
            OnnxDim::Param("H"),
            OnnxDim::Param("W"),
        ],
    );
    let mask_vi = encode_value_info(
        "mask",
        &[
            OnnxDim::Value(1),
            OnnxDim::Value(1),
            OnnxDim::Param("H"),
            OnnxDim::Param("W"),
        ],
    );
    let output_vi = encode_value_info(
        "output",
        &[
            OnnxDim::Value(1),
            OnnxDim::Value(3),
            OnnxDim::Param("H"),
            OnnxDim::Param("W"),
        ],
    );

    let mut graph = Vec::new();
    push_len_delimited(&mut graph, 1, &add_node);
    push_len_delimited(&mut graph, 2, b"m3_qa_lama_two_input");
    push_len_delimited(&mut graph, 11, &image_vi);
    push_len_delimited(&mut graph, 11, &mask_vi);
    push_len_delimited(&mut graph, 12, &output_vi);

    let mut opset = Vec::new();
    push_varint_field(&mut opset, 2, 11);

    let mut model = Vec::new();
    push_varint_field(&mut model, 1, 7);
    push_len_delimited(&mut model, 7, &graph);
    push_len_delimited(&mut model, 8, &opset);
    model
}

/// Real 1-input 4-channel MI-GAN ONNX graph: `Slice(input, starts=[1], ends=[4], axes=[1])`.
fn build_migan_4ch_onnx_bytes() -> Vec<u8> {
    let mut slice_node = Vec::new();
    push_len_delimited(&mut slice_node, 1, b"input");
    push_len_delimited(&mut slice_node, 1, b"starts");
    push_len_delimited(&mut slice_node, 1, b"ends");
    push_len_delimited(&mut slice_node, 1, b"axes");
    push_len_delimited(&mut slice_node, 2, b"output");
    push_len_delimited(&mut slice_node, 4, b"Slice");

    let starts = encode_int64_initializer("starts", &[1]);
    let ends = encode_int64_initializer("ends", &[4]);
    let axes = encode_int64_initializer("axes", &[1]);

    let input_vi = encode_value_info(
        "input",
        &[
            OnnxDim::Value(1),
            OnnxDim::Value(4),
            OnnxDim::Param("H"),
            OnnxDim::Param("W"),
        ],
    );
    let output_vi = encode_value_info(
        "output",
        &[
            OnnxDim::Value(1),
            OnnxDim::Value(3),
            OnnxDim::Param("H"),
            OnnxDim::Param("W"),
        ],
    );

    let mut graph = Vec::new();
    push_len_delimited(&mut graph, 1, &slice_node);
    push_len_delimited(&mut graph, 2, b"m3_qa_migan_4ch");
    push_len_delimited(&mut graph, 5, &starts);
    push_len_delimited(&mut graph, 5, &ends);
    push_len_delimited(&mut graph, 5, &axes);
    push_len_delimited(&mut graph, 11, &input_vi);
    push_len_delimited(&mut graph, 12, &output_vi);

    let mut opset = Vec::new();
    push_varint_field(&mut opset, 2, 11);

    let mut model = Vec::new();
    push_varint_field(&mut model, 1, 7);
    push_len_delimited(&mut model, 7, &graph);
    push_len_delimited(&mut model, 8, &opset);
    model
}

fn manifest_entry(
    id: &str,
    name: &str,
    feature: ModelFeature,
    license: &str,
    bytes: &[u8],
    default: bool,
) -> ModelManifestEntry {
    ModelManifestEntry {
        id: id.to_string(),
        name: name.to_string(),
        feature,
        version: "1.0.0".to_string(),
        format: ModelFormat::Onnx,
        url: format!("https://example.invalid/{id}.onnx"),
        sha256: sha256_hex(bytes),
        size_bytes: bytes.len() as u64,
        license: license.to_string(),
        default,
        min_ram_mb: 2048,
        companions: Vec::new(),
    }
}

fn setup_multi_model_env(
    root: &Path,
    provider: ExecutionProvider,
    profile: PerformanceProfile,
    models: Vec<(ModelManifestEntry, Vec<u8>)>,
) -> (ConfigStore, ModelManager) {
    let config_dir = root.join("config");
    let models_dir = root.join("models");
    fs::create_dir_all(&models_dir).expect("create models dir");

    let config_store = ConfigStore::with_defaults(config_dir.join("settings.json"));
    config_store
        .update(PartialAppSettings {
            execution_provider: Some(provider),
            performance_profile: Some(profile),
            model_storage_dir: Some(Some(models_dir.to_string_lossy().to_string())),
            ..Default::default()
        })
        .expect("update qa settings");

    let mut entries = Vec::with_capacity(models.len());
    for (entry, bytes) in models {
        fs::write(models_dir.join(format!("{}.onnx", entry.id)), &bytes)
            .expect("write model fixture");
        entries.push(entry);
    }

    let manifest = ModelManifest {
        manifest_version: 6,
        updated_at: "2026-12-29T00:00:00Z".to_string(),
        models: entries,
    };

    let model_manager = ModelManager::with_dependencies(
        config_store.clone(),
        models_dir,
        Some(manifest),
        Arc::new(UnlimitedDiskChecker),
        Arc::new(NoopModelEmitter),
    );
    (config_store, model_manager)
}

fn build_smooth_rgba_gradient(width: u32, height: u32) -> RgbaImage {
    let mut img = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let r = (30 + (x * 180) / width.max(1)) as u8;
            let g = (40 + (y * 170) / height.max(1)) as u8;
            let b = (60 + ((x + y) * 140) / (width + height).max(1)) as u8;
            let a = if x < width / 4 {
                96
            } else if x < (3 * width) / 4 {
                200
            } else {
                255
            };
            img.put_pixel(x, y, Rgba([r, g, b, a]));
        }
    }
    img
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn encode_alpha_mask_png_data_url(mask: &GrayImage) -> String {
    let mut rgba = RgbaImage::new(mask.width(), mask.height());
    for (x, y, p) in mask.enumerate_pixels() {
        let alpha = if p.0[0] >= 128 { 255 } else { 0 };
        rgba.put_pixel(x, y, Rgba([236, 72, 153, alpha]));
    }
    let mut png_bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            image::ExtendedColorType::Rgba8,
        )
        .expect("encode alpha mask png");
    format!("data:image/png;base64,{}", encode_base64(&png_bytes))
}

fn options_to_map<T: serde::Serialize>(options: &T) -> Map<String, Value> {
    match serde_json::to_value(options).expect("serialize job options") {
        Value::Object(map) => map,
        _ => unreachable!("options must serialize to JSON object"),
    }
}

async fn wait_for_terminal_event(
    emitter: &RecordingJobEmitter,
    job_id: &str,
    timeout: Duration,
) -> JobProgressEvent {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(ev) = emitter.snapshot().into_iter().find(|e| {
            e.job_id == job_id
                && matches!(
                    e.status,
                    JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled
                )
        }) {
            return ev;
        }
        assert!(Instant::now() < deadline, "job {job_id} timed out");
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

fn assert_no_tmp_files(dir: &Path) {
    if !dir.exists() {
        return;
    }
    for entry in fs::read_dir(dir).expect("read dir for tmp check") {
        let path = entry.expect("dir entry").path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        assert!(
            !name.ends_with(".tmp"),
            "unexpected leftover .tmp file: {}",
            path.display()
        );
    }
}

/// Area 1a (`M3-QA-01`): Zero visible tile seams across 2x/4x/6x/8x/10x Real-ESRGAN models + alpha preservation.
#[test]
fn qa_upscale_zero_tile_seams_across_2x_to_10x_and_real_esrgan_models() {
    // 1. Verify embedded manifest (>= v6) upscale catalog entries & OSI licenses.
    let embedded = load_embedded_manifest().expect("load embedded model_manifest.json");
    assert!(embedded.manifest_version >= 6);
    let general = embedded
        .models
        .iter()
        .find(|m| m.id == REALESR_GENERAL_X4V3_MODEL_ID)
        .expect("realesr-general-x4v3 present in embedded manifest");
    assert_eq!(general.feature, ModelFeature::Upscale);
    assert_eq!(general.license, "BSD-3-Clause");
    assert!(general.default);
    assert!(
        embedded
            .models
            .iter()
            .any(|m| m.id == "realesrgan-onnx" && m.license == "BSD-3-Clause")
    );

    // 2. Run tiled real-ORT upscales across 2x..10x and all 3 Real-ESRGAN model IDs.
    let temp = TempDirGuard::new("upscale-seams");
    let onnx_bytes = build_upscale_4x_onnx_bytes();
    let models = vec![
        (
            manifest_entry(
                REALESR_GENERAL_X4V3_MODEL_ID,
                "Real-ESRGAN General x4v3",
                ModelFeature::Upscale,
                "BSD-3-Clause",
                &onnx_bytes,
                true,
            ),
            onnx_bytes.clone(),
        ),
        (
            manifest_entry(
                REALESRGAN_X4PLUS_MODEL_ID,
                "RealESRGAN x4plus",
                ModelFeature::Upscale,
                "BSD-3-Clause",
                &onnx_bytes,
                false,
            ),
            onnx_bytes.clone(),
        ),
        (
            manifest_entry(
                REALESRGAN_X4PLUS_ANIME_6B_MODEL_ID,
                "RealESRGAN x4plus anime 6B",
                ModelFeature::Upscale,
                "BSD-3-Clause",
                &onnx_bytes,
                false,
            ),
            onnx_bytes,
        ),
    ];

    let (store, manager) = setup_multi_model_env(
        &temp.path,
        ExecutionProvider::Cpu,
        PerformanceProfile::Balanced,
        models,
    );
    let runtime = OrtRuntime::new(store.clone(), manager.clone());
    let ctx = UpscaleContext {
        config_store: &store,
        model_manager: &manager,
        ort_runtime: &runtime,
    };

    // 160x120 gradient with tile_size=64, tile_pad=16 -> 3x2 = 6 tiles with interior seams at x=64,128 & y=64.
    let src_w = 160u32;
    let src_h = 120u32;
    let input_path = temp.path.join("gradient_alpha.png");
    build_smooth_rgba_gradient(src_w, src_h)
        .save_with_format(&input_path, ImageFormat::Png)
        .expect("save gradient png");

    let cases: &[(UpscaleScale, &str, UpscaleOutputFormat)] = &[
        (
            UpscaleScale::X2,
            REALESR_GENERAL_X4V3_MODEL_ID,
            UpscaleOutputFormat::Png,
        ),
        (
            UpscaleScale::X4,
            REALESR_GENERAL_X4V3_MODEL_ID,
            UpscaleOutputFormat::Png,
        ),
        (
            UpscaleScale::X6,
            REALESRGAN_X4PLUS_MODEL_ID,
            UpscaleOutputFormat::Webp,
        ),
        (
            UpscaleScale::X8,
            REALESRGAN_X4PLUS_ANIME_6B_MODEL_ID,
            UpscaleOutputFormat::Png,
        ),
        (
            UpscaleScale::X10,
            REALESR_GENERAL_X4V3_MODEL_ID,
            UpscaleOutputFormat::Jpeg,
        ),
    ];

    let cancel = CancellationToken::new();
    for &(scale, model_id, format) in cases {
        let options = UpscaleOptions {
            model_id: Some(model_id.to_string()),
            scale,
            output_format: format,
            quality: 95,
            lossless: format == UpscaleOutputFormat::Webp,
            tile_size: Some(64),
            tile_pad: 16,
            ..UpscaleOptions::default()
        };

        let mut seen_tiles = 0usize;
        let result = upscale_to_memory_with_progress(&input_path, &options, &ctx, &cancel, |p| {
            seen_tiles = seen_tiles.max(p.tile_index);
            assert_eq!(p.tile_total, 6, "160x120 at tile_size=64 must use 6 tiles");
        })
        .unwrap_or_else(|e| panic!("upscale failed for {model_id} {}: {e:?}", scale.as_str()));

        assert_eq!(seen_tiles, 6);
        assert_eq!(result.model_id, model_id);
        assert_eq!(result.output_width, src_w * scale.factor());
        assert_eq!(result.output_height, src_h * scale.factor());

        let decoded = image::load_from_memory(&result.bytes).expect("decode upscaled output");
        assert_eq!(
            (decoded.width(), decoded.height()),
            (result.output_width, result.output_height)
        );

        // Check zero visible seam jump across interior tile boundaries x = 64*scale and y = 64*scale.
        let rgba = decoded.to_rgba8();
        let seam_x = 64 * scale.factor();
        let seam_y = 64 * scale.factor();
        let mut max_vertical_seam_jump = 0u8;
        for y in (seam_y / 2)..(seam_y + seam_y / 2) {
            let left = rgba.get_pixel(seam_x - 1, y).0;
            let right = rgba.get_pixel(seam_x, y).0;
            for c in 0..3 {
                max_vertical_seam_jump = max_vertical_seam_jump.max(left[c].abs_diff(right[c]));
            }
        }
        let mut max_horizontal_seam_jump = 0u8;
        for x in (seam_x / 2)..(seam_x + seam_x / 2) {
            let top = rgba.get_pixel(x, seam_y - 1).0;
            let bottom = rgba.get_pixel(x, seam_y).0;
            for c in 0..3 {
                max_horizontal_seam_jump = max_horizontal_seam_jump.max(top[c].abs_diff(bottom[c]));
            }
        }
        let max_allowed = if format == UpscaleOutputFormat::Jpeg {
            8
        } else {
            5
        };
        assert!(
            max_vertical_seam_jump <= max_allowed && max_horizontal_seam_jump <= max_allowed,
            "tile seam jump too high for {} ({model_id}): v={max_vertical_seam_jump}, h={max_horizontal_seam_jump}",
            scale.as_str()
        );

        // Alpha preservation for PNG & WebP; opaque flatten for JPEG.
        let alpha_left = rgba.get_pixel(4, result.output_height / 2).0[3];
        let alpha_mid = rgba
            .get_pixel(result.output_width / 2, result.output_height / 2)
            .0[3];
        let alpha_right = rgba
            .get_pixel(result.output_width - 4, result.output_height / 2)
            .0[3];
        if format == UpscaleOutputFormat::Jpeg {
            assert_eq!(alpha_left, 255);
            assert_eq!(alpha_mid, 255);
            assert_eq!(alpha_right, 255);
        } else {
            assert!(
                alpha_left.abs_diff(96) <= 2,
                "alpha left band not preserved for {}: {alpha_left}",
                scale.as_str()
            );
            assert!(
                alpha_mid.abs_diff(200) <= 2,
                "alpha mid band not preserved for {}: {alpha_mid}",
                scale.as_str()
            );
            assert_eq!(alpha_right, 255);
        }
    }
}

/// Area 1b (`M3-QA-01`): 16,384 px / 16,383 px WebP guards, Tile X/Y progress, mid-tile cancel & memory budgets.
#[tokio::test]
async fn qa_upscale_bounds_tile_progress_cancellation_and_memory_budget() {
    let temp = TempDirGuard::new("upscale-bounds");
    let onnx_bytes = build_upscale_4x_onnx_bytes();
    let (store, manager) = setup_multi_model_env(
        &temp.path,
        ExecutionProvider::Cpu,
        PerformanceProfile::Eco,
        vec![(
            manifest_entry(
                REALESR_GENERAL_X4V3_MODEL_ID,
                "Real-ESRGAN General x4v3",
                ModelFeature::Upscale,
                "BSD-3-Clause",
                &onnx_bytes,
                true,
            ),
            onnx_bytes,
        )],
    );
    let runtime = OrtRuntime::new(store.clone(), manager.clone());

    // 1. Verify 8 GB laptop PerformanceProfile budgets (Eco vs Balanced).
    let eco = PerformanceProfile::Eco.budget(4);
    assert_eq!(eco.upscale_gpu_tile_size, 256);
    assert_eq!(eco.upscale_cpu_tile_size, 128);
    assert_eq!(eco.max_cached_sessions, 1);
    let balanced = PerformanceProfile::Balanced.budget(4);
    assert_eq!(balanced.upscale_gpu_tile_size, 512);
    assert_eq!(balanced.upscale_cpu_tile_size, 256);

    // 2. Verify hard output caps (16,384 px PNG & 16,383 px WebP -> ErrValidation before inference).
    let oversize_png = temp.path.join("wide_4097.png");
    RgbImage::from_pixel(4097, 8, Rgb([100, 120, 140]))
        .save_with_format(&oversize_png, ImageFormat::Png)
        .expect("save 4097px png");
    let exact_16384_src = temp.path.join("wide_4096.png");
    RgbImage::from_pixel(4096, 8, Rgb([100, 120, 140]))
        .save_with_format(&exact_16384_src, ImageFormat::Png)
        .expect("save 4096px png");

    let out_dir = temp.path.join("out");
    fs::create_dir_all(&out_dir).expect("create out dir");

    let png_cap_err = upscale_image(
        &oversize_png,
        Some(&out_dir),
        &UpscaleOptions {
            scale: UpscaleScale::X4,
            output_format: UpscaleOutputFormat::Png,
            ..UpscaleOptions::default()
        },
        &OutputConfig::default(),
        &store,
        &manager,
        &runtime,
    )
    .expect_err("16,388 px PNG must fail fast with ErrValidation");
    assert!(matches!(png_cap_err, AppError::ErrValidation(_)));

    let webp_cap_err = upscale_image(
        &exact_16384_src,
        Some(&out_dir),
        &UpscaleOptions {
            scale: UpscaleScale::X4,
            output_format: UpscaleOutputFormat::Webp,
            ..UpscaleOptions::default()
        },
        &OutputConfig::default(),
        &store,
        &manager,
        &runtime,
    )
    .expect_err("16,384 px WebP exceeds 16,383 px cap and must fail with ErrValidation");
    assert!(matches!(webp_cap_err, AppError::ErrValidation(_)));

    // 3. Enqueue multi-tile Upscale job and assert monotonic job_upscale_tile ("Tile X/Y") progress.
    let multi_tile_src = temp.path.join("tiles.png");
    build_smooth_rgba_gradient(160, 120)
        .save_with_format(&multi_tile_src, ImageFormat::Png)
        .expect("save tiles png");

    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());
    let handle = enqueue_upscale_job(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![multi_tile_src.to_string_lossy().into_owned()],
            output_dir: Some(out_dir.to_string_lossy().into_owned()),
            options: options_to_map(&UpscaleOptions {
                scale: UpscaleScale::X2,
                output_format: UpscaleOutputFormat::Png,
                tile_size: Some(64),
                tile_pad: 16,
                ..UpscaleOptions::default()
            }),
        },
        emitter.clone(),
    )
    .expect("enqueue upscale job");

    let completed =
        wait_for_terminal_event(&emitter, &handle.job_id, Duration::from_secs(30)).await;
    assert_eq!(completed.status, JobStatus::Completed);
    let tile_events: Vec<JobProgressEvent> = emitter
        .snapshot()
        .into_iter()
        .filter(|e| e.job_id == handle.job_id && e.message_key == "job_upscale_tile")
        .collect();
    assert!(
        tile_events.len() >= 6,
        "expected per-tile progress events for all 6 tiles, got {}",
        tile_events.len()
    );
    assert!(
        tile_events.iter().any(|e| {
            e.message_params.as_ref().is_some_and(|params| {
                params.get("tile") == Some(&MessageParam::Uint(6))
                    && params.get("total") == Some(&MessageParam::Uint(6))
                    && params.get("label") == Some(&MessageParam::Text("Tile 6/6".to_string()))
            })
        }),
        "expected final job_upscale_tile progress event with tile=6, total=6, label='Tile 6/6'"
    );
    assert_no_tmp_files(&out_dir);

    // 4. Mid-tile cancellation stops before remaining tiles and writes zero output / .tmp files.
    struct SlowCancelSession {
        tile_counter: Arc<AtomicUsize>,
        first_tile_tx: Mutex<Option<oneshot::Sender<()>>>,
    }

    impl SuperResolutionSession for SlowCancelSession {
        fn run_tile(
            &mut self,
            tile: &RgbImage,
            _spec: &UpscaleModelSpec,
        ) -> Result<RgbImage, OrtInferenceError> {
            let n = self.tile_counter.fetch_add(1, Ordering::SeqCst) + 1;
            if n == 1 {
                if let Some(tx) = self.first_tile_tx.lock().expect("lock tx").take() {
                    let _ = tx.send(());
                }
                std::thread::sleep(Duration::from_millis(120));
            }
            Ok(RgbImage::from_pixel(
                tile.width() * 4,
                tile.height() * 4,
                Rgb([64, 128, 192]),
            ))
        }
    }

    struct SlowCancelFactory {
        tile_counter: Arc<AtomicUsize>,
        first_tile_tx: Mutex<Option<oneshot::Sender<()>>>,
    }

    impl OrtSessionFactory for SlowCancelFactory {
        type Session = SlowCancelSession;

        fn directml_supported(&self) -> bool {
            false
        }

        fn create_session(
            &self,
            _model_path: &Path,
            _provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            Ok(SlowCancelSession {
                tile_counter: Arc::clone(&self.tile_counter),
                first_tile_tx: Mutex::new(self.first_tile_tx.lock().expect("lock").take()),
            })
        }
    }

    let (tx, rx) = oneshot::channel();
    let tile_counter = Arc::new(AtomicUsize::new(0));
    let mock_runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        SlowCancelFactory {
            tile_counter: Arc::clone(&tile_counter),
            first_tile_tx: Mutex::new(Some(tx)),
        },
    );

    let cancel_out_dir = temp.path.join("cancel_out");
    fs::create_dir_all(&cancel_out_dir).expect("create cancel_out");
    let cancel_emitter = Arc::new(RecordingJobEmitter::default());
    let cancel_handle = enqueue_upscale_job_with_runtime(
        &queue,
        &store,
        &manager,
        &mock_runtime,
        JobPayload {
            inputs: vec![multi_tile_src.to_string_lossy().into_owned()],
            output_dir: Some(cancel_out_dir.to_string_lossy().into_owned()),
            options: options_to_map(&UpscaleOptions {
                scale: UpscaleScale::X4,
                output_format: UpscaleOutputFormat::Png,
                tile_size: Some(64),
                tile_pad: 16,
                ..UpscaleOptions::default()
            }),
        },
        cancel_emitter.clone(),
    )
    .expect("enqueue cancellable upscale job");

    tokio::time::timeout(Duration::from_secs(5), rx)
        .await
        .expect("first tile should start before timeout")
        .expect("first tile sender should not drop");
    let emitter_dyn: Arc<dyn ProgressEmitter> = cancel_emitter.clone();
    assert!(
        queue.cancel_job(&cancel_handle.job_id, &emitter_dyn),
        "cancel_job must return true for running upscale job"
    );

    let cancelled = wait_for_terminal_event(
        &cancel_emitter,
        &cancel_handle.job_id,
        Duration::from_secs(10),
    )
    .await;
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert_eq!(cancelled.error_code.as_deref(), Some("ErrCancelled"));
    assert!(
        tile_counter.load(Ordering::SeqCst) < 6,
        "cancellation must stop before completing all 6 tiles"
    );
    assert_eq!(
        fs::read_dir(&cancel_out_dir)
            .expect("read cancel_out")
            .count(),
        0,
        "cancelled upscale must leave zero output or .tmp files"
    );
}

/// Area 2a (`M3-QA-01`): Manifest v6 (`lama_fp32.onnx`, `lama-manga-onnx`, `MI-GAN`),
/// DirectML -> CPU per-model fallback (`EraseWarning::CpuFallback`), and `app.log` stage telemetry.
#[test]
fn qa_erase_manifest_v6_lama_migan_cpu_directml_parity_and_telemetry() {
    let temp = TempDirGuard::new("erase-parity");
    let _log_path = init_logger(temp.path.join("logs-root"));

    // 1. Verify embedded manifest (>= v6) LaMa ONNX & LaMa Manga ONNX metadata.
    let embedded = load_embedded_manifest().expect("load embedded model_manifest.json");
    assert!(embedded.manifest_version >= 6);
    let lama = embedded
        .models
        .iter()
        .find(|m| m.id == "lama-onnx")
        .expect("lama-onnx in embedded manifest");
    assert_eq!(lama.feature, ModelFeature::EraseObject);
    assert_eq!(lama.license, "Apache-2.0");
    assert!(lama.default);
    assert!(
        lama.url.ends_with("lama_fp32.onnx"),
        "expected Opset 17 lama_fp32.onnx, got {}",
        lama.url
    );
    let lama_manga = embedded
        .models
        .iter()
        .find(|m| m.id == "lama-manga-onnx")
        .expect("lama-manga-onnx in embedded manifest");
    assert_eq!(lama_manga.feature, ModelFeature::EraseObject);
    assert_eq!(lama_manga.license, "Apache-2.0");
    assert!(lama_manga.url.ends_with("lama-manga.onnx"));

    // 2. Run real-ORT LaMa ONNX, LaMa Manga ONNX, and MI-GAN on CPU and verify app.log telemetry.
    let lama_bytes = build_lama_two_input_onnx_bytes();
    let migan_bytes = build_migan_4ch_onnx_bytes();
    let (store, manager) = setup_multi_model_env(
        &temp.path,
        ExecutionProvider::Cpu,
        PerformanceProfile::Balanced,
        vec![
            (
                manifest_entry(
                    "lama-onnx",
                    "LaMa ONNX",
                    ModelFeature::EraseObject,
                    "Apache-2.0",
                    &lama_bytes,
                    true,
                ),
                lama_bytes.clone(),
            ),
            (
                manifest_entry(
                    "lama-manga-onnx",
                    "LaMa Manga ONNX",
                    ModelFeature::EraseObject,
                    "Apache-2.0",
                    &lama_bytes,
                    false,
                ),
                lama_bytes.clone(),
            ),
            (
                manifest_entry(
                    MIGAN_MODEL_ID,
                    "MI-GAN",
                    ModelFeature::EraseObject,
                    "MIT",
                    &migan_bytes,
                    false,
                ),
                migan_bytes.clone(),
            ),
        ],
    );
    let runtime = OrtRuntime::new(store.clone(), manager.clone());
    let ctx = EraseContext {
        config_store: &store,
        model_manager: &manager,
        ort_runtime: &runtime,
    };
    let cancel = CancellationToken::new();

    let src_path = temp.path.join("scene.png");
    RgbImage::from_pixel(64, 64, Rgb([90, 110, 130]))
        .save_with_format(&src_path, ImageFormat::Png)
        .expect("save scene png");
    let mut mask_img = GrayImage::from_pixel(64, 64, Luma([0]));
    for y in 24..40 {
        for x in 24..40 {
            mask_img.put_pixel(x, y, Luma([255]));
        }
    }
    let mask = EraseMask::from_gray_image(&mask_img).expect("build erase mask");

    for (model_id, expected_profile) in [
        ("lama-onnx", InpaintModelProfile::LaMa),
        ("lama-manga-onnx", InpaintModelProfile::LaMa),
        (MIGAN_MODEL_ID, InpaintModelProfile::MiGan),
    ] {
        let mem = erase_image_to_memory(
            &src_path,
            &mask,
            &EraseOptions {
                model_id: Some(model_id.to_string()),
                output_format: EraseOutputFormat::Png,
                ..EraseOptions::default()
            },
            &ctx,
            &cancel,
        )
        .unwrap_or_else(|e| panic!("CPU real-ort erase failed for {model_id}: {e:?}"));

        assert_eq!(mem.model_id, model_id);
        assert_eq!(mem.model_profile, expected_profile);
        assert_eq!(mem.active_provider, ExecutionProvider::Cpu);
        assert!(!mem.fallback_to_cpu);
        assert_eq!((mem.width, mem.height), (64, 64));
    }

    let log_tail = read_log_tail();
    for needle in [
        "Erase inference timings:",
        "Erase job timings:",
        "requested_ep=",
        "active_ep=",
        "fallback_reason=",
        "crop=",
        "mask_coverage=",
        "decode_ms=",
        "inference_ms=",
        "composite_ms=",
        "encode_ms=",
        "total_ms=",
    ] {
        assert!(
            log_tail.contains(needle),
            "app.log missing expected telemetry field `{needle}`:\n{log_tail}"
        );
    }

    // 3. Verify DirectML failure on `lama-manga-onnx` emits `EraseWarning::CpuFallback`
    //    and scopes DirectML degradation strictly to `lama-manga-onnx` (upscale stays on DirectML).
    struct DualSession {
        provider: ActiveExecutionProvider,
        fail_dml: bool,
    }

    impl InpaintSession for DualSession {
        fn run_inpaint(
            &mut self,
            crop_rgb: &RgbImage,
            _crop_mask: &GrayImage,
            _spec: &InpaintModelSpec,
        ) -> Result<RgbImage, OrtInferenceError> {
            if self.provider == ActiveExecutionProvider::DirectMl && self.fail_dml {
                return Err(OrtInferenceError::Execution(
                    "Non-zero status code returned while running MatMul node. 80070057".to_string(),
                ));
            }
            Ok(RgbImage::from_pixel(
                crop_rgb.width(),
                crop_rgb.height(),
                Rgb([90, 110, 130]),
            ))
        }
    }

    struct SelectiveDmlFactory;

    impl OrtSessionFactory for SelectiveDmlFactory {
        type Session = DualSession;

        fn directml_supported(&self) -> bool {
            true
        }

        fn create_session(
            &self,
            model_path: &Path,
            provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            let name = model_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            Ok(DualSession {
                provider,
                fail_dml: name.contains("lama-manga-onnx"),
            })
        }
    }

    let upscale_bytes = build_upscale_4x_onnx_bytes();
    let (dml_store, dml_manager) = setup_multi_model_env(
        &temp.path.join("dml-parity"),
        ExecutionProvider::Auto,
        PerformanceProfile::Balanced,
        vec![
            (
                manifest_entry(
                    "lama-manga-onnx",
                    "LaMa Manga ONNX",
                    ModelFeature::EraseObject,
                    "Apache-2.0",
                    &lama_bytes,
                    true,
                ),
                lama_bytes,
            ),
            (
                manifest_entry(
                    REALESR_GENERAL_X4V3_MODEL_ID,
                    "Real-ESRGAN General x4v3",
                    ModelFeature::Upscale,
                    "BSD-3-Clause",
                    &upscale_bytes,
                    true,
                ),
                upscale_bytes,
            ),
        ],
    );
    let dml_runtime = OrtRuntimeCore::with_factory(
        dml_store.clone(),
        dml_manager.clone(),
        OrtRuntimeConfig::default(),
        SelectiveDmlFactory,
    );
    let dml_out_dir = temp.path.join("dml-out");
    fs::create_dir_all(&dml_out_dir).expect("create dml-out");
    let dml_ctx = EraseContext {
        config_store: &dml_store,
        model_manager: &dml_manager,
        ort_runtime: &dml_runtime,
    };

    let fallback_item = erase_image(
        &src_path,
        &mask,
        Some(&dml_out_dir),
        &EraseOptions {
            model_id: Some("lama-manga-onnx".to_string()),
            conflict_policy: Some(ConflictPolicy::AutoRename),
            ..EraseOptions::default()
        },
        &OutputConfig::default(),
        &dml_ctx,
    )
    .expect("lama-manga-onnx must fall back to CPU cleanly");

    assert!(fallback_item.fallback_to_cpu);
    assert_eq!(fallback_item.active_provider, ExecutionProvider::Cpu);
    assert!(
        fallback_item
            .warnings
            .iter()
            .any(|w| matches!(w, EraseWarning::CpuFallback { .. }))
    );
    assert!(dml_runtime.is_model_directml_degraded("lama-manga-onnx"));
    assert!(!dml_runtime.is_model_directml_degraded(REALESR_GENERAL_X4V3_MODEL_ID));

    let healthy_upscale = dml_runtime
        .run_session_with_provider(
            REALESR_GENERAL_X4V3_MODEL_ID,
            ExecutionProvider::Auto,
            |s| Ok(s.provider),
        )
        .expect("upscale model must remain healthy on DirectML");
    assert_eq!(
        healthy_upscale.active_provider,
        ActiveExecutionProvider::DirectMl
    );
    assert!(!healthy_upscale.fallback_to_cpu);
}

/// Area 2b + Area 3 (`M3-QA-01`): Invalid ONNX graph -> `ErrValidation`, ghost-free conservative mask
/// downscaling/dilation/compositing, and EXIF-rotated photo 1:1 mask alignment end-to-end.
#[tokio::test]
async fn qa_erase_invalid_graph_validation_ghost_free_mask_and_exif_alignment() {
    let temp = TempDirGuard::new("erase-exif");
    let lama_bytes = build_lama_two_input_onnx_bytes();
    let corrupt_bytes = b"not-a-valid-onnx-protobuf".to_vec();

    // 1. Incompatible ONNX graph (ShapeInferenceError) fails as ErrValidation on every EP
    //    without tripping DirectML degradation.
    struct GraphErrorFactory;

    impl OrtSessionFactory for GraphErrorFactory {
        type Session = ();

        fn directml_supported(&self) -> bool {
            true
        }

        fn create_session(
            &self,
            _model_path: &Path,
            _provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            Err(
                "Node (DFT_20) Op (DFT) [ShapeInferenceError] one-sided DFT requires real input"
                    .to_string(),
            )
        }
    }

    let (graph_store, graph_manager) = setup_multi_model_env(
        &temp.path.join("graph-err"),
        ExecutionProvider::Auto,
        PerformanceProfile::Balanced,
        vec![(
            manifest_entry(
                "broken-lama-onnx",
                "Broken LaMa",
                ModelFeature::EraseObject,
                "Apache-2.0",
                &corrupt_bytes,
                true,
            ),
            corrupt_bytes,
        )],
    );
    let graph_runtime = OrtRuntimeCore::with_factory(
        graph_store,
        graph_manager,
        OrtRuntimeConfig::default(),
        GraphErrorFactory,
    );
    for ep in [
        ExecutionProvider::DirectMl,
        ExecutionProvider::Auto,
        ExecutionProvider::Cpu,
    ] {
        let err = graph_runtime
            .run_session_with_provider("broken-lama-onnx", ep, |_| Ok(()))
            .expect_err("incompatible ONNX graph must return ErrValidation");
        assert!(
            matches!(err, AppError::ErrValidation(_)),
            "expected ErrValidation for {ep:?}, got {err:?}"
        );
    }
    assert!(!graph_runtime.is_directml_degraded());

    // 2. Conservative mask downscaling preserves thin 2px strokes shrunk from 1024x1024 -> 512x512.
    let mut thin_mask = GrayImage::from_pixel(1024, 1024, Luma([0]));
    for x in 200..824 {
        thin_mask.put_pixel(x, 512, Luma([255]));
        thin_mask.put_pixel(x, 513, Luma([255]));
    }
    let shrunk = resize_binary_mask_conservative(&thin_mask, 512, 512);
    let white_count = shrunk.as_raw().iter().filter(|&&p| p == 255).count();
    assert!(
        white_count >= 300,
        "conservative downscale must keep thin 2px stroke intact, got {white_count} white px"
    );
    assert!(shrunk.as_raw().iter().all(|&p| p == 0 || p == 255));

    // 3. EXIF-rotated (Orientation=6, 90 deg CW) JPEG -> PreviewCache::get_image_info ->
    //    matching 1:1 Base64 PNG alpha mask -> enqueue_inpaint_job completes with exact portrait output.
    let (store, manager) = setup_multi_model_env(
        &temp.path.join("exif-flow"),
        ExecutionProvider::Cpu,
        PerformanceProfile::Balanced,
        vec![(
            manifest_entry(
                "lama-onnx",
                "LaMa ONNX",
                ModelFeature::EraseObject,
                "Apache-2.0",
                &lama_bytes,
                true,
            ),
            lama_bytes,
        )],
    );
    let runtime = OrtRuntime::new(store.clone(), manager.clone());

    let exif_rotate_90: Vec<u8> = vec![
        b'I', b'I', 0x2A, 0x00, // Little-endian TIFF
        0x08, 0x00, 0x00, 0x00, // IFD0 offset = 8
        0x01, 0x00, // 1 entry
        0x12, 0x01, // Orientation tag (0x0112)
        0x03, 0x00, // SHORT
        0x01, 0x00, 0x00, 0x00, // count = 1
        0x06, 0x00, 0x00, 0x00, // value = 6 (Rotate 90 CW)
        0x00, 0x00, 0x00, 0x00, // next IFD = 0
    ];
    let mut raw_landscape = RgbImage::from_pixel(64, 32, Rgb([45, 75, 115]));
    for y in 10..22 {
        for x in 24..40 {
            raw_landscape.put_pixel(x, y, Rgb([230, 40, 40]));
        }
    }
    let jpeg_bytes = encode_jpeg_mozjpeg(
        &DynamicImage::ImageRgb8(raw_landscape),
        95,
        Default::default(),
        false,
        &ExtractedMetadata {
            exif: Some(exif_rotate_90),
            icc_profile: None,
        },
    )
    .expect("encode exif-rotated jpeg");
    let exif_path = temp.path.join("exif_portrait.jpg");
    fs::write(&exif_path, jpeg_bytes).expect("write exif jpeg");

    let preview_cache = PreviewCache::with_max_dimension(temp.path.join("previews"), 256);
    let info = preview_cache
        .get_image_info(&exif_path)
        .expect("inspect exif jpeg");
    assert_eq!(
        (info.width, info.height),
        (32, 64),
        "EXIF Orientation=6 must normalize 64x32 raw JPEG to 32x64 portrait"
    );

    // Build 1:1 binary mask matching post-EXIF (32x64) coordinates and run via JobQueue.
    let mut oriented_mask = GrayImage::from_pixel(info.width, info.height, Luma([0]));
    for y in 24..40 {
        for x in 10..22 {
            oriented_mask.put_pixel(x, y, Luma([255]));
        }
    }
    let mask_data_url = encode_alpha_mask_png_data_url(&oriented_mask);
    let out_dir = temp.path.join("exif_out");
    fs::create_dir_all(&out_dir).expect("create exif_out");

    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());
    let job_options = EraseJobOptions {
        erase: EraseOptions {
            model_id: Some("lama-onnx".to_string()),
            output_format: EraseOutputFormat::Png,
            mask_dilate_px: 2,
            mask_feather_px: 2,
            ..EraseOptions::default()
        },
        mask_path: None,
        mask_png_base64: Some(mask_data_url),
    };

    let handle = enqueue_inpaint_job(
        &queue,
        &store,
        &manager,
        &runtime,
        JobPayload {
            inputs: vec![exif_path.to_string_lossy().into_owned()],
            output_dir: Some(out_dir.to_string_lossy().into_owned()),
            options: options_to_map(&job_options),
        },
        emitter.clone(),
    )
    .expect("enqueue EXIF-aligned inpaint job");

    let completed =
        wait_for_terminal_event(&emitter, &handle.job_id, Duration::from_secs(30)).await;
    assert_eq!(completed.status, JobStatus::Completed);
    let result_obj = completed.result.expect("inpaint result object");
    let out_path = PathBuf::from(
        result_obj
            .get("output_path")
            .and_then(Value::as_str)
            .expect("output_path string"),
    );
    assert!(out_path.is_file());
    let out_img = image::open(&out_path)
        .expect("open inpainted output")
        .to_rgb8();
    assert_eq!((out_img.width(), out_img.height()), (32, 64));
    // Untouched corner pixels must remain identical to the oriented source JPEG.
    let oriented_src = image::open(&info.preview_path)
        .expect("open oriented preview")
        .to_rgb8();
    assert_eq!(out_img.get_pixel(0, 0), oriented_src.get_pixel(0, 0));
    assert_eq!(out_img.get_pixel(31, 63), oriented_src.get_pixel(31, 63));
    assert_no_tmp_files(&out_dir);
}

fn resolve_live_m3_model_dir() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("M3_BENCH_MODEL_DIR") {
        let p = PathBuf::from(custom);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let app_root = PathBuf::from(appdata).join("com.museum-image-generator");
        let settings_path = app_root.join("settings.json");
        if let Ok(raw) = fs::read_to_string(&settings_path)
            && let Ok(val) = serde_json::from_str::<Value>(&raw)
            && let Some(dir) = val.get("model_storage_dir").and_then(Value::as_str)
        {
            let p = PathBuf::from(dir);
            if p.is_dir() {
                return Some(p);
            }
        }
        let default_dir = app_root.join("models");
        if default_dir.is_dir() {
            return Some(default_dir);
        }
    }
    None
}

/// Area 4b (`M3-QA-01`): Opt-in live real-model M3 KPI benchmark against `hardware-and-budgets.md`.
#[tokio::test]
#[ignore = "Live real-model M3 KPI benchmark; run with --release --test m3_qa_suite -- --ignored --nocapture"]
async fn qa_live_m3_upscale_and_erase_kpi_benchmark() {
    let model_dir = resolve_live_m3_model_dir().expect(
        "Set M3_BENCH_MODEL_DIR or install M3 ONNX models in %APPDATA%\\com.museum-image-generator\\models",
    );

    let temp = TempDirGuard::new("live-kpi");
    let store = ConfigStore::with_defaults(temp.path.join("settings.json"));
    store
        .update(PartialAppSettings {
            model_storage_dir: Some(Some(model_dir.to_string_lossy().to_string())),
            execution_provider: Some(ExecutionProvider::Cpu),
            performance_profile: Some(PerformanceProfile::Balanced),
            ..Default::default()
        })
        .expect("configure live kpi settings");

    let manager = ModelManager::new(store.clone(), model_dir.clone(), Arc::new(NoopModelEmitter));
    let cancel = CancellationToken::new();

    // 1. Upscale 2x (512px -> 1024px) across installed curated upscale models:
    //    target < 5.0s CPU / < 1.5s DirectML (`hardware-and-budgets.md`).
    let up_input = temp.path.join("bench_512.png");
    build_smooth_rgba_gradient(512, 512)
        .save_with_format(&up_input, ImageFormat::Png)
        .expect("save 512px bench input");
    for model_id in [
        REALESR_GENERAL_X4V3_MODEL_ID,
        "realesrgan-onnx",
        "realplksr-x2",
        "realplksr-x4",
    ] {
        let upscale_weight = model_dir.join(format!("{model_id}.onnx"));
        if !upscale_weight.is_file() {
            println!(
                "[M3-QA-01] Skipping live Upscale KPI for {model_id}: {} not found",
                upscale_weight.display()
            );
            continue;
        }
        let up_opts = UpscaleOptions {
            model_id: Some(model_id.to_string()),
            scale: UpscaleScale::X2,
            output_format: UpscaleOutputFormat::Png,
            ..UpscaleOptions::default()
        };

        for ep in [ExecutionProvider::Cpu, ExecutionProvider::DirectMl] {
            store
                .update(PartialAppSettings {
                    execution_provider: Some(ep),
                    ..Default::default()
                })
                .expect("set ep");
            let rt = OrtRuntime::new(store.clone(), manager.clone());
            let ctx = UpscaleContext {
                config_store: &store,
                model_manager: &manager,
                ort_runtime: &rt,
            };
            let t_warm = Instant::now();
            let warm = upscale_to_memory_with_progress(&up_input, &up_opts, &ctx, &cancel, |_| {})
                .expect("upscale warmup");
            let t_steady = Instant::now();
            let steady =
                upscale_to_memory_with_progress(&up_input, &up_opts, &ctx, &cancel, |_| {})
                    .expect("upscale steady");
            println!(
                "[M3-QA-01] Upscale 2x (512->1024, {model_id}, req={ep:?}, active={:?}, fallback={}): warmup={:.2}s steady={:.2}s (target <5.0s CPU / <1.5s DirectML)",
                steady.active_provider,
                steady.fallback_to_cpu,
                t_warm.elapsed().as_secs_f64(),
                t_steady.elapsed().as_secs_f64()
            );
            assert_eq!((warm.output_width, warm.output_height), (1024, 1024));
        }
    }

    // 2. Inpaint (1024x1024, lama-onnx / lama-manga-onnx / migan): target < 2.5s CPU / < 0.8s DirectML.
    let erase_input = temp.path.join("bench_1024.png");
    RgbImage::from_pixel(1024, 1024, Rgb([96, 118, 138]))
        .save_with_format(&erase_input, ImageFormat::Png)
        .expect("save 1024px bench input");
    let mut bench_mask_img = GrayImage::from_pixel(1024, 1024, Luma([0]));
    for y in 448..576 {
        for x in 448..576 {
            bench_mask_img.put_pixel(x, y, Luma([255]));
        }
    }
    let bench_mask = EraseMask::from_gray_image(&bench_mask_img).expect("build bench mask");

    for model_id in ["lama-onnx", "lama-manga-onnx", MIGAN_MODEL_ID] {
        let weight = model_dir.join(format!("{model_id}.onnx"));
        if !weight.is_file() {
            println!(
                "[M3-QA-01] Skipping live Inpaint KPI for {model_id}: {} not found",
                weight.display()
            );
            continue;
        }
        let erase_opts = EraseOptions {
            model_id: Some(model_id.to_string()),
            output_format: EraseOutputFormat::Png,
            ..EraseOptions::default()
        };
        for ep in [ExecutionProvider::Cpu, ExecutionProvider::DirectMl] {
            store
                .update(PartialAppSettings {
                    execution_provider: Some(ep),
                    ..Default::default()
                })
                .expect("set ep");
            let rt = OrtRuntime::new(store.clone(), manager.clone());
            let ctx = EraseContext {
                config_store: &store,
                model_manager: &manager,
                ort_runtime: &rt,
            };
            let t_warm = Instant::now();
            let _ = erase_image_to_memory(&erase_input, &bench_mask, &erase_opts, &ctx, &cancel)
                .expect("inpaint warmup");
            let t_steady = Instant::now();
            let steady =
                erase_image_to_memory(&erase_input, &bench_mask, &erase_opts, &ctx, &cancel)
                    .expect("inpaint steady");
            println!(
                "[M3-QA-01] Inpaint (1024x1024, {model_id}, req={ep:?}, active={:?}, fallback={}, warnings={:?}): warmup={:.2}s steady={:.2}s (target <2.5s CPU / <0.8s DirectML)",
                steady.active_provider,
                steady.fallback_to_cpu,
                steady.warnings,
                t_warm.elapsed().as_secs_f64(),
                t_steady.elapsed().as_secs_f64()
            );
        }
    }
}
