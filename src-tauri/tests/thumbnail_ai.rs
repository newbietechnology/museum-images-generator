use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use museum_image_generator_lib::features::thumbnail::dto::{
    DEFAULT_TOP_CANDIDATE_COUNT, DEFAULT_YUNET_MODEL_ID, HARMONIZATION_DEFAULT_STRENGTH,
    HARMONIZATION_MAX_STRENGTH, HARMONIZATION_MIN_STRENGTH, MAX_TOP_CANDIDATE_COUNT,
    MIN_TOP_CANDIDATE_COUNT, YtCanvasAspect, YtExtractedFrame, YtFaceBlendRect, YtFaceBox,
    YtFaceHarmonizationConfig, YtFaceLandmarks, YtFacePlacement, YtFaceWarning,
    YtFrameHeuristicMetrics, YtFrameScoringConfig, YtScoredFrame, YtScoringWarning,
};
use museum_image_generator_lib::features::thumbnail::face_pipeline::{
    load_validated_user_face_image, prepare_user_face,
};
use museum_image_generator_lib::features::thumbnail::harmonize::{
    composite_harmonized_face, harmonize_face_rgba, lab_to_srgb, srgb_to_lab,
};
use museum_image_generator_lib::features::thumbnail::scoring::{
    compute_frame_heuristics, score_and_rank_frames,
};
use museum_image_generator_lib::features::thumbnail::service::{
    YtAiContext, harmonize_user_face_for_frame, prepare_user_face_cutout, score_session_frames,
};
use museum_image_generator_lib::features::thumbnail::yunet::{
    YuNetDecodeParams, YuNetFaceSession, YuNetRawOutputs, YuNetStrideOutputs,
    compute_face_framing_score, decode_yunet_outputs, preprocess_yunet_bgr_nchw,
};
use museum_image_generator_lib::model::catalog::{
    ModelDownloadProgressEvent, ModelFeature, ModelFormat, ModelManifest, ModelManifestEntry,
    ModelManifestUpdatedEvent,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::provider::ExecutionProvider;
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    DiskSpaceChecker, ModelDownloadEmitter,
};
use museum_image_generator_lib::services::ort_runtime::{OrtRuntime, OrtRuntimeConfig};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[test]
fn test_m4_ai_01_dto_defaults_and_canvas_dimensions() {
    assert_eq!(DEFAULT_YUNET_MODEL_ID, "yunet-face-detection");
    assert_eq!(MIN_TOP_CANDIDATE_COUNT, 8);
    assert_eq!(DEFAULT_TOP_CANDIDATE_COUNT, 10);
    assert_eq!(MAX_TOP_CANDIDATE_COUNT, 12);

    let scoring_cfg = YtFrameScoringConfig::default();
    assert_eq!(scoring_cfg.top_k, DEFAULT_TOP_CANDIDATE_COUNT);
    assert!((scoring_cfg.yunet_score_threshold - 0.6).abs() < f32::EPSILON);
    assert!((scoring_cfg.yunet_nms_iou_threshold - 0.3).abs() < f32::EPSILON);

    assert_eq!(YtCanvasAspect::Landscape16x9.dimensions(), (1280, 720));
    assert_eq!(YtCanvasAspect::Portrait9x16.dimensions(), (720, 1280));

    let harm_cfg = YtFaceHarmonizationConfig::default();
    assert!(
        (HARMONIZATION_MIN_STRENGTH..=HARMONIZATION_MAX_STRENGTH)
            .contains(&harm_cfg.color_strength)
    );
    assert!((harm_cfg.color_strength - HARMONIZATION_DEFAULT_STRENGTH).abs() < f32::EPSILON);
    assert!(harm_cfg.edge_feather_px >= 1 && harm_cfg.edge_feather_px <= 2);

    let scored = YtScoredFrame {
        index: 0,
        path: PathBuf::from("frame_0001.jpg"),
        timestamp_sec: 12.5,
        width: 1280,
        height: 720,
        heuristics: YtFrameHeuristicMetrics {
            laplacian_variance: 420.0,
            sharpness_score: 0.82,
            mean_luminance: 0.51,
            luminance_std: 0.24,
            exposure_score: 0.91,
            contrast_score: 0.80,
            rejected_as_transition: false,
        },
        faces: vec![YtFaceBox {
            x: 320.0,
            y: 120.0,
            width: 240.0,
            height: 280.0,
            confidence: 0.94,
            landmarks: YtFaceLandmarks {
                right_eye: [380.0, 210.0],
                left_eye: [490.0, 210.0],
                nose: [435.0, 270.0],
                right_mouth: [395.0, 330.0],
                left_mouth: [475.0, 330.0],
            },
        }],
        face_score: 0.88,
        composite_score: 0.86,
        is_manual_take: false,
    };

    let json = serde_json::to_string(&scored).expect("serialize YtScoredFrame");
    let roundtrip: YtScoredFrame = serde_json::from_str(&json).expect("deserialize YtScoredFrame");
    assert_eq!(roundtrip, scored);

    let rect = YtFaceBlendRect {
        x: 40,
        y: 120,
        width: 480,
        height: 600,
    };
    let rect_json = serde_json::to_string(&rect).expect("serialize rect");
    let rect_rt: YtFaceBlendRect = serde_json::from_str(&rect_json).expect("deserialize rect");
    assert_eq!(rect_rt, rect);
    assert_eq!(YtFacePlacement::Left, YtFacePlacement::Left);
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

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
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

fn encode_tensor_proto_f32(name: &str, dims: &[u64], values: &[f32]) -> Vec<u8> {
    let mut tensor = Vec::new();
    for &dim in dims {
        push_varint_field(&mut tensor, 1, dim);
    }
    push_varint_field(&mut tensor, 2, 1); // FLOAT = 1
    let mut raw = Vec::with_capacity(values.len() * 4);
    for &v in values {
        raw.extend_from_slice(&v.to_le_bytes());
    }
    push_len_delimited(&mut tensor, 9, &raw);
    if !name.is_empty() {
        push_len_delimited(&mut tensor, 8, name.as_bytes());
    }
    tensor
}

fn encode_constant_node_f32(output_name: &str, dims: &[u64], values: &[f32]) -> Vec<u8> {
    let tensor = encode_tensor_proto_f32("", dims, values);
    let mut attr = Vec::new();
    push_len_delimited(&mut attr, 1, b"value");
    push_len_delimited(&mut attr, 5, &tensor); // t = field 5
    push_varint_field(&mut attr, 20, 4); // AttributeType::TENSOR = 4

    let mut node = Vec::new();
    push_len_delimited(&mut node, 2, output_name.as_bytes());
    push_len_delimited(&mut node, 4, b"Constant");
    push_len_delimited(&mut node, 5, &attr);
    node
}

/// Builds a valid minimal ONNX IR v7 / Opset 11 YuNet-compatible 12-output graph (`[1, 3, 32, 32]`)
/// that emits one confident centered face on stride 32 (`cls=0.9, obj=0.9 -> score=0.9`).
fn build_synthetic_yunet_onnx_bytes() -> Vec<u8> {
    let mut graph = Vec::new();
    let specs: [(&str, [u64; 3], Vec<f32>); 12] = [
        ("cls_8", [1, 16, 1], vec![0.0; 16]),
        ("cls_16", [1, 4, 1], vec![0.0; 4]),
        ("cls_32", [1, 1, 1], vec![0.9]),
        ("obj_8", [1, 16, 1], vec![0.0; 16]),
        ("obj_16", [1, 4, 1], vec![0.0; 4]),
        ("obj_32", [1, 1, 1], vec![0.9]),
        ("bbox_8", [1, 16, 4], vec![0.0; 64]),
        ("bbox_16", [1, 4, 4], vec![0.0; 16]),
        // center at (0.5 * 32 = 16, 0.5 * 32 = 16), size exp(-0.7) * 32 ≈ 15.9 px
        ("bbox_32", [1, 1, 4], vec![0.5, 0.5, -0.7, -0.7]),
        ("kps_8", [1, 16, 10], vec![0.0; 160]),
        ("kps_16", [1, 4, 10], vec![0.0; 40]),
        (
            "kps_32",
            [1, 1, 10],
            vec![0.4, 0.4, 0.6, 0.4, 0.5, 0.5, 0.42, 0.62, 0.58, 0.62],
        ),
    ];

    for (name, dims, values) in &specs {
        let node = encode_constant_node_f32(name, dims, values);
        push_len_delimited(&mut graph, 1, &node);
    }

    push_len_delimited(&mut graph, 2, b"synthetic_yunet");
    let input_vi = encode_value_info("input", &[1, 3, 32, 32]);
    push_len_delimited(&mut graph, 11, &input_vi);
    for (name, dims, _) in &specs {
        let out_vi = encode_value_info(name, dims);
        push_len_delimited(&mut graph, 12, &out_vi);
    }

    let mut opset = Vec::new();
    push_varint_field(&mut opset, 2, 11);

    let mut model = Vec::new();
    push_varint_field(&mut model, 1, 7); // ir_version = 7
    push_len_delimited(&mut model, 7, &graph);
    push_len_delimited(&mut model, 8, &opset);
    model
}

fn setup_test_runtime_with_models(
    root: &Path,
    models: Vec<(&str, ModelFeature, Vec<u8>)>,
) -> (ConfigStore, ModelManager, OrtRuntime) {
    let config_store = ConfigStore::with_defaults(root.join("config").join("settings.json"));
    let models_dir = root.join("models");
    fs::create_dir_all(&models_dir).expect("create models dir");

    let mut entries = Vec::new();
    for (id, feature, bytes) in models {
        let digest = sha256_hex(&bytes);
        let entry = ModelManifestEntry {
            id: id.to_string(),
            name: id.to_string(),
            feature,
            version: "1.0.0".to_string(),
            format: ModelFormat::Onnx,
            url: format!("https://huggingface.co/test/{id}.onnx"),
            sha256: digest,
            size_bytes: bytes.len() as u64,
            license: "MIT".to_string(),
            default: true,
            min_ram_mb: 2048,
            companions: Vec::new(),
        };
        fs::write(models_dir.join(entry.filename()), &bytes).expect("write onnx model");
        entries.push(entry);
    }

    let manifest = ModelManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        models: entries,
    };

    let model_manager = ModelManager::with_dependencies(
        config_store.clone(),
        models_dir,
        Some(manifest),
        Arc::new(UnlimitedDiskChecker),
        Arc::new(NoopModelEmitter),
    );
    let ort_runtime = OrtRuntime::with_config(
        config_store.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
    );
    (config_store, model_manager, ort_runtime)
}

