use image::{DynamicImage, GenericImageView, ImageFormat, Rgb, RgbImage};
use museum_image_generator_lib::features::upscale::dto::{
    DEFAULT_TILE_PAD, MAX_PNG_OPTIMIZATION_LEVEL, MAX_TILE_PAD, MAX_TILE_SIZE, MAX_UPSCALE_QUALITY,
    MIN_TILE_SIZE, MIN_UPSCALE_QUALITY, NATIVE_UPSCALE_FACTOR, REALESR_GENERAL_X4V3_MODEL_ID,
    REALESRGAN_X4PLUS_ANIME_6B_MODEL_ID, REALESRGAN_X4PLUS_MODEL_ID, UpscaleModelProfile,
    UpscaleOptions, UpscaleOutputFormat, UpscaleScale, UpscaleWarning,
};
use museum_image_generator_lib::features::upscale::pipeline::{
    UpscaleModelSpec, compute_padded_window_dims, compute_static_sub_tile,
    postprocess_rgb_tile_tensor, preprocess_rgb_tile_to_nchw_f32,
};
use museum_image_generator_lib::features::upscale::service::{
    SuperResolutionSession, resolve_upscale_model, upscale_dynamic_image, upscale_image,
};
use museum_image_generator_lib::features::upscale::tiling::{compute_tile_plan, run_tiled_upscale};
use museum_image_generator_lib::model::catalog::{
    ModelDownloadProgressEvent, ModelFeature, ModelFormat, ModelManifest, ModelManifestEntry,
    ModelManifestUpdatedEvent,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::provider::ExecutionProvider;
use museum_image_generator_lib::model::settings::{
    ConflictPolicy, OutputConfig, PartialAppSettings, PerformanceProfile,
};
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    DiskSpaceChecker, ModelDownloadEmitter,
};
use museum_image_generator_lib::services::ort_runtime::{
    ActiveExecutionProvider, OrtInferenceError, OrtRuntime, OrtRuntimeConfig, OrtRuntimeCore,
    OrtSessionFactory,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[test]
fn upscale_model_profile_maps_all_three_real_esrgan_variants() {
    assert_eq!(
        UpscaleModelProfile::from_model_id("realesr-general-x4v3"),
        UpscaleModelProfile::GeneralX4v3
    );
    assert_eq!(
        UpscaleModelProfile::from_model_id("RealESRGAN_x4plus"),
        UpscaleModelProfile::X4Plus
    );
    assert_eq!(
        UpscaleModelProfile::from_model_id("realesrgan-x4plus"),
        UpscaleModelProfile::X4Plus
    );
    assert_eq!(
        UpscaleModelProfile::from_model_id("RealESRGAN_x4plus_anime_6B"),
        UpscaleModelProfile::X4PlusAnime6B
    );
    assert_eq!(
        UpscaleModelProfile::from_model_id("x4plus_anime"),
        UpscaleModelProfile::X4PlusAnime6B
    );

    assert_eq!(
        UpscaleModelProfile::GeneralX4v3.default_model_id(),
        REALESR_GENERAL_X4V3_MODEL_ID
    );
    assert_eq!(
        UpscaleModelProfile::X4Plus.default_model_id(),
        REALESRGAN_X4PLUS_MODEL_ID
    );
    assert_eq!(
        UpscaleModelProfile::X4PlusAnime6B.default_model_id(),
        REALESRGAN_X4PLUS_ANIME_6B_MODEL_ID
    );
    assert_eq!(
        UpscaleModelProfile::GeneralX4v3.native_scale(),
        NATIVE_UPSCALE_FACTOR
    );
    assert_eq!(UpscaleOutputFormat::Png.extension(), "png");
    assert_eq!(UpscaleOutputFormat::Webp.extension(), "webp");
    assert_eq!(UpscaleOutputFormat::Jpeg.extension(), "jpg");
}

#[test]
fn upscale_options_validate_rejects_invalid_tile_quality_and_suffix() {
    let default_opts = UpscaleOptions::default();
    assert_eq!(default_opts.tile_pad, DEFAULT_TILE_PAD);
    assert!(default_opts.validate().is_ok());

    let cases = [
        UpscaleOptions {
            tile_size: Some(MIN_TILE_SIZE - 1),
            ..Default::default()
        },
        UpscaleOptions {
            tile_size: Some(MAX_TILE_SIZE + 1),
            ..Default::default()
        },
        UpscaleOptions {
            tile_size: Some(64),
            tile_pad: 32,
            ..Default::default()
        },
        UpscaleOptions {
            tile_pad: MAX_TILE_PAD + 1,
            ..Default::default()
        },
        UpscaleOptions {
            quality: MIN_UPSCALE_QUALITY - 1,
            ..Default::default()
        },
        UpscaleOptions {
            quality: MAX_UPSCALE_QUALITY + 1,
            ..Default::default()
        },
        UpscaleOptions {
            png_optimization_level: Some(MAX_PNG_OPTIMIZATION_LEVEL + 1),
            ..Default::default()
        },
        UpscaleOptions {
            model_id: Some("   ".to_string()),
            ..Default::default()
        },
        UpscaleOptions {
            suffix_pattern: Some("../bad".to_string()),
            ..Default::default()
        },
    ];

    for opts in cases {
        assert!(
            matches!(opts.validate(), Err(AppError::ErrValidation(_))),
            "expected ErrValidation for {opts:?}"
        );
    }
}

#[test]
fn preprocess_and_postprocess_rgb_tile_round_trips_nchw_zero_to_one() {
    let spec = UpscaleModelSpec::for_profile(UpscaleModelProfile::GeneralX4v3);
    assert_eq!(spec.native_scale, 4);

    let mut tile = RgbImage::new(3, 2);
    let pixels = [
        Rgb([0, 64, 255]),
        Rgb([128, 0, 128]),
        Rgb([255, 255, 0]),
        Rgb([10, 20, 30]),
        Rgb([100, 150, 200]),
        Rgb([250, 125, 5]),
    ];
    for (idx, px) in pixels.iter().enumerate() {
        tile.put_pixel((idx % 3) as u32, (idx / 3) as u32, *px);
    }

    let tensor = preprocess_rgb_tile_to_nchw_f32(&tile).expect("preprocess tile");
    assert_eq!(tensor.len(), 3 * 2 * 3);
    assert!((tensor[0] - 0.0).abs() < 1e-6);
    assert!((tensor[2] - 1.0).abs() < 1e-6);
    assert!((tensor[6] - (64.0 / 255.0)).abs() < 1e-6);
    assert!((tensor[12] - 1.0).abs() < 1e-6);

    let round_tripped =
        postprocess_rgb_tile_tensor(&[1, 3, 2, 3], &tensor, 3, 2).expect("postprocess tile");
    assert_eq!(round_tripped, tile);
}

#[test]
fn postprocess_rgb_tile_tensor_clamps_non_finite_and_rejects_bad_shapes() {
    let raw = vec![
        f32::NAN,
        f32::NEG_INFINITY,
        f32::INFINITY,
        1.5,
        -0.5,
        0.5,
        0.0,
        1.0,
        0.25,
        0.75,
        2.0,
        -2.0,
    ];
    let img = postprocess_rgb_tile_tensor(&[1, 3, 2, 2], &raw, 2, 2).expect("clamp non-finite");
    assert_eq!(*img.get_pixel(0, 0), Rgb([0, 0, 64]));
    assert_eq!(*img.get_pixel(1, 0), Rgb([0, 128, 191]));
    assert_eq!(*img.get_pixel(0, 1), Rgb([255, 0, 255]));
    assert_eq!(*img.get_pixel(1, 1), Rgb([255, 255, 0]));

    assert!(matches!(
        postprocess_rgb_tile_tensor(&[1, 1, 2, 2], &[0.0; 4], 2, 2),
        Err(AppError::ErrImageDecode(_))
    ));
    assert!(matches!(
        postprocess_rgb_tile_tensor(&[1, 3, 4, 4], &[0.0; 48], 2, 2),
        Err(AppError::ErrImageDecode(_))
    ));
    assert!(matches!(
        postprocess_rgb_tile_tensor(&[1, 3, 2, 2], &[0.0; 6], 2, 2),
        Err(AppError::ErrImageDecode(_))
    ));
}

fn nearest_upscale_4x(tile: &RgbImage) -> RgbImage {
    let (w, h) = tile.dimensions();
    let mut out = RgbImage::new(w * 4, h * 4);
    for y in 0..h {
        for x in 0..w {
            let px = *tile.get_pixel(x, y);
            for dy in 0..4 {
                for dx in 0..4 {
                    out.put_pixel(x * 4 + dx, y * 4 + dy, px);
                }
            }
        }
    }
    out
}

#[test]
fn compute_tile_plan_handles_small_and_non_divisible_dimensions() {
    let tiny = compute_tile_plan(1, 1, 64, 16, 4).expect("1x1 plan");
    assert_eq!(tiny.tiles.len(), 1);
    assert_eq!((tiny.output_width, tiny.output_height), (4, 4));
    assert_eq!((tiny.tiles[0].in_w, tiny.tiles[0].in_h), (1, 1));

    let small = compute_tile_plan(17, 31, 64, 16, 4).expect("17x31 plan");
    assert_eq!(small.tiles.len(), 1);
    assert_eq!((small.output_width, small.output_height), (68, 124));

    let plan = compute_tile_plan(300, 199, 128, 16, 4).expect("300x199 plan");
    assert_eq!((plan.cols, plan.rows), (3, 2));
    assert_eq!(plan.tiles.len(), 6);
    assert_eq!((plan.output_width, plan.output_height), (1200, 796));
    for tile in &plan.tiles {
        assert!(tile.in_w > 0 && tile.in_h > 0);
        assert!(tile.in_x + tile.in_w <= 300);
        assert!(tile.in_y + tile.in_h <= 199);
    }
}

#[test]
fn tiled_upscale_exact_reconstruction_on_constant_and_gradient_images() {
    let mut src = RgbImage::new(160, 140);
    for y in 0..src.height() {
        for x in 0..src.width() {
            src.put_pixel(x, y, Rgb([(x % 256) as u8, (y % 256) as u8, 120]));
        }
    }

    let expected = nearest_upscale_4x(&src);
    let (actual, tile_count) = run_tiled_upscale(&src, 64, 16, 4, |_spec, tile| {
        Ok::<RgbImage, AppError>(nearest_upscale_4x(tile))
    })
    .expect("tiled upscale gradient");

    assert_eq!(tile_count, 9);
    assert_eq!(actual.dimensions(), expected.dimensions());
    let max_diff = actual
        .as_raw()
        .iter()
        .zip(expected.as_raw().iter())
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    assert_eq!(
        max_diff, 0,
        "exact tiled reconstruction must have zero drift"
    );
}

#[test]
fn tiled_upscale_eliminates_hard_seams_under_per_tile_brightness_shift_and_border_artifacts() {
    let src = RgbImage::from_pixel(160, 140, Rgb([100, 100, 100]));
    let discard_out = (16 / 2) * 4; // 32 output px discarded on interior edges

    let (actual, tile_count) = run_tiled_upscale(&src, 64, 16, 4, |spec, tile| {
        let mut out = nearest_upscale_4x(tile);
        let bias: u8 = if (spec.row + spec.col) % 2 == 1 {
            16
        } else {
            0
        };
        for px in out.pixels_mut() {
            px.0[0] = px.0[0].saturating_add(bias);
            px.0[1] = px.0[1].saturating_add(bias);
            px.0[2] = px.0[2].saturating_add(bias);
        }

        // Corrupt the outer discarded interior border with bright 255 artifacts.
        let (ow, oh) = out.dimensions();
        for y in 0..oh {
            for x in 0..ow {
                let on_bad_left = !spec.touches_left && x < discard_out;
                let on_bad_right = !spec.touches_right && x >= ow.saturating_sub(discard_out);
                let on_bad_top = !spec.touches_top && y < discard_out;
                let on_bad_bottom = !spec.touches_bottom && y >= oh.saturating_sub(discard_out);
                if on_bad_left || on_bad_right || on_bad_top || on_bad_bottom {
                    out.put_pixel(x, y, Rgb([255, 0, 255]));
                }
            }
        }
        Ok::<RgbImage, AppError>(out)
    })
    .expect("tiled upscale with drift and border artifacts");

    assert_eq!(tile_count, 9);
    // Zero magenta border artifact leakage anywhere in the output.
    for px in actual.pixels() {
        assert!(
            (100..=116).contains(&px.0[0])
                && (100..=116).contains(&px.0[1])
                && (100..=116).contains(&px.0[2]),
            "unexpected pixel {px:?} leaked from discarded border"
        );
    }

    // Smooth monotonic transition across horizontal and vertical tile seams (no hard jump).
    for y in 0..actual.height() {
        for x in 1..actual.width() {
            let step = actual.get_pixel(x, y).0[0].abs_diff(actual.get_pixel(x - 1, y).0[0]);
            assert!(step <= 2, "hard horizontal seam step {step} at ({x}, {y})");
        }
    }
    for y in 1..actual.height() {
        for x in 0..actual.width() {
            let step = actual.get_pixel(x, y).0[0].abs_diff(actual.get_pixel(x, y - 1).0[0]);
            assert!(step <= 2, "hard vertical seam step {step} at ({x}, {y})");
        }
    }
}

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

enum OnnxDim<'a> {
    Value(u64),
    Param(&'a str),
}

fn encode_value_info(name: &str, dims: &[OnnxDim<'_>]) -> Vec<u8> {
    let mut shape = Vec::new();
    for dim in dims {
        let mut dim_proto = Vec::new();
        match dim {
            OnnxDim::Value(v) => push_varint_field(&mut dim_proto, 1, *v),
            OnnxDim::Param(p) => push_len_delimited(&mut dim_proto, 2, p.as_bytes()),
        }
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

fn encode_string_attr(name: &str, value: &str) -> Vec<u8> {
    let mut attr = Vec::new();
    push_len_delimited(&mut attr, 1, name.as_bytes());
    push_len_delimited(&mut attr, 4, value.as_bytes()); // s = field 4
    push_varint_field(&mut attr, 20, 3); // AttributeType::STRING = 3
    attr
}

fn encode_float_initializer(name: &str, dims: &[u64], values: &[f32]) -> Vec<u8> {
    let mut tensor = Vec::new();
    for &d in dims {
        push_varint_field(&mut tensor, 1, d); // dims = field 1
    }
    push_varint_field(&mut tensor, 2, 1); // data_type = FLOAT (1)
    let mut raw = Vec::with_capacity(values.len() * 4);
    for &v in values {
        raw.extend_from_slice(&v.to_le_bytes());
    }
    push_len_delimited(&mut tensor, 8, name.as_bytes()); // name = field 8
    push_len_delimited(&mut tensor, 9, &raw); // raw_data = field 9
    tensor
}

/// Builds a valid ONNX IR v7 / Opset 11 dynamic 4x super-resolution graph using `Resize(nearest)`.
fn build_upscale_4x_onnx_bytes() -> Vec<u8> {
    build_upscale_4x_onnx_bytes_with_dims(None)
}

fn build_upscale_4x_onnx_bytes_with_dims(static_hw: Option<(u64, u64)>) -> Vec<u8> {
    let mut resize_node = Vec::new();
    push_len_delimited(&mut resize_node, 1, b"input");
    push_len_delimited(&mut resize_node, 1, b"roi");
    push_len_delimited(&mut resize_node, 1, b"scales");
    push_len_delimited(&mut resize_node, 2, b"output");
    push_len_delimited(&mut resize_node, 4, b"Resize");
    push_len_delimited(&mut resize_node, 5, &encode_string_attr("mode", "nearest"));

    let roi_init = encode_float_initializer("roi", &[0], &[]);
    let scales_init = encode_float_initializer("scales", &[4], &[1.0, 1.0, 4.0, 4.0]);
    let (in_h, in_w, out_h, out_w) = match static_hw {
        Some((h, w)) => (
            OnnxDim::Value(h),
            OnnxDim::Value(w),
            OnnxDim::Value(h * 4),
            OnnxDim::Value(w * 4),
        ),
        None => (
            OnnxDim::Param("H"),
            OnnxDim::Param("W"),
            OnnxDim::Param("OH"),
            OnnxDim::Param("OW"),
        ),
    };
    let input = encode_value_info("input", &[OnnxDim::Value(1), OnnxDim::Value(3), in_h, in_w]);
    let output = encode_value_info(
        "output",
        &[OnnxDim::Value(1), OnnxDim::Value(3), out_h, out_w],
    );

    let mut graph = Vec::new();
    push_len_delimited(&mut graph, 1, &resize_node);
    push_len_delimited(&mut graph, 2, b"upscale_4x_test_graph");
    push_len_delimited(&mut graph, 5, &roi_init);
    push_len_delimited(&mut graph, 5, &scales_init); // initializer = field 5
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

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn upscale_manifest_entry(id: &str, name: &str, bytes: &[u8], default: bool) -> ModelManifestEntry {
    ModelManifestEntry {
        id: id.to_string(),
        name: name.to_string(),
        feature: ModelFeature::Upscale,
        version: "1.0.0".to_string(),
        format: ModelFormat::Onnx,
        url: format!("https://example.invalid/{id}.onnx"),
        sha256: sha256_hex(bytes),
        size_bytes: bytes.len() as u64,
        license: "BSD-3-Clause".to_string(),
        default,
        min_ram_mb: 2048,
        companions: Vec::new(),
    }
}

fn setup_test_env(
    root: &Path,
    provider: ExecutionProvider,
    model_id: &str,
    onnx_bytes: &[u8],
) -> (ConfigStore, ModelManager) {
    let config_dir = root.join("config");
    let data_dir = root.join("data");
    let models_dir = data_dir.join("models");
    fs::create_dir_all(&models_dir).expect("create models dir");

    let config_store = ConfigStore::with_defaults(config_dir.join("settings.json"));
    config_store
        .update(PartialAppSettings {
            execution_provider: Some(provider),
            model_storage_dir: Some(Some(models_dir.to_string_lossy().to_string())),
            ..Default::default()
        })
        .expect("update settings");

    let manifest = ModelManifest {
        manifest_version: 2,
        updated_at: "2026-12-28T00:00:00Z".to_string(),
        models: vec![upscale_manifest_entry(model_id, model_id, onnx_bytes, true)],
    };

    fs::write(models_dir.join(format!("{model_id}.onnx")), onnx_bytes).expect("write model");

    let model_manager = ModelManager::with_dependencies(
        config_store.clone(),
        models_dir,
        Some(manifest),
        std::sync::Arc::new(UnlimitedDiskChecker),
        std::sync::Arc::new(NoopModelEmitter),
    );

    (config_store, model_manager)
}

#[derive(Clone, Copy)]
enum MockDirectMlMode {
    OomAbove256,
    AlwaysFail,
}

struct MockSrSession {
    provider: ActiveExecutionProvider,
    dml_mode: MockDirectMlMode,
}

impl SuperResolutionSession for MockSrSession {
    fn run_tile(
        &mut self,
        tile: &RgbImage,
        _spec: &UpscaleModelSpec,
    ) -> Result<RgbImage, OrtInferenceError> {
        if self.provider == ActiveExecutionProvider::DirectMl {
            match self.dml_mode {
                MockDirectMlMode::OomAbove256 => {
                    // 256px tile + 2*16px pad = 288px max crop; reject larger (e.g. 300px/512px) tiles.
                    if tile.width() > 288 || tile.height() > 288 {
                        return Err(OrtInferenceError::Execution(
                            "DirectML VRAM exhausted for tile".to_string(),
                        ));
                    }
                }
                MockDirectMlMode::AlwaysFail => {
                    return Err(OrtInferenceError::Execution(
                        "DirectML device removed".to_string(),
                    ));
                }
            }
        }
        Ok(nearest_upscale_4x(tile))
    }
}

struct MockSrFactory {
    dml_mode: MockDirectMlMode,
}

impl OrtSessionFactory for MockSrFactory {
    type Session = MockSrSession;

    fn directml_supported(&self) -> bool {
        true
    }

    fn create_session(
        &self,
        _model_path: &Path,
        provider: ActiveExecutionProvider,
        _config: &OrtRuntimeConfig,
    ) -> Result<Self::Session, String> {
        Ok(MockSrSession {
            provider,
            dml_mode: self.dml_mode,
        })
    }
}

#[test]
fn real_ort_session_upscales_tiled_image_4x_offline() {
    let temp = TempTestDir::new("upscale-real-ort");
    let onnx_bytes = build_upscale_4x_onnx_bytes();
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Cpu,
        REALESR_GENERAL_X4V3_MODEL_ID,
        &onnx_bytes,
    );
    let ort_runtime = OrtRuntime::new(config_store.clone(), model_manager.clone());

    let input_path = temp.path().join("sample.png");
    let output_dir = temp.path().join("out");
    let mut src = RgbImage::new(100, 80);
    for y in 0..80 {
        for x in 0..100 {
            src.put_pixel(x, y, Rgb([(x * 2) as u8, (y * 3) as u8, 180]));
        }
    }
    DynamicImage::ImageRgb8(src)
        .save_with_format(&input_path, ImageFormat::Png)
        .expect("save input png");
    let orig_bytes = fs::read(&input_path).expect("read original");

    let opts = UpscaleOptions {
        tile_size: Some(64),
        tile_pad: 16,
        ..Default::default()
    };

    let item = upscale_image(
        &input_path,
        Some(&output_dir),
        &opts,
        &OutputConfig::default(),
        &config_store,
        &model_manager,
        &ort_runtime,
    )
    .expect("upscale image via real ort");

    assert_eq!((item.source_width, item.source_height), (100, 80));
    assert_eq!((item.output_width, item.output_height), (400, 320));
    assert_eq!(item.tile_count, 4);
    assert_eq!(item.active_provider, ExecutionProvider::Cpu);
    assert!(!item.fallback_to_cpu);

    let out_path = PathBuf::from(item.output_path.expect("output path"));
    assert!(out_path.exists());
    let decoded = image::open(&out_path).expect("decode output png");
    assert_eq!((decoded.width(), decoded.height()), (400, 320));
    assert_eq!(fs::read(&input_path).expect("re-read original"), orig_bytes);
}

#[test]
fn upscale_halves_tile_size_on_vram_oom_before_cpu_fallback() {
    let temp = TempTestDir::new("upscale-oom-halve");
    let fake_onnx = b"mock-onnx-bytes";
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Auto,
        REALESR_GENERAL_X4V3_MODEL_ID,
        fake_onnx,
    );
    let runtime = OrtRuntimeCore::with_factory(
        config_store.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        MockSrFactory {
            dml_mode: MockDirectMlMode::OomAbove256,
        },
    );

    let src = DynamicImage::ImageRgb8(RgbImage::from_pixel(300, 300, Rgb([40, 80, 120])));
    let opts = UpscaleOptions {
        tile_size: None, // defaults to 512 on DirectML
        tile_pad: 16,
        ..Default::default()
    };

    let outcome = upscale_dynamic_image(
        &src,
        REALESR_GENERAL_X4V3_MODEL_ID,
        UpscaleModelProfile::GeneralX4v3,
        &opts,
        &config_store,
        &runtime,
    )
    .expect("upscale should halve tile size and succeed on DirectML");

    assert_eq!(outcome.active_provider, ExecutionProvider::DirectMl);
    assert!(!outcome.fallback_to_cpu);
    assert_eq!(outcome.tile_size_used, 256);
    assert_eq!(outcome.image.dimensions(), (1200, 1200));
    assert!(
        outcome
            .warnings
            .contains(&UpscaleWarning::TileSizeHalvedOnVramOom)
    );
}

#[test]
fn upscale_falls_back_to_cpu_when_directml_fails_even_after_halving() {
    let temp = TempTestDir::new("upscale-dml-fallback");
    let fake_onnx = b"mock-onnx-bytes";
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Auto,
        REALESR_GENERAL_X4V3_MODEL_ID,
        fake_onnx,
    );
    let runtime = OrtRuntimeCore::with_factory(
        config_store.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        MockSrFactory {
            dml_mode: MockDirectMlMode::AlwaysFail,
        },
    );

    let src = DynamicImage::ImageRgb8(RgbImage::from_pixel(300, 260, Rgb([90, 140, 200])));
    let outcome = upscale_dynamic_image(
        &src,
        REALESR_GENERAL_X4V3_MODEL_ID,
        UpscaleModelProfile::GeneralX4v3,
        &UpscaleOptions::default(),
        &config_store,
        &runtime,
    )
    .expect("upscale should fall back to CPU");

    assert_eq!(outcome.active_provider, ExecutionProvider::Cpu);
    assert!(outcome.fallback_to_cpu);
    assert_eq!(outcome.tile_size_used, 256);
    assert_eq!(outcome.image.dimensions(), (1200, 1040));
    assert!(
        outcome
            .warnings
            .contains(&UpscaleWarning::DirectMlFallbackToCpu)
    );
}

#[test]
fn upscale_resolves_x4plus_and_anime_profiles_and_honors_conflict_policy() {
    let temp = TempTestDir::new("upscale-profiles-conflict");
    let onnx_bytes = build_upscale_4x_onnx_bytes();
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Cpu,
        REALESRGAN_X4PLUS_MODEL_ID,
        &onnx_bytes,
    );

    let (id_x4, prof_x4) = resolve_upscale_model(
        &UpscaleOptions {
            model_profile: Some(UpscaleModelProfile::X4Plus),
            ..Default::default()
        },
        &config_store,
        &model_manager,
    )
    .expect("resolve x4plus");
    assert_eq!(id_x4, REALESRGAN_X4PLUS_MODEL_ID);
    assert_eq!(prof_x4, UpscaleModelProfile::X4Plus);

    let (id_anime, prof_anime) = resolve_upscale_model(
        &UpscaleOptions {
            model_profile: Some(UpscaleModelProfile::X4PlusAnime6B),
            ..Default::default()
        },
        &config_store,
        &model_manager,
    )
    .expect("resolve anime");
    assert_eq!(id_anime, REALESRGAN_X4PLUS_ANIME_6B_MODEL_ID);
    assert_eq!(prof_anime, UpscaleModelProfile::X4PlusAnime6B);

    let ort_runtime = OrtRuntime::new(config_store.clone(), model_manager.clone());
    let input_path = temp.path().join("photo.png");
    let output_dir = temp.path().join("out");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(32, 32, Rgb([10, 20, 30])))
        .save_with_format(&input_path, ImageFormat::Png)
        .expect("save photo");

    let opts = UpscaleOptions {
        model_id: Some(REALESRGAN_X4PLUS_MODEL_ID.to_string()),
        conflict_policy: Some(ConflictPolicy::AutoRename),
        ..Default::default()
    };

    let first = upscale_image(
        &input_path,
        Some(&output_dir),
        &opts,
        &OutputConfig::default(),
        &config_store,
        &model_manager,
        &ort_runtime,
    )
    .expect("first upscale");
    let second = upscale_image(
        &input_path,
        Some(&output_dir),
        &opts,
        &OutputConfig::default(),
        &config_store,
        &model_manager,
        &ort_runtime,
    )
    .expect("second upscale auto-rename");

    assert_ne!(first.output_path, second.output_path);
    assert!(
        second
            .output_path
            .as_deref()
            .is_some_and(|p| p.contains("(1)"))
    );
}

