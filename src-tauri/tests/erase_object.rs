use image::{DynamicImage, GrayImage, Luma, Rgba, RgbaImage};
use museum_image_generator_lib::features::erase_object::dto::{
    DEFAULT_ERASE_MODEL_ID, DEFAULT_ERASE_QUALITY, DEFAULT_MASK_DILATE_PX, DEFAULT_MASK_FEATHER_PX,
    EraseMask, EraseOptions, EraseOutputFormat, InpaintModelProfile, LAMA_MODEL_ID,
    LARGE_MASK_WARNING_RATIO, MAX_MASK_DILATE_PX, MAX_MASK_FEATHER_PX, MAX_PNG_OPTIMIZATION_LEVEL,
    MIGAN_MODEL_ID, MaskRect,
};
use museum_image_generator_lib::model::error::AppError;

#[test]
fn inpaint_model_profile_maps_migan_and_lama_variants() {
    assert_eq!(
        InpaintModelProfile::from_model_id("migan"),
        InpaintModelProfile::MiGan
    );
    assert_eq!(
        InpaintModelProfile::from_model_id("MI-GAN-512"),
        InpaintModelProfile::MiGan
    );
    assert_eq!(
        InpaintModelProfile::from_model_id("lama"),
        InpaintModelProfile::LaMa
    );
    assert_eq!(
        InpaintModelProfile::from_model_id("LaMa-fp32-512"),
        InpaintModelProfile::LaMa
    );
    assert_eq!(
        InpaintModelProfile::from_model_id("custom-inpaint"),
        InpaintModelProfile::MiGan
    );

    assert_eq!(
        InpaintModelProfile::MiGan.default_model_id(),
        MIGAN_MODEL_ID
    );
    assert_eq!(InpaintModelProfile::LaMa.default_model_id(), LAMA_MODEL_ID);
    assert_eq!(DEFAULT_ERASE_MODEL_ID, MIGAN_MODEL_ID);
    assert_eq!(InpaintModelProfile::MiGan.license(), "MIT");
    assert_eq!(InpaintModelProfile::LaMa.license(), "Apache-2.0");
    assert_eq!(EraseOutputFormat::Png.extension(), "png");
    assert_eq!(EraseOutputFormat::Webp.extension(), "webp");
    assert_eq!(EraseOutputFormat::Jpeg.extension(), "jpg");
}

#[test]
fn erase_options_validate_checks_bounds_and_suffix() {
    let defaults = EraseOptions::default();
    assert_eq!(defaults.quality, DEFAULT_ERASE_QUALITY);
    assert_eq!(defaults.mask_dilate_px, DEFAULT_MASK_DILATE_PX);
    assert_eq!(defaults.mask_feather_px, DEFAULT_MASK_FEATHER_PX);
    assert!(defaults.validate().is_ok());

    let invalid_cases = [
        EraseOptions {
            quality: 0,
            ..Default::default()
        },
        EraseOptions {
            quality: 101,
            ..Default::default()
        },
        EraseOptions {
            png_optimization_level: Some(MAX_PNG_OPTIMIZATION_LEVEL + 1),
            ..Default::default()
        },
        EraseOptions {
            mask_dilate_px: MAX_MASK_DILATE_PX + 1,
            ..Default::default()
        },
        EraseOptions {
            mask_feather_px: MAX_MASK_FEATHER_PX + 1,
            ..Default::default()
        },
        EraseOptions {
            model_id: Some("   ".to_string()),
            ..Default::default()
        },
        EraseOptions {
            suffix_pattern: Some("bad/slash".to_string()),
            ..Default::default()
        },
    ];

    for opts in invalid_cases {
        assert!(
            matches!(opts.validate(), Err(AppError::ErrValidation(_))),
            "expected ErrValidation for {opts:?}"
        );
    }
}