#[test]
fn test_yunet_preprocess_bgr_channel_order_and_multiple_of_32_padding() {
    let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(640, 360, Rgb([255, 10, 20])));
    let dynamic_in = preprocess_yunet_bgr_nchw(&img, None).expect("dynamic preprocess");
    assert_eq!(dynamic_in.padded_width, 640);
    assert_eq!(dynamic_in.padded_height, 384); // 360 rounded up to multiple of 32
    assert!((dynamic_in.scale_x - 1.0).abs() < 1e-4);
    assert!((dynamic_in.scale_y - 1.0).abs() < 1e-4);

    let plane = (640 * 384) as usize;
    // Pixel (0, 0) must be BGR [20.0, 10.0, 255.0] unnormalized in [0, 255].
    assert!((dynamic_in.tensor[0] - 20.0).abs() < 1e-3);
    assert!((dynamic_in.tensor[plane] - 10.0).abs() < 1e-3);
    assert!((dynamic_in.tensor[plane * 2] - 255.0).abs() < 1e-3);
    // Bottom padding row (y = 370) must be zero-padded.
    let pad_idx = 370 * 640;
    assert_eq!(dynamic_in.tensor[pad_idx], 0.0);

    // Static declared [1, 3, 320, 320] must resize to exact static dimensions.
    let static_in =
        preprocess_yunet_bgr_nchw(&img, Some(&[1, 3, 320, 320])).expect("static preprocess");
    assert_eq!(static_in.padded_width, 320);
    assert_eq!(static_in.padded_height, 320);
    assert!((static_in.scale_x - 2.0).abs() < 1e-4);
    assert!((static_in.scale_y - (360.0 / 320.0)).abs() < 1e-4);
}

#[test]
fn test_yunet_decode_opencv_geometric_mean_and_nms() {
    // 64x64 padded input -> stride 8: 8x8=64, stride 16: 4x4=16, stride 32: 2x2=4
    let mut cls_16 = vec![0.0_f32; 16];
    let mut obj_16 = vec![0.0_f32; 16];
    let mut bbox_16 = vec![0.0_f32; 16 * 4];
    let mut kps_16 = vec![0.0_f32; 16 * 10];

    // Two overlapping detections near cell (1, 1) -> NMS should keep higher score only.
    // Anchor index 5 (row=1, col=1) -> score = sqrt(0.81 * 1.0) = 0.90
    cls_16[5] = 0.81;
    obj_16[5] = 1.0;
    bbox_16[5 * 4..5 * 4 + 4].copy_from_slice(&[0.5, 0.5, 0.0, 0.0]); // cx=24, cy=24, w=16, h=16
    kps_16[5 * 10..5 * 10 + 10]
        .copy_from_slice(&[0.2, 0.3, 0.8, 0.3, 0.5, 0.5, 0.3, 0.7, 0.7, 0.7]);

    // Overlapping lower-score duplicate at index 6 (row=1, col=2) pulled onto same center (cx=25, cy=24)
    cls_16[6] = 0.64;
    obj_16[6] = 0.64; // score = 0.64
    bbox_16[6 * 4..6 * 4 + 4].copy_from_slice(&[-0.44, 0.5, 0.0, 0.0]);

    // Distinct second face far away at stride 32 index 3 (row=1, col=1) -> cx=48, cy=48
    let mut cls_32 = vec![0.0_f32; 4];
    let mut obj_32 = vec![0.0_f32; 4];
    let mut bbox_32 = vec![0.0_f32; 4 * 4];
    let kps_32 = vec![0.0_f32; 4 * 10];
    cls_32[3] = 0.64;
    obj_32[3] = 0.81; // score = sqrt(0.5184) = 0.72
    bbox_32[3 * 4..3 * 4 + 4].copy_from_slice(&[0.5, 0.5, -0.5, -0.5]);

    let outputs = YuNetRawOutputs {
        strides: [
            YuNetStrideOutputs {
                stride: 8,
                cls: &vec![0.0; 64],
                obj: &vec![0.0; 64],
                bbox: &vec![0.0; 64 * 4],
                kps: &vec![0.0; 64 * 10],
            },
            YuNetStrideOutputs {
                stride: 16,
                cls: &cls_16,
                obj: &obj_16,
                bbox: &bbox_16,
                kps: &kps_16,
            },
            YuNetStrideOutputs {
                stride: 32,
                cls: &cls_32,
                obj: &obj_32,
                bbox: &bbox_32,
                kps: &kps_32,
            },
        ],
    };

    let faces = decode_yunet_outputs(
        &outputs,
        YuNetDecodeParams {
            padded_w: 64,
            padded_h: 64,
            orig_w: 128,
            orig_h: 128,
            scale_x: 2.0,
            scale_y: 2.0,
            score_threshold: 0.6,
            nms_iou_threshold: 0.3,
        },
    )
    .expect("decode yunet outputs");
    assert_eq!(
        faces.len(),
        2,
        "overlapping duplicate should be suppressed by NMS"
    );
    assert!((faces[0].confidence - 0.90).abs() < 1e-4);
    assert!((faces[0].x - 32.0).abs() < 1e-2); // (24 - 8) * 2 = 32
    assert!((faces[0].y - 32.0).abs() < 1e-2);
    assert!((faces[0].width - 32.0).abs() < 1e-2);
    assert!((faces[1].confidence - 0.72).abs() < 1e-4);
}