#[test]
fn upscale_scale_and_tile_progress_dto_contract() {
    use museum_image_generator_lib::features::upscale::dto::{
        MAX_UPSCALE_OUTPUT_DIMENSION, UpscaleScale, UpscaleTileProgress,
    };

    assert_eq!(MAX_UPSCALE_OUTPUT_DIMENSION, 16_384);

    let defaults = UpscaleOptions::default();
    assert_eq!(defaults.scale, UpscaleScale::X4);

    let cases = [
        (UpscaleScale::X2, 2_u32, "2x", "\"2x\"", "\"2\"", "2"),
        (UpscaleScale::X4, 4_u32, "4x", "\"4x\"", "\"4\"", "4"),
        (UpscaleScale::X6, 6_u32, "6x", "\"6x\"", "\"6\"", "6"),
        (UpscaleScale::X8, 8_u32, "8x", "\"8x\"", "\"8\"", "8"),
        (UpscaleScale::X10, 10_u32, "10x", "\"10x\"", "\"10\"", "10"),
    ];
    for (scale, factor, label, json_str, json_alias, json_int) in cases {
        assert_eq!(scale.factor(), factor);
        assert_eq!(scale.as_str(), label);
        assert_eq!(
            serde_json::from_str::<UpscaleScale>(json_str).expect("parse str"),
            scale
        );
        assert_eq!(
            serde_json::from_str::<UpscaleScale>(json_alias).expect("parse alias"),
            scale
        );
        assert_eq!(
            serde_json::from_str::<UpscaleScale>(json_int).expect("parse int"),
            scale
        );
        assert_eq!(serde_json::to_string(&scale).expect("serialize"), json_str);
    }

    for invalid in ["\"3x\"", "\"5\"", "3", "12", "0"] {
        assert!(
            serde_json::from_str::<UpscaleScale>(invalid).is_err(),
            "invalid scale {invalid} should be rejected"
        );
    }

    let progress = UpscaleTileProgress {
        tile_index: 4,
        tile_total: 16,
        tile_size: 256,
    };
    assert_eq!(progress.label(), "Tile 4/16");
    assert!((progress.fraction() - 0.25).abs() < f32::EPSILON);
}