#[test]
fn erase_mask_thresholds_computes_bbox_coverage_and_rejects_invalid() {
    assert!(matches!(
        EraseMask::from_luma_bytes(0, 10, vec![]),
        Err(AppError::ErrValidation(_))
    ));
    assert!(matches!(
        EraseMask::from_luma_bytes(4, 4, vec![0; 10]),
        Err(AppError::ErrValidation(_))
    ));

    let empty = EraseMask::from_luma_bytes(8, 8, vec![127; 64]).expect("valid mask");
    assert!(empty.is_empty());
    assert_eq!(empty.erased_pixel_count(), 0);
    assert_eq!(empty.coverage_ratio(), 0.0);
    assert_eq!(empty.bounding_box(), None);

    let mut gray = GrayImage::from_pixel(10, 8, Luma([0]));
    for y in 2..5 {
        for x in 3..7 {
            gray.put_pixel(x, y, Luma([200]));
        }
    }
    let mask = EraseMask::from_gray_image(&gray).expect("from_gray_image");
    assert!(!mask.is_empty());
    assert_eq!(mask.erased_pixel_count(), 12);
    assert!((mask.coverage_ratio() - (12.0 / 80.0)).abs() < 1e-6);
    assert_eq!(
        mask.bounding_box(),
        Some(MaskRect {
            x: 3,
            y: 2,
            width: 4,
            height: 3,
        })
    );
    assert!(mask.pixels().iter().all(|&p| p == 0 || p == 255));

    // RGBA mask with transparent background and opaque painted stroke uses alpha channel.
    let mut rgba = RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 0]));
    for y in 0..3 {
        for x in 0..4 {
            rgba.put_pixel(x, y, Rgba([255, 0, 0, 255]));
        }
    }
    let rgba_mask = EraseMask::from_dynamic_image(&DynamicImage::ImageRgba8(rgba)).expect("rgba");
    assert_eq!(rgba_mask.erased_pixel_count(), 12);
    assert!(rgba_mask.coverage_ratio() > LARGE_MASK_WARNING_RATIO);
}

#[test]
fn compute_crop_context_pads_squares_and_clamps_to_image_bounds() {
    use museum_image_generator_lib::features::erase_object::pipeline::compute_crop_context;

    // Small interior mask on 1000x800 image gets context margin and stays within bounds.
    let bbox = MaskRect {
        x: 450,
        y: 350,
        width: 40,
        height: 20,
    };
    let crop = compute_crop_context(1000, 800, bbox, InpaintModelProfile::MiGan, None)
        .expect("migan interior crop");
    assert!(crop.x <= bbox.x && crop.y <= bbox.y);
    assert!(crop.x + crop.width >= bbox.x + bbox.width);
    assert!(crop.y + crop.height >= bbox.y + bbox.height);
    assert!(crop.x + crop.width <= 1000 && crop.y + crop.height <= 800);
    assert_eq!(crop.width, crop.height);

    // Mask touching top-left corner clamps at (0, 0) without underflow.
    let corner = MaskRect {
        x: 0,
        y: 0,
        width: 30,
        height: 30,
    };
    let corner_crop = compute_crop_context(200, 150, corner, InpaintModelProfile::MiGan, Some(64))
        .expect("corner crop");
    assert_eq!(corner_crop.x, 0);
    assert_eq!(corner_crop.y, 0);
    assert!(corner_crop.width <= 200 && corner_crop.height <= 150);

    // Full-image mask returns exact full image bounds.
    let full = MaskRect {
        x: 0,
        y: 0,
        width: 320,
        height: 240,
    };
    let full_crop =
        compute_crop_context(320, 240, full, InpaintModelProfile::LaMa, None).expect("full crop");
    assert_eq!(full_crop, full);
}

#[test]
fn compute_lama_working_size_handles_static_dynamic_and_oversized() {
    use museum_image_generator_lib::features::erase_object::dto::{
        LAMA_SIZE_MULTIPLE, MAX_LAMA_INFERENCE_DIM,
    };
    use museum_image_generator_lib::features::erase_object::pipeline::{
        LamaWorkingSize, compute_lama_working_size,
    };

    // Static fixed-shape ONNX (e.g. 512x512) resizes directly.
    assert_eq!(
        compute_lama_working_size(300, 200, Some((512, 512))).expect("static"),
        LamaWorkingSize::Resize {
            width: 512,
            height: 512
        }
    );

    // Dynamic ONNX pads to next multiple of 8.
    assert_eq!(
        compute_lama_working_size(100, 75, None).expect("dynamic pad"),
        LamaWorkingSize::PadToMultiple {
            width: 104,
            height: 80
        }
    );

    // Dynamic oversized crop downscales to <= MAX_LAMA_INFERENCE_DIM and multiple of 8.
    let oversized = compute_lama_working_size(3000, 1500, None).expect("oversized");
    match oversized {
        LamaWorkingSize::Resize { width, height } => {
            assert!(width <= MAX_LAMA_INFERENCE_DIM && height <= MAX_LAMA_INFERENCE_DIM);
            assert_eq!(width % LAMA_SIZE_MULTIPLE, 0);
            assert_eq!(height % LAMA_SIZE_MULTIPLE, 0);
        }
        other => panic!("expected Resize for oversized crop, got {other:?}"),
    }
}