#[test]
fn test_yunet_framing_score_rewards_well_framed_face_over_empty_or_tiny() {
    assert_eq!(compute_face_framing_score(&[], 1280, 720), 0.0);

    let zero_lm = YtFaceLandmarks {
        right_eye: [0.0, 0.0],
        left_eye: [0.0, 0.0],
        nose: [0.0, 0.0],
        right_mouth: [0.0, 0.0],
        left_mouth: [0.0, 0.0],
    };
    let well_framed = YtFaceBox {
        x: 490.0,
        y: 120.0,
        width: 300.0,
        height: 360.0,
        confidence: 0.95,
        landmarks: zero_lm,
    };
    let tiny_corner = YtFaceBox {
        x: 5.0,
        y: 5.0,
        width: 30.0,
        height: 30.0,
        confidence: 0.70,
        landmarks: zero_lm,
    };

    let good_score = compute_face_framing_score(&[well_framed], 1280, 720);
    let tiny_score = compute_face_framing_score(&[tiny_corner], 1280, 720);
    assert!(
        good_score > 0.70,
        "expected good_score > 0.70, got {good_score}"
    );
    assert!(
        tiny_score < 0.35,
        "expected tiny_score < 0.35, got {tiny_score}"
    );
}

#[test]
fn test_yunet_real_ort_session_runs_12_output_synthetic_model() {
    let temp = TempTestDir::new("yunet-ort");
    let model_bytes = build_synthetic_yunet_onnx_bytes();
    let (_cfg, _mm, runtime) = setup_test_runtime_with_models(
        temp.path(),
        vec![(
            DEFAULT_YUNET_MODEL_ID,
            ModelFeature::YtFaceScoring,
            model_bytes,
        )],
    );

    let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(128, 128, Rgb([120, 140, 160])));
    let outcome = runtime
        .run_session_with_provider(DEFAULT_YUNET_MODEL_ID, ExecutionProvider::Cpu, |session| {
            session.detect_faces(&img, 0.6, 0.3)
        })
        .expect("run real ort YuNet session");

    assert_eq!(outcome.output.len(), 1);
    assert!((outcome.output[0].confidence - 0.90).abs() < 1e-3);
    assert!(outcome.output[0].width > 10.0 && outcome.output[0].height > 10.0);
}

fn make_crisp_pattern_image(width: u32, height: u32, intensity_delta: u8) -> DynamicImage {
    let mut img = RgbImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let block = ((x / 8) + (y / 8)) % 2 == 0;
            let base = if block {
                128u8.saturating_add(intensity_delta)
            } else {
                128u8.saturating_sub(intensity_delta)
            };
            img.put_pixel(
                x,
                y,
                Rgb([base, base.saturating_sub(10), base.saturating_sub(20)]),
            );
        }
    }
    DynamicImage::ImageRgb8(img)
}

fn save_test_frame(dir: &Path, idx: usize, img: &DynamicImage) -> YtExtractedFrame {
    let path = dir.join(format!("frame_{idx:04}.jpg"));
    img.save_with_format(&path, ImageFormat::Jpeg)
        .expect("save synthetic frame jpg");
    YtExtractedFrame {
        index: idx,
        path,
        timestamp_sec: (idx as f64) * 3.0,
        width: img.width(),
        height: img.height(),
        is_manual_take: false,
    }
}

#[test]
fn test_heuristics_sharpness_and_exposure_rank_crisp_above_blurry_and_dark() {
    let crisp = make_crisp_pattern_image(320, 180, 90);
    let blurry = crisp.blur(6.0);
    let dark = DynamicImage::ImageRgb8(RgbImage::from_pixel(320, 180, Rgb([8, 8, 8])));
    let overexposed = DynamicImage::ImageRgb8(RgbImage::from_pixel(320, 180, Rgb([250, 250, 250])));

    let m_crisp = compute_frame_heuristics(&crisp).expect("crisp heuristics");
    let m_blurry = compute_frame_heuristics(&blurry).expect("blurry heuristics");
    let m_dark = compute_frame_heuristics(&dark).expect("dark heuristics");
    let m_white = compute_frame_heuristics(&overexposed).expect("white heuristics");

    assert!(!m_crisp.rejected_as_transition);
    assert!(m_crisp.sharpness_score > m_blurry.sharpness_score + 0.25);
    assert!(m_crisp.exposure_score > m_dark.exposure_score + 0.40);
    assert!(m_crisp.exposure_score > m_white.exposure_score + 0.40);
    assert!(m_dark.rejected_as_transition);
    assert!(m_white.rejected_as_transition);
}

#[test]
fn test_score_and_rank_frames_unloads_yunet_after_batch_and_returns_top_k() {
    let temp = TempTestDir::new("scoring-yunet");
    let frames_dir = temp.path().join("frames");
    fs::create_dir_all(&frames_dir).expect("create frames dir");

    let mut frames = Vec::new();
    for i in 0..15 {
        let img = if i < 3 {
            DynamicImage::ImageRgb8(RgbImage::from_pixel(320, 180, Rgb([6, 6, 6])))
        } else {
            let delta = ((i - 2) as u8).saturating_mul(8).min(100);
            make_crisp_pattern_image(320, 180, delta)
        };
        frames.push(save_test_frame(&frames_dir, i, &img));
    }

    let (cfg, mm, runtime) = setup_test_runtime_with_models(
        temp.path(),
        vec![(
            DEFAULT_YUNET_MODEL_ID,
            ModelFeature::YtFaceScoring,
            build_synthetic_yunet_onnx_bytes(),
        )],
    );
    let progress_log = Arc::new(Mutex::new(Vec::<f32>::new()));
    let progress_cb = Arc::clone(&progress_log);
    let cb = move |p: f32| {
        progress_cb.lock().expect("lock progress").push(p);
    };

    let result = score_and_rank_frames(
        &frames,
        &YtFrameScoringConfig::default(),
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
        Some(&cb),
    )
    .expect("score frames with YuNet");

    assert_eq!(result.total_evaluated, 15);
    assert_eq!(result.candidates.len(), DEFAULT_TOP_CANDIDATE_COUNT);
    assert!(result.yunet_used);
    assert_eq!(result.filtered_transition_count, 3);
    // Strict VRAM budget: YuNet session MUST be unloaded immediately after scoring batch.
    assert_eq!(runtime.cached_session_count(), 0);
    // Candidates must be sorted descending by composite_score.
    for pair in result.candidates.windows(2) {
        assert!(pair[0].composite_score >= pair[1].composite_score);
    }
    let logged = progress_log.lock().expect("lock progress");
    assert!(!logged.is_empty());
    assert!((*logged.last().expect("last progress") - 1.0).abs() < 1e-4);
}