#[test]
fn resize_rgb_lanczos3_handles_downsample_upscale_and_rejects_zero() {
    use museum_image_generator_lib::features::upscale::pipeline::resize_rgb_lanczos3;

    let src = RgbImage::from_pixel(68, 52, Rgb([42, 128, 210]));
    let down = resize_rgb_lanczos3(&src, 34, 26).expect("2x Lanczos3 downsample");
    assert_eq!(down.dimensions(), (34, 26));
    assert_eq!(*down.get_pixel(17, 13), Rgb([42, 128, 210]));

    let up = resize_rgb_lanczos3(&src, 102, 78).expect("6x Lanczos3 post-upscale");
    assert_eq!(up.dimensions(), (102, 78));
    assert_eq!(*up.get_pixel(51, 39), Rgb([42, 128, 210]));

    let err = resize_rgb_lanczos3(&src, 0, 26).expect_err("zero width rejected");
    assert!(matches!(err, AppError::ErrValidation(_)));
}

#[test]
fn alpha_channel_extract_upscale_and_recombine_preserves_transparency() {
    use image::{Rgba, RgbaImage};
    use museum_image_generator_lib::features::upscale::pipeline::{
        extract_non_opaque_alpha, recombine_rgb_and_alpha, upscale_alpha_lanczos3,
    };

    let rgb_only = DynamicImage::ImageRgb8(RgbImage::from_pixel(8, 8, Rgb([10, 20, 30])));
    assert!(extract_non_opaque_alpha(&rgb_only).is_none());

    let opaque_rgba =
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 8, Rgba([10, 20, 30, 255])));
    assert!(extract_non_opaque_alpha(&opaque_rgba).is_none());

    let mut semi = RgbaImage::from_pixel(8, 8, Rgba([100, 150, 200, 255]));
    for y in 0..8 {
        for x in 0..4 {
            semi.put_pixel(x, y, Rgba([100, 150, 200, 0]));
        }
    }
    let alpha = extract_non_opaque_alpha(&DynamicImage::ImageRgba8(semi))
        .expect("semi-transparent image yields alpha");
    assert_eq!(alpha.dimensions(), (8, 8));

    let upscaled_alpha = upscale_alpha_lanczos3(&alpha, 16, 16).expect("upscale alpha 2x");
    assert_eq!(upscaled_alpha.dimensions(), (16, 16));
    assert_eq!(upscaled_alpha.get_pixel(1, 8).0[0], 0);
    assert_eq!(upscaled_alpha.get_pixel(14, 8).0[0], 255);

    let upscaled_rgb = RgbImage::from_pixel(16, 16, Rgb([100, 150, 200]));
    let combined = recombine_rgb_and_alpha(&upscaled_rgb, &upscaled_alpha).expect("recombine");
    assert_eq!(combined.dimensions(), (16, 16));
    assert_eq!(*combined.get_pixel(1, 8), Rgba([100, 150, 200, 0]));
    assert_eq!(*combined.get_pixel(14, 8), Rgba([100, 150, 200, 255]));

    let mismatch_rgb = RgbImage::from_pixel(12, 16, Rgb([1, 2, 3]));
    assert!(matches!(
        recombine_rgb_and_alpha(&mismatch_rgb, &upscaled_alpha),
        Err(AppError::ErrValidation(_))
    ));
}