#[test]
fn preprocess_and_postprocess_inpaint_tensors_handle_migan_and_lama_ranges() {
    use image::{Rgb, RgbImage};
    use museum_image_generator_lib::features::erase_object::pipeline::{
        ImageValueRange, MaskPolarity, postprocess_rgb_tensor_f32, postprocess_rgb_tensor_u8,
        preprocess_mask_to_nchw_f32, preprocess_migan_4ch_nchw_f32, preprocess_rgb_to_nchw_f32,
        preprocess_rgb_to_nchw_u8,
    };

    let mut rgb = RgbImage::from_pixel(2, 2, Rgb([255, 128, 0]));
    rgb.put_pixel(1, 0, Rgb([0, 64, 255]));
    let mut mask = GrayImage::from_pixel(2, 2, Luma([0]));
    mask.put_pixel(1, 0, Luma([255]));

    // Unit [0, 1] RGB + OneIsErase mask (LaMa).
    let lama_rgb = preprocess_rgb_to_nchw_f32(&rgb, ImageValueRange::ZeroToOne, None).expect("rgb");
    assert_eq!(lama_rgb.len(), 12);
    assert!((lama_rgb[0] - 1.0).abs() < 1e-5);
    assert!((lama_rgb[1] - 0.0).abs() < 1e-5);

    let lama_mask = preprocess_mask_to_nchw_f32(&mask, MaskPolarity::OneIsErase).expect("mask");
    assert_eq!(lama_mask, vec![0.0, 1.0, 0.0, 0.0]);

    // Signed [-1, 1] RGB with masked pixel zeroed + OneIsKeep mask (MI-GAN).
    let migan_rgb =
        preprocess_rgb_to_nchw_f32(&rgb, ImageValueRange::MinusOneToOne, Some(&mask)).expect("rgb");
    assert!((migan_rgb[0] - 1.0).abs() < 1e-5);
    assert!((migan_rgb[1] - 0.0).abs() < 1e-5); // masked pixel zeroed
    let migan_mask = preprocess_mask_to_nchw_f32(&mask, MaskPolarity::OneIsKeep).expect("mask");
    assert_eq!(migan_mask, vec![1.0, 0.0, 1.0, 1.0]);

    // 4-channel MI-GAN tensor: [mask - 0.5, r_masked, g_masked, b_masked].
    let four_ch = preprocess_migan_4ch_nchw_f32(&rgb, &mask).expect("4ch");
    assert_eq!(four_ch.len(), 16);
    assert!((four_ch[0] - 0.5).abs() < 1e-5); // keep -> 1.0 - 0.5
    assert!((four_ch[1] - (-0.5)).abs() < 1e-5); // erase -> 0.0 - 0.5
    assert!((four_ch[4 + 1] - 0.0).abs() < 1e-5); // masked R zeroed

    // Postprocess auto-handles [-1, 1], [0, 1], [0, 255], and u8.
    let from_signed = postprocess_rgb_tensor_f32(
        &[1, 3, 2, 2],
        &[
            -1.0,
            1.0,
            0.0,
            f32::NAN,
            0.0,
            1.0,
            -1.0,
            0.0,
            1.0,
            -1.0,
            0.0,
            0.0,
        ],
        2,
        2,
    )
    .expect("signed");
    assert_eq!(from_signed.get_pixel(0, 0).0, [0, 128, 255]);
    assert_eq!(from_signed.get_pixel(1, 0).0, [255, 255, 0]);

    let from_unit = postprocess_rgb_tensor_f32(&[1, 3, 2, 2], &lama_rgb, 2, 2).expect("unit");
    assert_eq!(from_unit.get_pixel(0, 0).0, [255, 128, 0]);
    assert_eq!(from_unit.get_pixel(1, 0).0, [0, 64, 255]);

    let u8_in = preprocess_rgb_to_nchw_u8(&rgb).expect("u8");
    let from_u8 = postprocess_rgb_tensor_u8(&[1, 3, 2, 2], &u8_in, 2, 2).expect("post u8");
    assert_eq!(from_u8, rgb);

    // Rejects mismatched shape.
    assert!(matches!(
        postprocess_rgb_tensor_f32(&[1, 3, 2, 2], &lama_rgb, 4, 4),
        Err(AppError::ErrImageDecode(_))
    ));
}

#[test]
fn dilate_and_feather_mask_expand_and_smooth_edges() {
    use museum_image_generator_lib::features::erase_object::composite::{
        dilate_binary_mask, feather_inpaint_mask,
    };

    let mut dot = GrayImage::from_pixel(11, 11, Luma([0]));
    dot.put_pixel(5, 5, Luma([255]));

    assert_eq!(dilate_binary_mask(&dot, 0), dot);
    let dilated = dilate_binary_mask(&dot, 2);
    assert_eq!(dilated.get_pixel(3, 3).0[0], 255);
    assert_eq!(dilated.get_pixel(7, 7).0[0], 255);
    assert_eq!(dilated.get_pixel(2, 5).0[0], 0);

    assert_eq!(feather_inpaint_mask(&dilated, 0), dilated);
    let feathered = feather_inpaint_mask(&dilated, 2);
    // Center stays strongly opaque; outer transition pixel is smooth intermediate; far corner is 0.
    assert!(feathered.get_pixel(5, 5).0[0] > 200);
    let edge = feathered.get_pixel(2, 5).0[0];
    assert!(edge > 0 && edge < 255, "expected smooth edge, got {edge}");
    assert_eq!(feathered.get_pixel(0, 0).0[0], 0);

    // Uniform mask stays unchanged.
    let all_white = GrayImage::from_pixel(8, 8, Luma([255]));
    assert_eq!(feather_inpaint_mask(&all_white, 4), all_white);
}