#[test]
fn test_score_and_rank_frames_prioritizes_manual_takes_ahead_of_auto_frames() {
    let temp = TempTestDir::new("scoring-manual-priority");
    let frames_dir = temp.path().join("frames");
    fs::create_dir_all(&frames_dir).expect("create frames dir");

    let dark_manual = DynamicImage::ImageRgb8(RgbImage::from_pixel(320, 180, Rgb([10, 10, 10])));
    let mut manual_frame = save_test_frame(&frames_dir, 0, &dark_manual);
    manual_frame.is_manual_take = true;

    let mut frames = vec![manual_frame];
    for idx in 1..=12 {
        frames.push(save_test_frame(
            &frames_dir,
            idx,
            &make_crisp_pattern_image(320, 180, 90),
        ));
    }

    let (cfg, mm, runtime) = setup_test_runtime_with_models(temp.path(), vec![]);
    let result = score_and_rank_frames(
        &frames,
        &YtFrameScoringConfig::default(),
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
        None,
    )
    .expect("manual priority scoring must succeed");

    assert_eq!(result.filtered_transition_count, 0);
    assert!(
        result.candidates[0].is_manual_take,
        "manual timeline take must rank strictly ahead of auto-scanned frames"
    );
    assert_eq!(result.candidates[0].index, 0);
}

#[test]
fn test_score_and_rank_frames_falls_back_cleanly_when_yunet_missing() {
    let temp = TempTestDir::new("scoring-no-yunet");
    let frames_dir = temp.path().join("frames");
    fs::create_dir_all(&frames_dir).expect("create frames dir");

    let frames = vec![
        save_test_frame(&frames_dir, 0, &make_crisp_pattern_image(320, 180, 90)),
        save_test_frame(&frames_dir, 1, &make_crisp_pattern_image(320, 180, 35)),
        save_test_frame(
            &frames_dir,
            2,
            &make_crisp_pattern_image(320, 180, 90).blur(6.0),
        ),
    ];
    let (cfg, mm, runtime) = setup_test_runtime_with_models(temp.path(), vec![]);

    let result = score_and_rank_frames(
        &frames,
        &YtFrameScoringConfig::default(),
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
        None,
    )
    .expect("fallback scoring without YuNet");

    assert!(!result.yunet_used);
    assert!(
        result
            .warnings
            .contains(&YtScoringWarning::YuNetModelMissing)
    );
    assert_eq!(
        result.filtered_transition_count, 1,
        "heavily blurred frame must be filtered"
    );
    assert_eq!(result.candidates.len(), 2);
    assert_eq!(
        result.candidates[0].index, 0,
        "crisp high-contrast frame must rank ahead of softer frame"
    );
}

#[test]
fn test_score_and_rank_frames_all_dark_frames_still_returns_best_available() {
    let temp = TempTestDir::new("scoring-all-dark");
    let frames_dir = temp.path().join("frames");
    fs::create_dir_all(&frames_dir).expect("create frames dir");

    let mut frames = Vec::new();
    for i in 0..6 {
        let v = 4 + (i as u8) * 2;
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(160, 90, Rgb([v, v, v])));
        frames.push(save_test_frame(&frames_dir, i, &img));
    }
    let (cfg, mm, runtime) = setup_test_runtime_with_models(temp.path(), vec![]);

    let result = score_and_rank_frames(
        &frames,
        &YtFrameScoringConfig::default(),
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
        None,
    )
    .expect("all dark frames still return best available");

    assert_eq!(result.candidates.len(), 6);
    assert!(
        result
            .candidates
            .iter()
            .all(|c| c.heuristics.rejected_as_transition)
    );
    assert!(
        result
            .warnings
            .contains(&YtScoringWarning::AllFramesFlaggedAsTransition)
    );
}

#[test]
fn test_score_and_rank_frames_respects_cancellation_token() {
    let temp = TempTestDir::new("scoring-cancel");
    let frames_dir = temp.path().join("frames");
    fs::create_dir_all(&frames_dir).expect("create frames dir");
    let frames = vec![save_test_frame(
        &frames_dir,
        0,
        &make_crisp_pattern_image(160, 90, 80),
    )];
    let (cfg, mm, runtime) = setup_test_runtime_with_models(temp.path(), vec![]);
    let cancel = CancellationToken::new();
    cancel.cancel();

    let err = score_and_rank_frames(
        &frames,
        &YtFrameScoringConfig::default(),
        &cfg,
        &mm,
        &runtime,
        &cancel,
        None,
    )
    .expect_err("cancelled token must fail with ErrCancelled");
    assert_eq!(err, AppError::ErrCancelled);
}

fn make_synthetic_face_cutout(width: u32, height: u32, base_rgb: [u8; 3]) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));
    let cx = (width as f32) * 0.5;
    let cy = (height as f32) * 0.5;
    let rx = (width as f32) * 0.36;
    let ry = (height as f32) * 0.42;
    for y in 0..height {
        for x in 0..width {
            let nx = ((x as f32) - cx) / rx;
            let ny = ((y as f32) - cy) / ry;
            let d = (nx * nx + ny * ny).sqrt();
            if d <= 1.0 {
                // Add subtle shading gradient so foreground has realistic non-zero variance.
                let shade = ((1.0 - d * 0.25) + nx * 0.08).clamp(0.7, 1.15);
                let r = (f32::from(base_rgb[0]) * shade).clamp(0.0, 255.0) as u8;
                let g = (f32::from(base_rgb[1]) * shade).clamp(0.0, 255.0) as u8;
                let b = (f32::from(base_rgb[2]) * shade).clamp(0.0, 255.0) as u8;
                let a = if d > 0.94 {
                    (((1.0 - d) / 0.06) * 255.0).clamp(0.0, 255.0) as u8
                } else {
                    255
                };
                img.put_pixel(x, y, Rgba([r, g, b, a]));
            }
        }
    }
    img
}

#[test]
fn test_srgb_lab_roundtrip_accuracy() {
    let samples: [[u8; 3]; 8] = [
        [0, 0, 0],
        [255, 255, 255],
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
        [214, 166, 134], // warm skin tone
        [142, 98, 76],   // deeper skin tone
        [128, 128, 128],
    ];
    for rgb in samples {
        let lab = srgb_to_lab(rgb[0], rgb[1], rgb[2]);
        assert!(lab.iter().all(|v| v.is_finite()));
        let rt = lab_to_srgb(lab);
        for c in 0..3 {
            assert!(
                rgb[c].abs_diff(rt[c]) <= 1,
                "roundtrip mismatch for {rgb:?}: got {rt:?} via {lab:?}"
            );
        }
    }
}

#[test]
fn test_cielab_harmonization_shifts_cast_toward_warm_background_while_preserving_skin() {
    // Cool-tinted portrait vs warm golden sunset background
    let face = make_synthetic_face_cutout(160, 200, [165, 175, 205]);
    let mut bg = RgbImage::new(320, 180);
    for y in 0..180 {
        for x in 0..320 {
            let v = ((x + y) % 30) as u8;
            bg.put_pixel(
                x,
                y,
                Rgb([230u8.saturating_sub(v / 2), 145 + v / 2, 70 + v / 2]),
            );
        }
    }

    let before_b: f32 = {
        let mut sum = 0.0;
        let mut count = 0.0;
        for px in face.pixels() {
            if px[3] >= 200 {
                sum += srgb_to_lab(px[0], px[1], px[2])[2];
                count += 1.0;
            }
        }
        sum / count
    };

    let cfg = YtFaceHarmonizationConfig::default();
    let harmonized =
        harmonize_face_rgba(&face, &bg, YtFacePlacement::Right, &cfg).expect("harmonize face");
    assert_eq!(harmonized.dimensions(), face.dimensions());

    // Transparent corner must stay fully transparent.
    assert_eq!(harmonized.get_pixel(0, 0)[3], 0);

    let after_b: f32 = {
        let mut sum = 0.0;
        let mut count = 0.0;
        for px in harmonized.pixels() {
            if px[3] >= 200 {
                sum += srgb_to_lab(px[0], px[1], px[2])[2];
                count += 1.0;
            }
        }
        sum / count
    };

    // Warm background has strongly positive b*; harmonized portrait must move warmer.
    assert!(
        after_b > before_b + 5.0,
        "expected warmer b* shift: before={before_b}, after={after_b}"
    );
}