#[test]
fn run_tiled_upscale_controlled_emits_monotonic_tile_progress_for_single_and_multi_tile() {
    use museum_image_generator_lib::features::upscale::tiling::run_tiled_upscale_controlled;
    use tokio_util::sync::CancellationToken;

    let token = CancellationToken::new();

    let small = RgbImage::from_pixel(32, 24, Rgb([10, 20, 30]));
    let mut single_labels = Vec::new();
    let (_, single_count) = run_tiled_upscale_controlled(
        &small,
        64,
        8,
        4,
        &token,
        |p| single_labels.push(p.label()),
        |_spec, crop| {
            Ok::<_, AppError>(RgbImage::from_pixel(
                crop.width() * 4,
                crop.height() * 4,
                Rgb([10, 20, 30]),
            ))
        },
    )
    .expect("single-tile upscale");
    assert_eq!(single_count, 1);
    assert_eq!(single_labels, vec!["Tile 1/1"]);

    let multi = RgbImage::from_pixel(100, 100, Rgb([50, 60, 70]));
    let mut multi_labels = Vec::new();
    let (_, multi_count) = run_tiled_upscale_controlled(
        &multi,
        64,
        8,
        4,
        &token,
        |p| multi_labels.push(p.label()),
        |_spec, crop| {
            Ok::<_, AppError>(RgbImage::from_pixel(
                crop.width() * 4,
                crop.height() * 4,
                Rgb([50, 60, 70]),
            ))
        },
    )
    .expect("multi-tile upscale");
    assert_eq!(multi_count, 4);
    assert_eq!(
        multi_labels,
        vec!["Tile 1/4", "Tile 2/4", "Tile 3/4", "Tile 4/4"]
    );
}