#[test]
fn composite_inpainted_patch_preserves_untouched_pixels_and_feathers_boundary() {
    use image::{Rgb, RgbImage};
    use museum_image_generator_lib::features::erase_object::composite::{
        composite_inpainted_patch, recombine_source_alpha,
    };

    // Unique per-pixel source pattern so any accidental modification outside mask is detected.
    let mut source = RgbImage::new(32, 32);
    for y in 0..32 {
        for x in 0..32 {
            source.put_pixel(x, y, Rgb([(x * 7) as u8, (y * 7) as u8, 40]));
        }
    }

    let crop_rect = MaskRect {
        x: 4,
        y: 4,
        width: 24,
        height: 24,
    };
    let mut mask_crop = GrayImage::from_pixel(24, 24, Luma([0]));
    for y in 8..16 {
        for x in 8..16 {
            mask_crop.put_pixel(x, y, Luma([255]));
        }
    }

    // Patch has different size (16x16) to exercise Lanczos3 resize back to crop_rect (24x24).
    let inpainted_patch = RgbImage::from_pixel(16, 16, Rgb([200, 220, 240]));

    let result = composite_inpainted_patch(&source, &inpainted_patch, crop_rect, &mask_crop, 1, 2)
        .expect("composite");

    // Pixels outside crop_rect are bit-for-bit identical.
    assert_eq!(result.get_pixel(0, 0), source.get_pixel(0, 0));
    assert_eq!(result.get_pixel(31, 31), source.get_pixel(31, 31));
    // Pixels inside crop_rect but far from the mask are also bit-for-bit identical.
    assert_eq!(result.get_pixel(4, 4), source.get_pixel(4, 4));
    assert_eq!(result.get_pixel(27, 27), source.get_pixel(27, 27));
    // Center of masked region adopts inpainted color.
    assert_eq!(result.get_pixel(16, 16).0, [200, 220, 240]);
    // Boundary pixel is a smooth blend (neither pure source nor pure patch).
    let border_b = result.get_pixel(10, 16).0[2];
    assert!(
        border_b > 40 && border_b < 240,
        "expected feathered blend at border, got blue={border_b}"
    );

    // Source alpha recombination preserves original transparency.
    let mut alpha = GrayImage::from_pixel(32, 32, Luma([255]));
    alpha.put_pixel(16, 16, Luma([128]));
    let recombined = recombine_source_alpha(result, Some(&alpha)).expect("recombine");
    assert_eq!(
        recombined.to_rgba8().get_pixel(16, 16).0,
        [200, 220, 240, 128]
    );
}

// --- Task 4: Service orchestration, real ORT sessions, fallback, cancellation & atomic I/O ---