#[test]
fn test_cielab_harmonization_handles_solid_black_and_neon_zero_variance_backgrounds() {
    let face = make_synthetic_face_cutout(120, 150, [205, 160, 130]);
    let cfg = YtFaceHarmonizationConfig::default();

    for bg_rgb in [Rgb([0, 0, 0]), Rgb([0, 255, 0])] {
        let bg = RgbImage::from_pixel(240, 135, bg_rgb);
        let out = harmonize_face_rgba(&face, &bg, YtFacePlacement::Left, &cfg)
            .expect("zero-variance background must not fail");
        let mut min_l = f32::INFINITY;
        let mut max_l = f32::NEG_INFINITY;
        for px in out.pixels() {
            if px[3] >= 200 {
                let l = srgb_to_lab(px[0], px[1], px[2])[0];
                assert!(l.is_finite());
                min_l = min_l.min(l);
                max_l = max_l.max(l);
            }
        }
        // Internal portrait shading must not collapse to a single flat tone.
        assert!(
            max_l - min_l > 4.0,
            "portrait contrast collapsed on {bg_rgb:?}: min_l={min_l}, max_l={max_l}"
        );
    }
}

#[test]
fn test_directional_rim_light_highlights_key_light_silhouette_edge() {
    // Symmetric neutral portrait cutout
    let mut face = RgbaImage::from_pixel(120, 120, Rgba([0, 0, 0, 0]));
    for y in 20..100 {
        for x in 20..100 {
            face.put_pixel(x, y, Rgba([120, 120, 120, 255]));
        }
    }
    // Bright key light on the LEFT half, dark shadow on the RIGHT half
    let mut bg = RgbImage::new(240, 135);
    for y in 0..135 {
        for x in 0..240 {
            let px = if x < 120 {
                Rgb([245, 225, 190])
            } else {
                Rgb([30, 35, 45])
            };
            bg.put_pixel(x, y, px);
        }
    }

    let cfg = YtFaceHarmonizationConfig {
        color_strength: 0.45,
        rim_light_strength: 0.35,
        edge_feather_px: 1,
        height_fraction: 0.78,
    };
    let out = harmonize_face_rgba(&face, &bg, YtFacePlacement::Center, &cfg).expect("rim light");

    let left_edge_luma = srgb_to_lab(
        out.get_pixel(21, 60)[0],
        out.get_pixel(21, 60)[1],
        out.get_pixel(21, 60)[2],
    )[0];
    let right_edge_luma = srgb_to_lab(
        out.get_pixel(98, 60)[0],
        out.get_pixel(98, 60)[1],
        out.get_pixel(98, 60)[2],
    )[0];
    assert!(
        left_edge_luma > right_edge_luma + 3.0,
        "left edge facing bright key light must be brighter: left={left_edge_luma}, right={right_edge_luma}"
    );
}

#[test]
fn test_composite_harmonized_face_supports_16x9_and_9x16_exact_dimensions() {
    let bg = DynamicImage::ImageRgb8(RgbImage::from_pixel(1920, 1080, Rgb([60, 80, 110])));
    let face = make_synthetic_face_cutout(300, 400, [210, 165, 135]);

    let (img_16x9, rect_16x9) = composite_harmonized_face(
        &bg,
        &face,
        YtCanvasAspect::Landscape16x9,
        YtFacePlacement::Right,
        0.78,
    )
    .expect("composite 16:9");
    assert_eq!(img_16x9.dimensions(), (1280, 720));
    assert!(rect_16x9.x + rect_16x9.width <= 1280);
    assert!(rect_16x9.y + rect_16x9.height <= 720);
    assert!(
        rect_16x9.x > 500,
        "Right placement should anchor on right side"
    );

    let (img_9x16, rect_9x16) = composite_harmonized_face(
        &bg,
        &face,
        YtCanvasAspect::Portrait9x16,
        YtFacePlacement::Left,
        0.65,
    )
    .expect("composite 9:16");
    assert_eq!(img_9x16.dimensions(), (720, 1280));
    assert!(rect_9x16.x + rect_9x16.width <= 720);
    assert!(rect_9x16.y + rect_9x16.height <= 1280);
    assert!(
        rect_9x16.x < 120,
        "Left placement should anchor on left side"
    );
}

fn encode_int_attr(name: &str, value: u64) -> Vec<u8> {
    let mut attr = Vec::new();
    push_len_delimited(&mut attr, 1, name.as_bytes());
    push_varint_field(&mut attr, 3, value);
    push_varint_field(&mut attr, 20, 2); // INT
    attr
}

fn encode_ints_attr(name: &str, values: &[u64]) -> Vec<u8> {
    let mut attr = Vec::new();
    push_len_delimited(&mut attr, 1, name.as_bytes());
    for &v in values {
        push_varint_field(&mut attr, 8, v);
    }
    push_varint_field(&mut attr, 20, 7); // INTS
    attr
}

fn encode_dynamic_value_info(name: &str, dims: &[Option<u64>]) -> Vec<u8> {
    let mut shape = Vec::new();
    for (i, dim) in dims.iter().enumerate() {
        let mut dim_proto = Vec::new();
        match dim {
            Some(v) => push_varint_field(&mut dim_proto, 1, *v),
            None => push_len_delimited(&mut dim_proto, 2, format!("d{i}").as_bytes()),
        }
        push_len_delimited(&mut shape, 1, &dim_proto);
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

/// Builds a valid ONNX IR v7 / Opset 11 segmentation model (`[1,3,h,w] -> [1,1,h,w]`)
/// via `ReduceMean(axes=[1], keepdims=1)` so bright foreground yields positive logits.
fn build_synthetic_cutout_onnx_bytes(size: u64, constant_logit: Option<f32>) -> Vec<u8> {
    let mut graph = Vec::new();
    if let Some(val) = constant_logit {
        let node = encode_constant_node_f32(
            "mask",
            &[1, 1, size, size],
            &vec![val; (size * size) as usize],
        );
        push_len_delimited(&mut graph, 1, &node);
    } else {
        let mut node = Vec::new();
        push_len_delimited(&mut node, 1, b"input");
        push_len_delimited(&mut node, 2, b"mask");
        push_len_delimited(&mut node, 4, b"ReduceMean");
        push_len_delimited(&mut node, 5, &encode_ints_attr("axes", &[1]));
        push_len_delimited(&mut node, 5, &encode_int_attr("keepdims", 1));
        push_len_delimited(&mut graph, 1, &node);
    }
    push_len_delimited(&mut graph, 2, b"synthetic_cutout");
    push_len_delimited(
        &mut graph,
        11,
        &encode_value_info("input", &[1, 3, size, size]),
    );
    push_len_delimited(
        &mut graph,
        12,
        &encode_value_info("mask", &[1, 1, size, size]),
    );

    let mut opset = Vec::new();
    push_varint_field(&mut opset, 2, 11);
    let mut model = Vec::new();
    push_varint_field(&mut model, 1, 7);
    push_len_delimited(&mut model, 7, &graph);
    push_len_delimited(&mut model, 8, &opset);
    model
}

/// Builds a valid dynamic ONNX IR v7 / Opset 11 `2x` upscaler (`[1,3,H,W] -> [1,3,2H,2W]`).
fn build_synthetic_upscale_2x_onnx_bytes() -> Vec<u8> {
    let mut graph = Vec::new();

    let roi_node = encode_constant_node_f32("roi", &[0], &[]);
    let scales_node = encode_constant_node_f32("scales", &[4], &[1.0, 1.0, 2.0, 2.0]);
    push_len_delimited(&mut graph, 1, &roi_node);
    push_len_delimited(&mut graph, 1, &scales_node);

    let mut resize_node = Vec::new();
    push_len_delimited(&mut resize_node, 1, b"input");
    push_len_delimited(&mut resize_node, 1, b"roi");
    push_len_delimited(&mut resize_node, 1, b"scales");
    push_len_delimited(&mut resize_node, 2, b"output");
    push_len_delimited(&mut resize_node, 4, b"Resize");
    push_len_delimited(&mut graph, 1, &resize_node);

    push_len_delimited(&mut graph, 2, b"synthetic_upscale_2x");
    push_len_delimited(
        &mut graph,
        11,
        &encode_dynamic_value_info("input", &[Some(1), Some(3), None, None]),
    );
    push_len_delimited(
        &mut graph,
        12,
        &encode_dynamic_value_info("output", &[Some(1), Some(3), None, None]),
    );

    let mut opset = Vec::new();
    push_varint_field(&mut opset, 2, 11);
    let mut model = Vec::new();
    push_varint_field(&mut model, 1, 7);
    push_len_delimited(&mut model, 7, &graph);
    push_len_delimited(&mut model, 8, &opset);
    model
}

/// Injects an EXIF APP1 segment with Orientation=6 (Rotate 90 CW) right after JPEG SOI (`FF D8`).
fn inject_exif_orientation_6(jpeg_bytes: &[u8]) -> Vec<u8> {
    assert!(jpeg_bytes.len() >= 2 && jpeg_bytes[0] == 0xFF && jpeg_bytes[1] == 0xD8);
    // Minimal little-endian TIFF header + 1 IFD0 entry (tag 0x0112 Orientation = 6) + next IFD 0
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"Exif\0\0");
    tiff.extend_from_slice(b"II"); // little-endian
    tiff.extend_from_slice(&42u16.to_le_bytes());
    tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
    tiff.extend_from_slice(&1u16.to_le_bytes()); // 1 entry
    tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation tag
    tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
    tiff.extend_from_slice(&1u32.to_le_bytes()); // count = 1
    tiff.extend_from_slice(&6u16.to_le_bytes()); // value = 6 (Rotate90)
    tiff.extend_from_slice(&0u16.to_le_bytes()); // padding
    tiff.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0

    let seg_len = (tiff.len() + 2) as u16;
    let mut out = Vec::with_capacity(jpeg_bytes.len() + tiff.len() + 4);
    out.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE1]);
    out.extend_from_slice(&seg_len.to_be_bytes());
    out.extend_from_slice(&tiff);
    out.extend_from_slice(&jpeg_bytes[2..]);
    out
}