#[test]
fn run_tiled_upscale_controlled_stops_before_next_tile_on_cancellation() {
    use museum_image_generator_lib::features::upscale::tiling::run_tiled_upscale_controlled;
    use tokio_util::sync::CancellationToken;

    let src = RgbImage::from_pixel(100, 100, Rgb([80, 90, 100]));

    // Pre-cancelled token runs 0 tiles.
    let pre_cancelled = CancellationToken::new();
    pre_cancelled.cancel();
    let mut pre_calls = 0usize;
    let err = run_tiled_upscale_controlled(
        &src,
        64,
        8,
        4,
        &pre_cancelled,
        |_| {},
        |_spec, crop| {
            pre_calls += 1;
            Ok::<_, AppError>(RgbImage::from_pixel(
                crop.width() * 4,
                crop.height() * 4,
                Rgb([80, 90, 100]),
            ))
        },
    )
    .expect_err("pre-cancelled should fail");
    assert_eq!(err, AppError::ErrCancelled);
    assert_eq!(pre_calls, 0);

    // Mid-run cancel during tile 2 stops immediately before tile 3.
    let token = CancellationToken::new();
    let token_for_infer = token.clone();
    let mut inferred = 0usize;
    let mut emitted = Vec::new();
    let err = run_tiled_upscale_controlled(
        &src,
        64,
        8,
        4,
        &token,
        |p| emitted.push(p.label()),
        |_spec, crop| {
            inferred += 1;
            if inferred == 2 {
                token_for_infer.cancel();
            }
            Ok::<_, AppError>(RgbImage::from_pixel(
                crop.width() * 4,
                crop.height() * 4,
                Rgb([80, 90, 100]),
            ))
        },
    )
    .expect_err("mid-run cancel should fail");
    assert_eq!(err, AppError::ErrCancelled);
    assert_eq!(inferred, 2);
    assert_eq!(emitted, vec!["Tile 1/4"]);
}

#[test]
fn upscale_2x_downsamples_tiled_4x_output_via_lanczos3() {
    use museum_image_generator_lib::features::upscale::dto::UpscaleScale;

    let temp = TempTestDir::new("upscale-2x-lanczos3");
    let onnx_bytes = build_upscale_4x_onnx_bytes();
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Cpu,
        REALESR_GENERAL_X4V3_MODEL_ID,
        &onnx_bytes,
    );
    let ort_runtime = OrtRuntime::new(config_store.clone(), model_manager.clone());

    // Odd dimensions (17x13) -> 4x is 68x52 -> 2x Lanczos3 is exact 34x26.
    let src = DynamicImage::ImageRgb8(RgbImage::from_pixel(17, 13, Rgb([60, 140, 220])));
    let opts = UpscaleOptions {
        scale: UpscaleScale::X2,
        tile_size: Some(64),
        tile_pad: 8,
        ..Default::default()
    };

    let outcome = upscale_dynamic_image(
        &src,
        REALESR_GENERAL_X4V3_MODEL_ID,
        UpscaleModelProfile::GeneralX4v3,
        &opts,
        &config_store,
        &ort_runtime,
    )
    .expect("2x upscale");

    assert_eq!(outcome.scale, UpscaleScale::X2);
    assert!(!outcome.has_alpha);
    assert_eq!((outcome.image.width(), outcome.image.height()), (34, 26));
    assert_eq!(
        *outcome.image.to_rgb8().get_pixel(17, 13),
        Rgb([60, 140, 220])
    );
}