use museum_image_generator_lib::features::erase_object::dto::EraseWarning;
use museum_image_generator_lib::features::erase_object::pipeline::InpaintModelSpec;
use museum_image_generator_lib::features::erase_object::service::{
    EraseContext, InpaintSession, erase_dynamic_image, erase_image, erase_image_with_cancel,
    resolve_erase_model,
};
use museum_image_generator_lib::model::catalog::{
    ModelDownloadProgressEvent, ModelFeature, ModelFormat, ModelManifest, ModelManifestEntry,
    ModelManifestUpdatedEvent,
};
use museum_image_generator_lib::model::provider::ExecutionProvider;
use museum_image_generator_lib::model::settings::{
    ConflictPolicy, OutputConfig, PartialAppSettings,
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
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct TempTestDir(PathBuf);

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mig-{prefix}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct NoopEmitter;
impl ModelDownloadEmitter for NoopEmitter {
    fn emit_progress(&self, _event: ModelDownloadProgressEvent) {}
    fn emit_manifest_updated(&self, _event: ModelManifestUpdatedEvent) {}
}

struct FixedDiskChecker(u64);
impl DiskSpaceChecker for FixedDiskChecker {
    fn available_bytes(&self, _path: &Path) -> Result<u64, AppError> {
        Ok(self.0)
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

fn setup_erase_env(
    root: &Path,
    provider: ExecutionProvider,
    model_id: &str,
    license: &str,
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

    let entry = ModelManifestEntry {
        id: model_id.to_string(),
        name: model_id.to_string(),
        feature: ModelFeature::EraseObject,
        version: "1.0.0".to_string(),
        format: ModelFormat::Onnx,
        url: format!("https://example.invalid/{model_id}.onnx"),
        sha256: sha256_hex(onnx_bytes),
        size_bytes: onnx_bytes.len() as u64,
        license: license.to_string(),
        default: true,
        min_ram_mb: 2048,
        companions: Vec::new(),
    };
    let manifest = ModelManifest {
        manifest_version: 2,
        updated_at: "2026-12-28T00:00:00Z".to_string(),
        models: vec![entry.clone()],
    };
    fs::write(models_dir.join(entry.filename()), onnx_bytes).expect("write onnx");

    let model_manager = ModelManager::with_dependencies(
        config_store.clone(),
        data_dir,
        Some(manifest),
        Arc::new(FixedDiskChecker(10 * 1024 * 1024 * 1024)),
        Arc::new(NoopEmitter),
    );
    (config_store, model_manager)
}

// Minimal ONNX protobuf helpers for offline real-ort tests.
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

fn encode_int64_initializer(name: &str, values: &[i64]) -> Vec<u8> {
    let mut t = Vec::new();
    push_varint_field(&mut t, 1, values.len() as u64); // dims
    push_varint_field(&mut t, 2, 7); // INT64
    for &v in values {
        push_varint_field(&mut t, 7, v as u64);
    }
    push_len_delimited(&mut t, 8, name.as_bytes());
    t
}

/// Builds a real 2-input ONNX graph: `output = Add(image, mask)` with dynamic H, W.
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
    push_len_delimited(&mut graph, 2, b"lama_two_input_test");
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

/// Builds a real 1-input 4-channel MI-GAN ONNX graph: `Slice(input, starts=[1], ends=[4], axes=[1])`.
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
    push_len_delimited(&mut graph, 2, b"migan_4ch_test");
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

#[test]
fn resolve_erase_model_honors_explicit_default_and_manifest() {
    let temp = TempTestDir::new("erase-resolve");
    let (config_store, model_manager) = setup_erase_env(
        temp.path(),
        ExecutionProvider::Cpu,
        LAMA_MODEL_ID,
        "Apache-2.0",
        b"dummy",
    );

    // 1. Explicit model_id wins.
    let (id, profile) = resolve_erase_model(
        &EraseOptions {
            model_id: Some("custom-migan".to_string()),
            ..Default::default()
        },
        &config_store,
        &model_manager,
    )
    .expect("explicit id");
    assert_eq!(id, "custom-migan");
    assert_eq!(profile, InpaintModelProfile::MiGan);

    // 2. Configured default_models["erase_object"] overrides manifest default.
    let mut defaults = BTreeMap::new();
    defaults.insert(
        ModelFeature::EraseObject.as_str().to_string(),
        MIGAN_MODEL_ID.to_string(),
    );
    config_store
        .update(PartialAppSettings {
            default_models: Some(defaults),
            ..Default::default()
        })
        .expect("set default model");
    let (id, profile) =
        resolve_erase_model(&EraseOptions::default(), &config_store, &model_manager)
            .expect("configured default");
    assert_eq!(id, MIGAN_MODEL_ID);
    assert_eq!(profile, InpaintModelProfile::MiGan);
}

#[test]
fn erase_dynamic_image_runs_real_ort_lama_two_input_and_preserves_untouched_pixels() {
    use image::{Rgb, RgbImage};

    let temp = TempTestDir::new("erase-ort-lama");
    let onnx_bytes = build_lama_two_input_onnx_bytes();
    let (config_store, model_manager) = setup_erase_env(
        temp.path(),
        ExecutionProvider::Cpu,
        LAMA_MODEL_ID,
        "Apache-2.0",
        &onnx_bytes,
    );
    let ort_runtime = OrtRuntime::new(config_store.clone(), model_manager.clone());

    // Non-multiple-of-8 dimensions (37x29) test LaMa padding + crop back to 37x29.
    let src = DynamicImage::ImageRgb8(RgbImage::from_pixel(37, 29, Rgb([40, 80, 120])));
    let mut mask_img = GrayImage::from_pixel(37, 29, Luma([0]));
    for y in 12..17 {
        for x in 15..22 {
            mask_img.put_pixel(x, y, Luma([255]));
        }
    }
    let mask = EraseMask::from_gray_image(&mask_img).expect("mask");
    let opts = EraseOptions {
        mask_dilate_px: 0,
        mask_feather_px: 1,
        ..Default::default()
    };

    let out = erase_dynamic_image(
        &src,
        &mask,
        LAMA_MODEL_ID,
        InpaintModelProfile::LaMa,
        &opts,
        &ort_runtime,
    )
    .expect("real ort lama");

    assert_eq!((out.image.width(), out.image.height()), (37, 29));
    assert_eq!(out.active_provider, ExecutionProvider::Cpu);
    assert!(!out.fallback_to_cpu);

    let out_rgb = out.image.to_rgb8();
    // Untouched corner pixel is bit-for-bit identical.
    assert_eq!(out_rgb.get_pixel(0, 0).0, [40, 80, 120]);
    // Masked interior pixel received Add(image, 1.0) -> clamped to [255, 255, 255].
    assert_eq!(out_rgb.get_pixel(18, 14).0, [255, 255, 255]);
}

#[test]
fn erase_dynamic_image_runs_real_ort_migan_4ch_and_emits_large_mask_warning() {
    use image::{Rgb, RgbImage};

    let temp = TempTestDir::new("erase-ort-migan-4ch");
    let onnx_bytes = build_migan_4ch_onnx_bytes();
    let (config_store, model_manager) = setup_erase_env(
        temp.path(),
        ExecutionProvider::Cpu,
        MIGAN_MODEL_ID,
        "MIT",
        &onnx_bytes,
    );
    let ort_runtime = OrtRuntime::new(config_store.clone(), model_manager.clone());

    let src = DynamicImage::ImageRgb8(RgbImage::from_pixel(24, 24, Rgb([200, 100, 50])));
    // Mask covers > 50% of image (16x24 = 384 / 576 = 66.7%).
    let mut mask_img = GrayImage::from_pixel(24, 24, Luma([0]));
    for y in 0..24 {
        for x in 0..16 {
            mask_img.put_pixel(x, y, Luma([255]));
        }
    }
    let mask = EraseMask::from_gray_image(&mask_img).expect("mask");

    let out = erase_dynamic_image(
        &src,
        &mask,
        MIGAN_MODEL_ID,
        InpaintModelProfile::MiGan,
        &EraseOptions {
            mask_dilate_px: 0,
            mask_feather_px: 0,
            ..Default::default()
        },
        &ort_runtime,
    )
    .expect("real ort migan 4ch");

    assert_eq!((out.image.width(), out.image.height()), (24, 24));
    assert!(
        out.warnings
            .iter()
            .any(|w| matches!(w, EraseWarning::LargeMaskForMiGan { .. })),
        "expected LargeMaskForMiGan warning, got {:?}",
        out.warnings
    );
    // Untouched right-edge pixel stays identical; masked pixel was zeroed in [-1, 1] -> 128.
    let out_rgb = out.image.to_rgb8();
    assert_eq!(out_rgb.get_pixel(23, 12).0, [200, 100, 50]);
    assert_eq!(out_rgb.get_pixel(4, 12).0, [128, 128, 128]);
}

#[test]
fn erase_rejects_empty_mask_and_dimension_mismatch_before_inference() {
    use image::{Rgb, RgbImage};

    struct CountingSession(Arc<AtomicUsize>);
    impl InpaintSession for CountingSession {
        fn run_inpaint(
            &mut self,
            crop_rgb: &RgbImage,
            _crop_mask: &GrayImage,
            _spec: &InpaintModelSpec,
        ) -> Result<RgbImage, OrtInferenceError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(crop_rgb.clone())
        }
    }
    struct CountingFactory(Arc<AtomicUsize>);
    impl OrtSessionFactory for CountingFactory {
        type Session = CountingSession;
        fn directml_supported(&self) -> bool {
            false
        }
        fn create_session(
            &self,
            _path: &Path,
            _provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            Ok(CountingSession(Arc::clone(&self.0)))
        }
    }

    let temp = TempTestDir::new("erase-invalid-masks");
    let (config_store, model_manager) = setup_erase_env(
        temp.path(),
        ExecutionProvider::Cpu,
        MIGAN_MODEL_ID,
        "MIT",
        b"mock",
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let runtime = OrtRuntimeCore::with_factory(
        config_store,
        model_manager,
        OrtRuntimeConfig::default(),
        CountingFactory(Arc::clone(&calls)),
    );

    let src = DynamicImage::ImageRgb8(RgbImage::from_pixel(16, 16, Rgb([10, 20, 30])));
    let empty_mask = EraseMask::from_luma_bytes(16, 16, vec![0; 256]).expect("empty");
    let wrong_dim_mask = EraseMask::from_luma_bytes(8, 8, vec![255; 64]).expect("wrong dim");

    assert!(matches!(
        erase_dynamic_image(
            &src,
            &empty_mask,
            MIGAN_MODEL_ID,
            InpaintModelProfile::MiGan,
            &EraseOptions::default(),
            &runtime
        ),
        Err(AppError::ErrValidation(_))
    ));
    assert!(matches!(
        erase_dynamic_image(
            &src,
            &wrong_dim_mask,
            MIGAN_MODEL_ID,
            InpaintModelProfile::MiGan,
            &EraseOptions::default(),
            &runtime
        ),
        Err(AppError::ErrValidation(_))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn erase_image_handles_directml_cpu_fallback_cancellation_and_atomic_write() {
    use image::{ImageFormat, Rgb, RgbImage};

    struct FallbackSession {
        provider: ActiveExecutionProvider,
        dml_calls: Arc<AtomicUsize>,
        cpu_calls: Arc<AtomicUsize>,
    }
    impl InpaintSession for FallbackSession {
        fn run_inpaint(
            &mut self,
            crop_rgb: &RgbImage,
            _crop_mask: &GrayImage,
            _spec: &InpaintModelSpec,
        ) -> Result<RgbImage, OrtInferenceError> {
            match self.provider {
                ActiveExecutionProvider::DirectMl => {
                    self.dml_calls.fetch_add(1, Ordering::SeqCst);
                    Err(OrtInferenceError::Execution(
                        "Simulated DirectML GPU OOM".to_string(),
                    ))
                }
                ActiveExecutionProvider::Cpu => {
                    self.cpu_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(RgbImage::from_pixel(
                        crop_rgb.width(),
                        crop_rgb.height(),
                        Rgb([10, 200, 30]),
                    ))
                }
            }
        }
    }
    struct FallbackFactory {
        dml_calls: Arc<AtomicUsize>,
        cpu_calls: Arc<AtomicUsize>,
    }
    impl OrtSessionFactory for FallbackFactory {
        type Session = FallbackSession;
        fn directml_supported(&self) -> bool {
            true
        }
        fn create_session(
            &self,
            _path: &Path,
            provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            Ok(FallbackSession {
                provider,
                dml_calls: Arc::clone(&self.dml_calls),
                cpu_calls: Arc::clone(&self.cpu_calls),
            })
        }
    }

    let temp = TempTestDir::new("erase-fallback-cancel");
    let (config_store, model_manager) = setup_erase_env(
        temp.path(),
        ExecutionProvider::Auto,
        MIGAN_MODEL_ID,
        "MIT",
        b"mock",
    );
    let dml_calls = Arc::new(AtomicUsize::new(0));
    let cpu_calls = Arc::new(AtomicUsize::new(0));
    let runtime = OrtRuntimeCore::with_factory(
        config_store.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        FallbackFactory {
            dml_calls: Arc::clone(&dml_calls),
            cpu_calls: Arc::clone(&cpu_calls),
        },
    );

    let input_path = temp.path().join("photo.png");
    let output_dir = temp.path().join("out");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(20, 20, Rgb([50, 50, 50])))
        .save_with_format(&input_path, ImageFormat::Png)
        .expect("save input");

    let mut mask_img = GrayImage::from_pixel(20, 20, Luma([0]));
    for y in 8..12 {
        for x in 8..12 {
            mask_img.put_pixel(x, y, Luma([255]));
        }
    }
    let mask = EraseMask::from_gray_image(&mask_img).expect("mask");

    // 1. Pre-cancelled token aborts with ErrCancelled, zero calls, zero files written.
    let pre_cancel = CancellationToken::new();
    pre_cancel.cancel();
    let ctx = EraseContext {
        config_store: &config_store,
        model_manager: &model_manager,
        ort_runtime: &runtime,
    };
    let cancel_err = erase_image_with_cancel(
        &input_path,
        &mask,
        Some(&output_dir),
        &EraseOptions::default(),
        &OutputConfig::default(),
        &ctx,
        &pre_cancel,
    )
    .expect_err("must cancel");
    assert_eq!(cancel_err, AppError::ErrCancelled);
    assert_eq!(dml_calls.load(Ordering::SeqCst), 0);
    assert_eq!(cpu_calls.load(Ordering::SeqCst), 0);

    // 2. Active run falls back DirectML -> CPU and commits output atomically.
    let item = erase_image(
        &input_path,
        &mask,
        Some(&output_dir),
        &EraseOptions {
            mask_dilate_px: 0,
            mask_feather_px: 0,
            conflict_policy: Some(ConflictPolicy::AutoRename),
            ..Default::default()
        },
        &OutputConfig::default(),
        &ctx,
    )
    .expect("fallback erase_image");

    assert_eq!(dml_calls.load(Ordering::SeqCst), 1);
    assert_eq!(cpu_calls.load(Ordering::SeqCst), 1);
    assert!(item.fallback_to_cpu);
    assert_eq!(item.active_provider, ExecutionProvider::Cpu);
    assert!(
        item.warnings
            .iter()
            .any(|w| matches!(w, EraseWarning::CpuFallback { .. }))
    );
    let saved_path = PathBuf::from(item.output_path.expect("output path"));
    assert!(saved_path.is_file());
    let decoded = image::open(&saved_path).expect("open saved").to_rgb8();
    assert_eq!(decoded.get_pixel(0, 0).0, [50, 50, 50]);
    assert_eq!(decoded.get_pixel(10, 10).0, [10, 200, 30]);
}

#[test]
fn erase_explicit_directml_runtime_failure_falls_back_to_cpu_and_dilates_inference_mask() {
    use image::{Rgb, RgbImage};
    use museum_image_generator_lib::features::erase_object::pipeline::resize_binary_mask_conservative;
    use std::sync::Mutex;

    // 1. Verify conservative binary mask downscaling preserves thin 1px strokes at 512x512.
    let mut big_mask = GrayImage::from_pixel(1024, 1024, Luma([0]));
    big_mask.put_pixel(511, 511, Luma([255]));
    let downscaled = resize_binary_mask_conservative(&big_mask, 512, 512);
    assert!(
        downscaled.as_raw().contains(&255),
        "conservative downscale must preserve 1px mask strokes"
    );
    assert!(downscaled.as_raw().iter().all(|&p| p == 0 || p == 255));

    // 2. Verify explicit DirectML failure (e.g. 5D MatMul 80070057 on lama-manga) cleanly
    //    retries on CPU and feeds a dilated mask to the model before compositing.
    struct InspectingSession {
        provider: ActiveExecutionProvider,
        seen_mask_pixels: Arc<Mutex<usize>>,
    }
    impl InpaintSession for InspectingSession {
        fn run_inpaint(
            &mut self,
            crop_rgb: &RgbImage,
            crop_mask: &GrayImage,
            _spec: &InpaintModelSpec,
        ) -> Result<RgbImage, OrtInferenceError> {
            match self.provider {
                ActiveExecutionProvider::DirectMl => Err(OrtInferenceError::Execution(
                    "Non-zero status code returned while running MatMul node. 80070057 The parameter is incorrect."
                        .to_string(),
                )),
                ActiveExecutionProvider::Cpu => {
                    let count = crop_mask.as_raw().iter().filter(|&&p| p != 0).count();
                    *self.seen_mask_pixels.lock().expect("lock") = count;
                    Ok(RgbImage::from_pixel(
                        crop_rgb.width(),
                        crop_rgb.height(),
                        Rgb([220, 220, 220]),
                    ))
                }
            }
        }
    }
    struct InspectingFactory(Arc<Mutex<usize>>);
    impl OrtSessionFactory for InspectingFactory {
        type Session = InspectingSession;
        fn directml_supported(&self) -> bool {
            true
        }
        fn create_session(
            &self,
            _path: &Path,
            provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            Ok(InspectingSession {
                provider,
                seen_mask_pixels: Arc::clone(&self.0),
            })
        }
    }

    let temp = TempTestDir::new("erase-dml-explicit-fallback");
    let (config_store, model_manager) = setup_erase_env(
        temp.path(),
        ExecutionProvider::DirectMl,
        "lama-manga-onnx",
        "Apache-2.0",
        b"mock",
    );
    let seen_mask_pixels = Arc::new(Mutex::new(0_usize));
    let runtime = OrtRuntimeCore::with_factory(
        config_store,
        model_manager,
        OrtRuntimeConfig::default(),
        InspectingFactory(Arc::clone(&seen_mask_pixels)),
    );

    let src = DynamicImage::ImageRgb8(RgbImage::from_pixel(64, 64, Rgb([20, 30, 40])));
    let mut mask_img = GrayImage::from_pixel(64, 64, Luma([0]));
    for y in 30..34 {
        for x in 30..34 {
            mask_img.put_pixel(x, y, Luma([255]));
        }
    }
    let raw_count = 16_usize;
    let mask = EraseMask::from_gray_image(&mask_img).expect("mask");
    let out = erase_dynamic_image(
        &src,
        &mask,
        "lama-manga-onnx",
        InpaintModelProfile::LaMa,
        &EraseOptions::default(),
        &runtime,
    )
    .expect("explicit DirectML failure in erase_object must fall back cleanly to CPU");

    assert_eq!(out.active_provider, ExecutionProvider::Cpu);
    assert!(out.fallback_to_cpu);
    assert!(
        out.warnings
            .iter()
            .any(|w| matches!(w, EraseWarning::CpuFallback { .. }))
    );
    assert!(
        *seen_mask_pixels.lock().expect("lock") > raw_count,
        "inference mask must be dilated before running the inpainting model"
    );
}