#[test]
fn test_load_user_face_rejects_non_jpeg_png_webp_and_applies_exif_rotation() {
    let temp = TempTestDir::new("face-loader");

    // BMP must be rejected for user face photo (FR-YT-06: JPEG/PNG/WebP only).
    let bmp_path = temp.path().join("face.bmp");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(64, 64, Rgb([180, 140, 120])))
        .save_with_format(&bmp_path, ImageFormat::Bmp)
        .expect("save bmp");
    let err = load_validated_user_face_image(&bmp_path).expect_err("BMP must be rejected");
    assert!(matches!(err, AppError::ErrValidation(_)));

    // PNG and WebP must succeed.
    let png_path = temp.path().join("face.png");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(64, 80, Rgb([190, 150, 125])))
        .save_with_format(&png_path, ImageFormat::Png)
        .expect("save png");
    let png_img = load_validated_user_face_image(&png_path).expect("load png");
    assert_eq!((png_img.width(), png_img.height()), (64, 80));

    let webp_path = temp.path().join("face.webp");
    let webp_bytes = webp::Encoder::from_rgb(
        RgbImage::from_pixel(64, 80, Rgb([190, 150, 125])).as_raw(),
        64,
        80,
    )
    .encode_lossless()
    .to_vec();
    fs::write(&webp_path, webp_bytes).expect("write webp");
    let webp_img = load_validated_user_face_image(&webp_path).expect("load webp");
    assert_eq!((webp_img.width(), webp_img.height()), (64, 80));

    // EXIF Orientation=6 JPEG (raw 80x40) must rotate to 40x80 (Review Focus #2).
    let raw_jpg_path = temp.path().join("raw.jpg");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(80, 40, Rgb([200, 160, 130])))
        .save_with_format(&raw_jpg_path, ImageFormat::Jpeg)
        .expect("save raw jpg");
    let oriented_bytes = inject_exif_orientation_6(&fs::read(&raw_jpg_path).expect("read jpg"));
    let oriented_path = temp.path().join("oriented.jpg");
    fs::write(&oriented_path, oriented_bytes).expect("write oriented jpg");

    let rotated = load_validated_user_face_image(&oriented_path).expect("load oriented jpg");
    assert_eq!(
        (rotated.width(), rotated.height()),
        (40, 80),
        "EXIF Orientation=6 must swap width and height"
    );
}

#[test]
fn test_prepare_user_face_real_ort_cutout_and_conditional_upscale() {
    let temp = TempTestDir::new("face-ort");
    let (cfg, mm, runtime) = setup_test_runtime_with_models(
        temp.path(),
        vec![
            (
                "birefnet-lite",
                ModelFeature::RemoveBg,
                build_synthetic_cutout_onnx_bytes(64, None),
            ),
            (
                "realplksr-x2",
                ModelFeature::Upscale,
                build_synthetic_upscale_2x_onnx_bytes(),
            ),
        ],
    );

    // Low-res 128x128 portrait with bright center on dark background -> triggers cutout AND 2x ONNX upscale.
    let mut small_rgb = RgbImage::from_pixel(128, 128, Rgb([10, 10, 10]));
    for y in 24..104 {
        for x in 32..96 {
            small_rgb.put_pixel(x, y, Rgb([235, 200, 180]));
        }
    }
    let small_path = temp.path().join("small_face.png");
    DynamicImage::ImageRgb8(small_rgb)
        .save_with_format(&small_path, ImageFormat::Png)
        .expect("save small face");

    let prepared_small = prepare_user_face(
        &small_path,
        YtCanvasAspect::Landscape16x9,
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
    )
    .expect("prepare small face");
    assert!(!prepared_small.metadata.used_oval_fallback);
    assert_eq!(
        prepared_small.metadata.cutout_model_id.as_deref(),
        Some("birefnet-lite")
    );
    assert!(prepared_small.metadata.upscaled_via_onnx);
    assert_eq!(
        prepared_small.metadata.upscale_model_id.as_deref(),
        Some("realplksr-x2")
    );
    assert!(prepared_small.cutout_rgba.height() > 128);

    // High-res 900x900 portrait -> cutout runs, ONNX upscale is skipped (already >= target height).
    let mut large_rgb = RgbImage::from_pixel(900, 900, Rgb([10, 10, 10]));
    for y in 90..810 {
        for x in 180..720 {
            large_rgb.put_pixel(x, y, Rgb([235, 200, 180]));
        }
    }
    let large_path = temp.path().join("large_face.png");
    DynamicImage::ImageRgb8(large_rgb)
        .save_with_format(&large_path, ImageFormat::Png)
        .expect("save large face");

    let prepared_large = prepare_user_face(
        &large_path,
        YtCanvasAspect::Landscape16x9,
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
    )
    .expect("prepare large face");
    assert!(!prepared_large.metadata.used_oval_fallback);
    assert!(
        !prepared_large.metadata.upscaled_via_onnx,
        "high-resolution face cutout must skip unnecessary ONNX upscale"
    );
}