#[test]
fn upscale_rgba_preserves_alpha_channel_for_png_and_webp_at_2x_and_4x() {
    use image::{Rgba, RgbaImage};
    use museum_image_generator_lib::features::upscale::dto::UpscaleScale;

    let temp = TempTestDir::new("upscale-rgba-alpha");
    let onnx_bytes = build_upscale_4x_onnx_bytes();
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Cpu,
        REALESR_GENERAL_X4V3_MODEL_ID,
        &onnx_bytes,
    );
    let ort_runtime = OrtRuntime::new(config_store.clone(), model_manager.clone());

    let input_path = temp.path().join("transparent.png");
    let output_dir = temp.path().join("out");
    let mut src = RgbaImage::from_pixel(20, 16, Rgba([50, 120, 200, 255]));
    for y in 0..16 {
        for x in 0..10 {
            src.put_pixel(x, y, Rgba([50, 120, 200, 0]));
        }
    }
    DynamicImage::ImageRgba8(src)
        .save_with_format(&input_path, ImageFormat::Png)
        .expect("save rgba input");

    // 4x PNG preserves alpha.
    let png_item = upscale_image(
        &input_path,
        Some(&output_dir),
        &UpscaleOptions {
            scale: UpscaleScale::X4,
            output_format: UpscaleOutputFormat::Png,
            suffix_pattern: Some("_4x".to_string()),
            ..Default::default()
        },
        &OutputConfig::default(),
        &config_store,
        &model_manager,
        &ort_runtime,
    )
    .expect("4x rgba png upscale");
    assert!(png_item.has_alpha);
    assert_eq!(png_item.scale, UpscaleScale::X4);
    assert_eq!((png_item.output_width, png_item.output_height), (80, 64));
    let png_decoded = image::open(png_item.output_path.expect("png path")).expect("open png");
    assert!(png_decoded.color().has_alpha());
    let png_rgba = png_decoded.to_rgba8();
    assert_eq!(png_rgba.get_pixel(4, 32).0[3], 0);
    assert_eq!(png_rgba.get_pixel(75, 32).0[3], 255);

    // 2x WebP lossless preserves alpha.
    let webp_item = upscale_image(
        &input_path,
        Some(&output_dir),
        &UpscaleOptions {
            scale: UpscaleScale::X2,
            output_format: UpscaleOutputFormat::Webp,
            lossless: true,
            suffix_pattern: Some("_2x".to_string()),
            ..Default::default()
        },
        &OutputConfig::default(),
        &config_store,
        &model_manager,
        &ort_runtime,
    )
    .expect("2x rgba webp upscale");
    assert!(webp_item.has_alpha);
    assert_eq!(webp_item.scale, UpscaleScale::X2);
    assert_eq!((webp_item.output_width, webp_item.output_height), (40, 32));
    let webp_decoded = image::open(webp_item.output_path.expect("webp path")).expect("open webp");
    assert!(webp_decoded.color().has_alpha());
    let webp_rgba = webp_decoded.to_rgba8();
    assert_eq!(webp_rgba.get_pixel(2, 16).0[3], 0);
    assert_eq!(webp_rgba.get_pixel(37, 16).0[3], 255);

    // JPEG flattens cleanly without error.
    let jpeg_item = upscale_image(
        &input_path,
        Some(&output_dir),
        &UpscaleOptions {
            scale: UpscaleScale::X2,
            output_format: UpscaleOutputFormat::Jpeg,
            suffix_pattern: Some("_2x_jpg".to_string()),
            ..Default::default()
        },
        &OutputConfig::default(),
        &config_store,
        &model_manager,
        &ort_runtime,
    )
    .expect("2x rgba jpeg upscale");
    assert_eq!((jpeg_item.output_width, jpeg_item.output_height), (40, 32));
}

#[test]
fn upscale_service_emits_per_tile_progress_and_cancels_without_cpu_fallback() {
    use museum_image_generator_lib::features::upscale::service::{
        UpscaleContext, upscale_image_with_progress,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio_util::sync::CancellationToken;

    struct CountingCancelSession {
        provider: ActiveExecutionProvider,
        dml_calls: Arc<AtomicUsize>,
        cpu_calls: Arc<AtomicUsize>,
        cancel_after: Option<usize>,
        token: CancellationToken,
    }

    impl SuperResolutionSession for CountingCancelSession {
        fn run_tile(
            &mut self,
            tile: &RgbImage,
            spec: &UpscaleModelSpec,
        ) -> Result<RgbImage, OrtInferenceError> {
            let count = match self.provider {
                ActiveExecutionProvider::DirectMl => {
                    self.dml_calls.fetch_add(1, Ordering::SeqCst) + 1
                }
                ActiveExecutionProvider::Cpu => self.cpu_calls.fetch_add(1, Ordering::SeqCst) + 1,
            };
            if self.cancel_after == Some(count) {
                self.token.cancel();
            }
            Ok(RgbImage::from_pixel(
                tile.width() * spec.native_scale,
                tile.height() * spec.native_scale,
                Rgb([90, 120, 150]),
            ))
        }
    }

    struct CountingCancelFactory {
        dml_calls: Arc<AtomicUsize>,
        cpu_calls: Arc<AtomicUsize>,
        cancel_after: Option<usize>,
        token: CancellationToken,
    }

    impl OrtSessionFactory for CountingCancelFactory {
        type Session = CountingCancelSession;

        fn directml_supported(&self) -> bool {
            true
        }

        fn create_session(
            &self,
            _model_path: &Path,
            provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            Ok(CountingCancelSession {
                provider,
                dml_calls: Arc::clone(&self.dml_calls),
                cpu_calls: Arc::clone(&self.cpu_calls),
                cancel_after: self.cancel_after,
                token: self.token.clone(),
            })
        }
    }

    let temp = TempTestDir::new("upscale-progress-cancel");
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::DirectMl,
        REALESR_GENERAL_X4V3_MODEL_ID,
        b"mock-onnx-bytes",
    );

    let input_path = temp.path().join("grid.png");
    let output_dir = temp.path().join("out");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(100, 100, Rgb([90, 120, 150])))
        .save_with_format(&input_path, ImageFormat::Png)
        .expect("save grid input");

    let opts = UpscaleOptions {
        tile_size: Some(64),
        tile_pad: 8,
        ..Default::default()
    };

    // 1. Uncancelled run emits Tile 1/4 .. Tile 4/4.
    let token_ok = CancellationToken::new();
    let dml_ok = Arc::new(AtomicUsize::new(0));
    let cpu_ok = Arc::new(AtomicUsize::new(0));
    let runtime_ok = OrtRuntimeCore::with_factory(
        config_store.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        CountingCancelFactory {
            dml_calls: Arc::clone(&dml_ok),
            cpu_calls: Arc::clone(&cpu_ok),
            cancel_after: None,
            token: token_ok.clone(),
        },
    );
    let mut labels = Vec::new();
    let ctx_ok = UpscaleContext {
        config_store: &config_store,
        model_manager: &model_manager,
        ort_runtime: &runtime_ok,
    };
    let ok_item = upscale_image_with_progress(
        &input_path,
        Some(&output_dir),
        &opts,
        &OutputConfig::default(),
        &ctx_ok,
        &token_ok,
        |p| labels.push(p.label()),
    )
    .expect("uncancelled tiled upscale");
    assert_eq!(ok_item.tile_count, 4);
    assert_eq!(labels, vec!["Tile 1/4", "Tile 2/4", "Tile 3/4", "Tile 4/4"]);
    assert_eq!(dml_ok.load(Ordering::SeqCst), 4);
    assert_eq!(cpu_ok.load(Ordering::SeqCst), 0);

    // 2. Mid-tile cancel on DirectML returns ErrCancelled immediately without CPU fallback or file write.
    let cancel_out_dir = temp.path().join("out-cancelled");
    let token_cancel = CancellationToken::new();
    let dml_cancel = Arc::new(AtomicUsize::new(0));
    let cpu_cancel = Arc::new(AtomicUsize::new(0));
    let runtime_cancel = OrtRuntimeCore::with_factory(
        config_store.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        CountingCancelFactory {
            dml_calls: Arc::clone(&dml_cancel),
            cpu_calls: Arc::clone(&cpu_cancel),
            cancel_after: Some(2),
            token: token_cancel.clone(),
        },
    );
    let mut cancel_labels = Vec::new();
    let ctx_cancel = UpscaleContext {
        config_store: &config_store,
        model_manager: &model_manager,
        ort_runtime: &runtime_cancel,
    };
    let err = upscale_image_with_progress(
        &input_path,
        Some(&cancel_out_dir),
        &opts,
        &OutputConfig::default(),
        &ctx_cancel,
        &token_cancel,
        |p| cancel_labels.push(p.label()),
    )
    .expect_err("mid-tile cancel must return ErrCancelled");
    assert_eq!(err, AppError::ErrCancelled);
    assert_eq!(dml_cancel.load(Ordering::SeqCst), 2);
    assert_eq!(cpu_cancel.load(Ordering::SeqCst), 0);
    assert_eq!(cancel_labels, vec!["Tile 1/4"]);
    let written_files: Vec<_> = fs::read_dir(&cancel_out_dir)
        .expect("read cancel out dir")
        .collect();
    assert!(written_files.is_empty());

    // 3. Pre-cancelled token runs 0 tiles and writes no file.
    let pre_token = CancellationToken::new();
    pre_token.cancel();
    let dml_pre = Arc::new(AtomicUsize::new(0));
    let cpu_pre = Arc::new(AtomicUsize::new(0));
    let runtime_pre = OrtRuntimeCore::with_factory(
        config_store.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        CountingCancelFactory {
            dml_calls: Arc::clone(&dml_pre),
            cpu_calls: Arc::clone(&cpu_pre),
            cancel_after: None,
            token: pre_token.clone(),
        },
    );
    let ctx_pre = UpscaleContext {
        config_store: &config_store,
        model_manager: &model_manager,
        ort_runtime: &runtime_pre,
    };
    let pre_err = upscale_image_with_progress(
        &input_path,
        Some(&cancel_out_dir),
        &opts,
        &OutputConfig::default(),
        &ctx_pre,
        &pre_token,
        |_| {},
    )
    .expect_err("pre-cancelled must return ErrCancelled");
    assert_eq!(pre_err, AppError::ErrCancelled);
    assert_eq!(dml_pre.load(Ordering::SeqCst), 0);
    assert_eq!(cpu_pre.load(Ordering::SeqCst), 0);
}

#[test]
fn upscale_6x_8x_10x_post_resizes_single_4x_pass_and_preserves_alpha() {
    use image::{Rgba, RgbaImage};
    use museum_image_generator_lib::features::upscale::dto::UpscaleScale;

    let temp = TempTestDir::new("upscale-6x-8x-10x");
    let onnx_bytes = build_upscale_4x_onnx_bytes();
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Cpu,
        REALESR_GENERAL_X4V3_MODEL_ID,
        &onnx_bytes,
    );
    let ort_runtime = OrtRuntime::new(config_store.clone(), model_manager.clone());

    let mut rgba = RgbaImage::from_pixel(15, 11, Rgba([80, 160, 220, 255]));
    for y in 0..11 {
        for x in 0..7 {
            rgba.put_pixel(x, y, Rgba([80, 160, 220, 0]));
        }
    }
    let src = DynamicImage::ImageRgba8(rgba);

    for (scale, expected_w, expected_h) in [
        (UpscaleScale::X6, 90_u32, 66_u32),
        (UpscaleScale::X8, 120_u32, 88_u32),
        (UpscaleScale::X10, 150_u32, 110_u32),
    ] {
        let opts = UpscaleOptions {
            scale,
            tile_size: Some(64),
            tile_pad: 8,
            ..Default::default()
        };
        let outcome = upscale_dynamic_image(
            &src,
            REALESR_GENERAL_X4V3_MODEL_ID,
            UpscaleModelProfile::GeneralX4v3,
            &opts,
            &config_store,
            &ort_runtime,
        )
        .expect("upscale 6x/8x/10x");

        assert_eq!(outcome.scale, scale);
        assert!(outcome.has_alpha);
        assert_eq!(outcome.tile_count, 1);
        assert_eq!(
            (outcome.image.width(), outcome.image.height()),
            (expected_w, expected_h)
        );
        let out_rgba = outcome.image.to_rgba8();
        assert_eq!(out_rgba.get_pixel(2, expected_h / 2).0[3], 0);
        assert_eq!(out_rgba.get_pixel(expected_w - 3, expected_h / 2).0[3], 255);
    }
}