#[test]
fn test_prepare_user_face_empty_mask_falls_back_to_feathered_oval() {
    let temp = TempTestDir::new("face-empty-mask");
    let (cfg, mm, runtime) = setup_test_runtime_with_models(
        temp.path(),
        vec![(
            "birefnet-lite",
            ModelFeature::RemoveBg,
            build_synthetic_cutout_onnx_bytes(32, Some(-10.0)),
        )],
    );

    let face_path = temp.path().join("face.png");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(200, 240, Rgb([190, 150, 130])))
        .save_with_format(&face_path, ImageFormat::Png)
        .expect("save face");

    let prepared = prepare_user_face(
        &face_path,
        YtCanvasAspect::Landscape16x9,
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
    )
    .expect("empty mask falls back to oval");

    assert!(prepared.metadata.used_oval_fallback);
    assert!(
        prepared
            .warnings
            .contains(&YtFaceWarning::EmptyCutoutMaskFallback)
    );
    let center_alpha = prepared.cutout_rgba.get_pixel(
        prepared.cutout_rgba.width() / 2,
        prepared.cutout_rgba.height() / 2,
    )[3];
    assert!(center_alpha >= 240, "oval center must remain opaque");
    assert_eq!(
        prepared.cutout_rgba.get_pixel(0, 0)[3],
        0,
        "oval corners must be transparent"
    );
}

#[test]
fn test_prepare_user_face_missing_cutout_and_upscale_models_degrade_gracefully() {
    let temp = TempTestDir::new("face-missing-models");
    let (cfg, mm, runtime) = setup_test_runtime_with_models(temp.path(), vec![]);

    let face_path = temp.path().join("face_small.png");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(120, 140, Rgb([195, 155, 130])))
        .save_with_format(&face_path, ImageFormat::Png)
        .expect("save face");

    let prepared = prepare_user_face(
        &face_path,
        YtCanvasAspect::Landscape16x9,
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
    )
    .expect("missing models must degrade gracefully");

    assert!(prepared.metadata.used_oval_fallback);
    assert!(
        prepared
            .warnings
            .contains(&YtFaceWarning::CutoutModelMissingFallback)
    );
    assert!(
        prepared
            .warnings
            .contains(&YtFaceWarning::UpscaleModelMissingFallback)
    );
    assert!(prepared.cutout_rgba.height() >= 500);
}

#[test]
fn test_prepare_user_face_honors_cancellation() {
    let temp = TempTestDir::new("face-cancel");
    let (cfg, mm, runtime) = setup_test_runtime_with_models(temp.path(), vec![]);
    let face_path = temp.path().join("face.png");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(120, 140, Rgb([195, 155, 130])))
        .save_with_format(&face_path, ImageFormat::Png)
        .expect("save face");

    let cancel = CancellationToken::new();
    cancel.cancel();
    let err = prepare_user_face(
        &face_path,
        YtCanvasAspect::Landscape16x9,
        &cfg,
        &mm,
        &runtime,
        &cancel,
    )
    .expect_err("cancelled token must fail");
    assert_eq!(err, AppError::ErrCancelled);
}

#[test]
fn test_end_to_end_score_session_and_harmonize_user_face_on_top_frame() {
    let temp = TempTestDir::new("e2e-m4-ai-01");
    let frames_dir = temp.path().join("frames");
    fs::create_dir_all(&frames_dir).expect("create frames dir");

    let frames = vec![
        save_test_frame(&frames_dir, 0, &make_crisp_pattern_image(640, 360, 90)),
        save_test_frame(&frames_dir, 1, &make_crisp_pattern_image(640, 360, 45)),
        save_test_frame(
            &frames_dir,
            2,
            &DynamicImage::ImageRgb8(RgbImage::from_pixel(640, 360, Rgb([5, 5, 5]))),
        ),
    ];

    let mut face_rgb = RgbImage::from_pixel(160, 160, Rgb([10, 10, 10]));
    for y in 24..136 {
        for x in 36..124 {
            face_rgb.put_pixel(x, y, Rgb([215, 170, 145]));
        }
    }
    let face_path = temp.path().join("creator_face.png");
    DynamicImage::ImageRgb8(face_rgb)
        .save_with_format(&face_path, ImageFormat::Png)
        .expect("save creator face");

    let (cfg, mm, runtime) = setup_test_runtime_with_models(
        temp.path(),
        vec![
            (
                DEFAULT_YUNET_MODEL_ID,
                ModelFeature::YtFaceScoring,
                build_synthetic_yunet_onnx_bytes(),
            ),
            (
                "birefnet-lite",
                ModelFeature::RemoveBg,
                build_synthetic_cutout_onnx_bytes(64, None),
            ),
            (
                "realplksr-x2",
                ModelFeature::Upscale,
                build_synthetic_upscale_2x_onnx_bytes(),
            ),
        ],
    );

    let ctx = YtAiContext {
        config_store: &cfg,
        model_manager: &mm,
        ort_runtime: &runtime,
    };
    let cancel = CancellationToken::new();

    let scored = score_session_frames(
        &ctx,
        &frames,
        &YtFrameScoringConfig::default(),
        &cancel,
        None,
    )
    .expect("score session frames");
    assert_eq!(scored.candidates.len(), 2);
    assert_eq!(scored.candidates[0].index, 0);
    assert_eq!(
        runtime.cached_session_count(),
        0,
        "YuNet must be unloaded before next stage"
    );

    let prepared_face =
        prepare_user_face_cutout(&ctx, &face_path, YtCanvasAspect::Landscape16x9, &cancel)
            .expect("prepare face cutout");
    assert!(prepared_face.metadata.upscaled_via_onnx);

    let top_frame_path = &scored.candidates[0].path;
    let out_16x9 = harmonize_user_face_for_frame(
        &prepared_face,
        top_frame_path,
        YtCanvasAspect::Landscape16x9,
        YtFacePlacement::Right,
        &YtFaceHarmonizationConfig::default(),
    )
    .expect("harmonize 16:9");
    assert_eq!(out_16x9.composited_rgb.dimensions(), (1280, 720));
    assert!(out_16x9.blend_rect.x + out_16x9.blend_rect.width <= 1280);

    let out_9x16 = harmonize_user_face_for_frame(
        &prepared_face,
        top_frame_path,
        YtCanvasAspect::Portrait9x16,
        YtFacePlacement::Left,
        &YtFaceHarmonizationConfig::default(),
    )
    .expect("harmonize 9:16");
    assert_eq!(out_9x16.composited_rgb.dimensions(), (720, 1280));
    assert!(out_9x16.blend_rect.y + out_9x16.blend_rect.height <= 1280);
}

#[test]
fn test_thumbnail_slice_has_zero_cross_feature_rust_imports() {
    let slice_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("features")
        .join("thumbnail");
    let forbidden_imports = [
        "crate::features::remove_bg",
        "crate::features::upscale",
        "crate::features::erase_object",
        "crate::features::compress",
        "crate::features::convert",
    ];
    let forbidden_prod_tokens = [".unwrap(", ".expect(", "panic!(", "#[cfg(test)]"];

    let mut checked_files = 0usize;
    for entry in fs::read_dir(&slice_dir).expect("read thumbnail slice dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let source = fs::read_to_string(&path).expect("read rust source");
        checked_files += 1;
        for needle in forbidden_imports {
            assert!(
                !source.contains(needle),
                "cross-feature import '{needle}' found in {}",
                path.display()
            );
        }
        for needle in forbidden_prod_tokens {
            assert!(
                !source.contains(needle),
                "forbidden production token '{needle}' found in {}",
                path.display()
            );
        }
    }
    assert!(
        checked_files >= 7,
        "expected at least 7 thumbnail slice files, checked {checked_files}"
    );
}