#[test]
fn upscale_rejects_outputs_exceeding_max_dimension_or_webp_cap_before_inference() {
    use museum_image_generator_lib::features::upscale::dto::UpscaleScale;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct PanicIfCalledSession {
        calls: Arc<AtomicUsize>,
    }

    impl SuperResolutionSession for PanicIfCalledSession {
        fn run_tile(
            &mut self,
            tile: &RgbImage,
            spec: &UpscaleModelSpec,
        ) -> Result<RgbImage, OrtInferenceError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(RgbImage::from_pixel(
                tile.width() * spec.native_scale,
                tile.height() * spec.native_scale,
                Rgb([0, 0, 0]),
            ))
        }
    }

    struct CountingFactory {
        calls: Arc<AtomicUsize>,
    }

    impl OrtSessionFactory for CountingFactory {
        type Session = PanicIfCalledSession;

        fn directml_supported(&self) -> bool {
            false
        }

        fn create_session(
            &self,
            _model_path: &Path,
            _provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            Ok(PanicIfCalledSession {
                calls: Arc::clone(&self.calls),
            })
        }
    }

    let temp = TempTestDir::new("upscale-output-cap");
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Cpu,
        REALESR_GENERAL_X4V3_MODEL_ID,
        b"mock-onnx-bytes",
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let runtime = OrtRuntimeCore::with_factory(
        config_store.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        CountingFactory {
            calls: Arc::clone(&calls),
        },
    );

    // 2048 * 10 = 20,480 > 16,384 -> rejected up front for PNG with 0 tiles run.
    let src_over_16k = DynamicImage::ImageRgb8(RgbImage::from_pixel(2048, 16, Rgb([10, 20, 30])));
    let png_err = upscale_dynamic_image(
        &src_over_16k,
        REALESR_GENERAL_X4V3_MODEL_ID,
        UpscaleModelProfile::GeneralX4v3,
        &UpscaleOptions {
            scale: UpscaleScale::X10,
            output_format: UpscaleOutputFormat::Png,
            ..Default::default()
        },
        &config_store,
        &runtime,
    )
    .expect_err("20480px PNG output must be rejected");
    assert!(matches!(png_err, AppError::ErrValidation(_)));
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // 2048 * 8 = 16,384 -> exceeds WebP's 16,383 limit -> rejected up front with 0 tiles run.
    let webp_err = upscale_dynamic_image(
        &src_over_16k,
        REALESR_GENERAL_X4V3_MODEL_ID,
        UpscaleModelProfile::GeneralX4v3,
        &UpscaleOptions {
            scale: UpscaleScale::X8,
            output_format: UpscaleOutputFormat::Webp,
            ..Default::default()
        },
        &config_store,
        &runtime,
    )
    .expect_err("16384px WebP output must be rejected");
    assert!(matches!(webp_err, AppError::ErrValidation(_)));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn upscale_tile_size_adapts_to_performance_profile() {
    let temp = TempTestDir::new("upscale-profile-tiles");
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Cpu,
        REALESR_GENERAL_X4V3_MODEL_ID,
        b"mock-onnx-bytes",
    );
    let runtime = OrtRuntimeCore::with_factory(
        config_store.clone(),
        model_manager,
        OrtRuntimeConfig::default(),
        MockSrFactory {
            dml_mode: MockDirectMlMode::OomAbove256,
        },
    );
    let src = DynamicImage::ImageRgb8(RgbImage::from_pixel(64, 64, Rgb([40, 80, 120])));

    for (profile, expected_cpu_tile) in [
        (PerformanceProfile::Eco, 128_u32),
        (PerformanceProfile::Balanced, 256_u32),
        (PerformanceProfile::Ultra, 384_u32),
    ] {
        config_store
            .update(PartialAppSettings {
                performance_profile: Some(profile),
                ..Default::default()
            })
            .expect("update profile");

        let out = upscale_dynamic_image(
            &src,
            REALESR_GENERAL_X4V3_MODEL_ID,
            UpscaleModelProfile::GeneralX4v3,
            &UpscaleOptions::default(),
            &config_store,
            &runtime,
        )
        .expect("upscale succeeds");
        assert_eq!(out.tile_size_used, expected_cpu_tile);
    }
}

#[test]
fn static_sub_tile_bounds_window_padding_and_native_2x_model_spec() {
    for (sw, sh) in [(128_u32, 128_u32), (192, 192), (256, 256), (512, 512)] {
        let (sub_tile, sub_pad) = compute_static_sub_tile(sw, sh);
        assert!(sub_tile > 0);
        assert!(
            sub_tile + sub_pad * 2 <= sw.min(sh),
            "sub_tile ({sub_tile}) + 2*sub_pad ({sub_pad}) exceeded static edge {}",
            sw.min(sh)
        );
        let plan = compute_tile_plan(640, 480, sub_tile, sub_pad, 4).expect("valid sub-tile plan");
        for t in &plan.tiles {
            assert!(t.in_w <= sw, "crop width {} > static {}", t.in_w, sw);
            assert!(t.in_h <= sh, "crop height {} > static {}", t.in_h, sh);
        }
    }

    assert_eq!(compute_padded_window_dims(276, 276, 8), (280, 280));
    assert_eq!(compute_padded_window_dims(256, 512, 8), (256, 512));
    assert_eq!(compute_padded_window_dims(276, 276, 1), (276, 276));

    let plksr_x2 = UpscaleModelSpec::for_model("realplksr-x2", UpscaleModelProfile::GeneralX4v3);
    assert_eq!(plksr_x2.native_scale, 2);
    assert_eq!(plksr_x2.window_multiple, 1);

    let swinir = UpscaleModelSpec::for_model("swinir-m-x4", UpscaleModelProfile::GeneralX4v3);
    assert_eq!(swinir.native_scale, 4);
    assert_eq!(swinir.window_multiple, 8);
}

#[test]
fn native_2x_model_outputs_2x_directly_and_scales_to_4x_cleanly() {
    struct Mock2xSession;
    impl SuperResolutionSession for Mock2xSession {
        fn run_tile(
            &mut self,
            tile: &RgbImage,
            spec: &UpscaleModelSpec,
        ) -> Result<RgbImage, OrtInferenceError> {
            assert_eq!(spec.native_scale, 2);
            let (w, h) = tile.dimensions();
            Ok(RgbImage::from_pixel(w * 2, h * 2, Rgb([100, 150, 200])))
        }
    }
    struct Mock2xFactory;
    impl OrtSessionFactory for Mock2xFactory {
        type Session = Mock2xSession;
        fn directml_supported(&self) -> bool {
            false
        }
        fn create_session(
            &self,
            _model_path: &Path,
            _provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            Ok(Mock2xSession)
        }
    }

    let temp = TempTestDir::new("upscale-native-2x");
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Cpu,
        "realplksr-x2",
        b"mock-2x-onnx",
    );
    let runtime = OrtRuntimeCore::with_factory(
        config_store.clone(),
        model_manager,
        OrtRuntimeConfig::default(),
        Mock2xFactory,
    );
    let src = DynamicImage::ImageRgb8(RgbImage::from_pixel(32, 24, Rgb([100, 150, 200])));

    let out_2x = upscale_dynamic_image(
        &src,
        "realplksr-x2",
        UpscaleModelProfile::GeneralX4v3,
        &UpscaleOptions {
            scale: UpscaleScale::X2,
            ..Default::default()
        },
        &config_store,
        &runtime,
    )
    .expect("native 2x at 2x");
    assert_eq!(out_2x.image.dimensions(), (64, 48));

    let out_4x = upscale_dynamic_image(
        &src,
        "realplksr-x2",
        UpscaleModelProfile::GeneralX4v3,
        &UpscaleOptions {
            scale: UpscaleScale::X4,
            ..Default::default()
        },
        &config_store,
        &runtime,
    )
    .expect("native 2x scaled to 4x");
    assert_eq!(out_4x.image.dimensions(), (128, 96));
}

#[test]
fn real_ort_static_shape_model_subtiles_without_padding_overflow() {
    let temp = TempTestDir::new("upscale-static-subtile");
    let onnx_bytes = build_upscale_4x_onnx_bytes_with_dims(Some((32, 32)));
    let (config_store, model_manager) = setup_test_env(
        temp.path(),
        ExecutionProvider::Cpu,
        REALESRGAN_X4PLUS_MODEL_ID,
        &onnx_bytes,
    );
    let ort_runtime = OrtRuntime::new(config_store.clone(), model_manager);

    // Input (75x75) exceeds static model dims (32x32) so sub-tiling with padding must stay <= 32x32.
    let src = DynamicImage::ImageRgb8(RgbImage::from_pixel(75, 75, Rgb([120, 60, 210])));
    let out = upscale_dynamic_image(
        &src,
        REALESRGAN_X4PLUS_MODEL_ID,
        UpscaleModelProfile::X4Plus,
        &UpscaleOptions::default(),
        &config_store,
        &ort_runtime,
    )
    .expect("static-shape ONNX upscale should sub-tile cleanly without ErrImageDecode");

    assert_eq!(out.image.dimensions(), (300, 300));
    assert_eq!(out.image.to_rgb8().get_pixel(150, 150).0, [120, 60, 210]);
}