#[test]
fn test_prepare_user_face_uniform_opaque_mask_falls_back_to_oval() {
    let temp = TempTestDir::new("face-uniform-opaque");
    let (cfg, mm, runtime) = setup_test_runtime_with_models(
        temp.path(),
        vec![(
            "birefnet-lite",
            ModelFeature::RemoveBg,
            build_synthetic_cutout_onnx_bytes(32, Some(10.0)),
        )],
    );

    let face_path = temp.path().join("face.png");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(200, 240, Rgb([190, 150, 130])))
        .save_with_format(&face_path, ImageFormat::Png)
        .expect("save face");

    let prepared = prepare_user_face(
        &face_path,
        YtCanvasAspect::Landscape16x9,
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
    )
    .expect("uniform opaque mask falls back to oval");

    assert!(
        prepared.metadata.used_oval_fallback,
        "100% opaque uniform mask must trigger oval fallback instead of a hard rectangle"
    );
    assert!(
        prepared
            .warnings
            .contains(&YtFaceWarning::EmptyCutoutMaskFallback)
    );
    assert_eq!(prepared.cutout_rgba.get_pixel(0, 0)[3], 0);
}

#[test]
fn test_prepare_user_face_2x_model_without_x2_id_and_extreme_aspect_capped() {
    let temp = TempTestDir::new("face-2x-extreme");
    // Register 2x upscaler WITHOUT "x2" in its model ID to verify output-driven scale detection.
    let (cfg, mm, runtime) = setup_test_runtime_with_models(
        temp.path(),
        vec![(
            "custom-face-sr",
            ModelFeature::Upscale,
            build_synthetic_upscale_2x_onnx_bytes(),
        )],
    );

    // Small 100x120 portrait -> 2x upscaler must output ~200x240 (NOT stretched to 4x = 400x480).
    let small_path = temp.path().join("small.png");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(100, 120, Rgb([195, 155, 130])))
        .save_with_format(&small_path, ImageFormat::Png)
        .expect("save small");

    let prepared_small = prepare_user_face(
        &small_path,
        YtCanvasAspect::Landscape16x9,
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
    )
    .expect("prepare small with custom-face-sr");
    assert!(prepared_small.metadata.upscaled_via_onnx);
    assert_eq!(
        prepared_small.cutout_rgba.dimensions(),
        (200, 240),
        "2x model without 'x2' in ID must not be stretched to 4x"
    );

    // Extreme-aspect 2400x300 photo -> output must stay bounded <= 1280px max edge (Review Focus #2/#3).
    let wide_path = temp.path().join("wide.png");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(2400, 300, Rgb([195, 155, 130])))
        .save_with_format(&wide_path, ImageFormat::Png)
        .expect("save wide");

    let prepared_wide = prepare_user_face(
        &wide_path,
        YtCanvasAspect::Landscape16x9,
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
    )
    .expect("prepare wide face");
    assert!(
        prepared_wide.cutout_rgba.width() <= 1280 && prepared_wide.cutout_rgba.height() <= 1280,
        "working face cutout must be capped to <= 1280px, got {:?}",
        prepared_wide.cutout_rgba.dimensions()
    );
}

#[test]
fn test_prepare_user_face_static_large_upscaler_does_not_crash() {
    let temp = TempTestDir::new("face-static-640");
    // Static 640x640 -> 640x640 Identity/Resize-like ONNX model (> 512px static input).
    let mut graph = Vec::new();
    let mut node = Vec::new();
    push_len_delimited(&mut node, 1, b"input");
    push_len_delimited(&mut node, 2, b"output");
    push_len_delimited(&mut node, 4, b"Identity");
    push_len_delimited(&mut graph, 1, &node);
    push_len_delimited(&mut graph, 2, b"static_640_sr");
    push_len_delimited(
        &mut graph,
        11,
        &encode_value_info("input", &[1, 3, 640, 640]),
    );
    push_len_delimited(
        &mut graph,
        12,
        &encode_value_info("output", &[1, 3, 640, 640]),
    );
    let mut opset = Vec::new();
    push_varint_field(&mut opset, 2, 11);
    let mut model = Vec::new();
    push_varint_field(&mut model, 1, 7);
    push_len_delimited(&mut model, 7, &graph);
    push_len_delimited(&mut model, 8, &opset);

    let (cfg, mm, runtime) = setup_test_runtime_with_models(
        temp.path(),
        vec![("static-640-sr", ModelFeature::Upscale, model)],
    );
    let face_path = temp.path().join("face.png");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(120, 120, Rgb([200, 160, 130])))
        .save_with_format(&face_path, ImageFormat::Png)
        .expect("save face");

    let prepared = prepare_user_face(
        &face_path,
        YtCanvasAspect::Landscape16x9,
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
    )
    .expect("static 640x640 upscaler must not fail with shape mismatch");
    assert!(prepared.metadata.upscaled_via_onnx);
    assert!(prepared.cutout_rgba.width() <= 1280 && prepared.cutout_rgba.height() <= 1280);
}

#[test]
fn test_score_and_rank_frames_uses_consistent_weights_on_yunet_runtime_failure() {
    let temp = TempTestDir::new("scoring-yunet-fail");
    let frames_dir = temp.path().join("frames");
    fs::create_dir_all(&frames_dir).expect("create frames dir");
    let frames = vec![
        save_test_frame(&frames_dir, 0, &make_crisp_pattern_image(320, 180, 90)),
        save_test_frame(&frames_dir, 1, &make_crisp_pattern_image(320, 180, 50)),
    ];

    // Invalid YuNet graph returning only 1 output instead of 12 -> triggers YuNetRuntimeFallback.
    let (cfg, mm, runtime) = setup_test_runtime_with_models(
        temp.path(),
        vec![(
            DEFAULT_YUNET_MODEL_ID,
            ModelFeature::YtFaceScoring,
            build_synthetic_cutout_onnx_bytes(32, Some(0.5)),
        )],
    );

    let result = score_and_rank_frames(
        &frames,
        &YtFrameScoringConfig::default(),
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
        None,
    )
    .expect("broken YuNet graph must fall back cleanly to heuristics");

    assert!(!result.yunet_used);
    assert!(
        result
            .warnings
            .contains(&YtScoringWarning::YuNetRuntimeFallback)
    );
    assert_eq!(result.candidates.len(), 2);
    // Crisp high-contrast frame scored with pure heuristic weights (0.60/0.40) exceeds 0.80.
    assert!(result.candidates[0].composite_score > 0.80);
    assert_eq!(result.candidates[0].index, 0);
}

#[test]
fn test_prepare_user_face_falls_back_to_oval_on_cutout_runtime_error() {
    let temp = TempTestDir::new("face-cutout-fail");
    // Corrupt ONNX bytes trigger a provider load failure on birefnet-lite; prepare_user_face
    // must degrade cleanly to a feathered oval instead of failing /thumbnail.
    let (cfg, mm, runtime) = setup_test_runtime_with_models(
        temp.path(),
        vec![(
            "birefnet-lite",
            ModelFeature::RemoveBg,
            b"not-valid-onnx".to_vec(),
        )],
    );
    let face_path = temp.path().join("face.png");
    DynamicImage::ImageRgb8(RgbImage::from_pixel(600, 600, Rgb([210, 170, 145])))
        .save_with_format(&face_path, ImageFormat::Png)
        .expect("save face");

    let prepared = prepare_user_face(
        &face_path,
        YtCanvasAspect::Landscape16x9,
        &cfg,
        &mm,
        &runtime,
        &CancellationToken::new(),
    )
    .expect("cutout ONNX failure must degrade cleanly to feathered oval");

    assert!(prepared.metadata.used_oval_fallback);
    assert!(
        prepared
            .warnings
            .contains(&YtFaceWarning::CutoutModelMissingFallback)
    );
    assert_eq!(prepared.cutout_rgba.dimensions(), (600, 600));
}
