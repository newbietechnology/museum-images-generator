use image::{Rgb, RgbImage, Rgba, RgbaImage};
use museum_image_generator_lib::commands::thumbnail::{
    enqueue_yt_analyze_job_with_deps, validate_yt_analyze_payload,
};
use museum_image_generator_lib::features::thumbnail::dto::{
    YT_MAX_EXPORT_BYTES, YtAiEditRequest, YtBlueprintFacePlacement, YtBlueprintPlanRequest,
    YtBlueprintTemplateId, YtCanvasAspect, YtChapter, YtColorGrade, YtFaceCutoutMetadata,
    YtFaceHarmonizationConfig, YtFrameHeuristicMetrics, YtMetadata, YtScoredFrame,
    YtThumbnailBlueprint, YtTranscript, YtTranscriptCue, YtTranscriptSource, YtVlmLanguage,
};
use museum_image_generator_lib::features::thumbnail::face_pipeline::PreparedUserFace;
use museum_image_generator_lib::features::thumbnail::face_pipeline::ThumbnailFaceOrtSession;
use museum_image_generator_lib::features::thumbnail::render::render_blueprint_variant;
use museum_image_generator_lib::features::thumbnail::service::YtJobDeps;
use museum_image_generator_lib::features::thumbnail::service::{
    YtSessionStore, generate_video_titles_for_session,
};
use museum_image_generator_lib::features::thumbnail::vlm::{
    build_blueprint_prompts, edit_thumbnail_blueprint_with_ai, generate_video_titles_with_vlm,
    parse_and_normalize_blueprints, plan_thumbnail_blueprints,
};
use museum_image_generator_lib::features::thumbnail::yunet::YuNetFaceSession;
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::job::{JobPayload, JobProgressEvent, JobStatus};
use museum_image_generator_lib::model::provider::{
    CpuInfo, ExecutionProvider, GpuInfo, GpuVendor, HardwareSurvey,
};
use museum_image_generator_lib::model::runtime::{
    RuntimeBackendType, RuntimeChannel, RuntimeFormat, RuntimeManifest, RuntimeManifestEntry,
};
use museum_image_generator_lib::model::settings::PartialAppSettings;
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::job_queue::{JobQueue, ProgressEmitter};
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    NoopModelDownloadEmitter, SystemDiskSpaceChecker,
};
use museum_image_generator_lib::services::ort_runtime::{
    ActiveExecutionProvider, OrtInferenceError, OrtRuntimeConfig, OrtRuntimeCore, OrtSessionFactory,
};
use museum_image_generator_lib::services::runtime_manager::{
    DefaultRuntimeArchiveExtractor, NoopRuntimeDownloadEmitter, RuntimeManager,
    RuntimeManagerDependencies,
};
use museum_image_generator_lib::services::sidecar_yt::{
    SidecarKind, SidecarOutput, SidecarRunOptions, YtSidecarRunner,
};
use museum_image_generator_lib::services::vlm_runtime::{
    VlmProcessInvocation, VlmProcessOutput, VlmProcessRunner, VlmRuntimeCore,
};
use std::collections::BTreeMap;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig_{prefix}_{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Clone)]
struct ScriptedVlmRunner {
    prompts: Arc<Mutex<Vec<String>>>,
    responses: Arc<Mutex<Vec<String>>>,
}

impl ScriptedVlmRunner {
    fn new(responses: Vec<&str>) -> Self {
        Self {
            prompts: Arc::new(Mutex::new(Vec::new())),
            responses: Arc::new(Mutex::new(
                responses.into_iter().map(str::to_string).collect(),
            )),
        }
    }
}

impl VlmProcessRunner for ScriptedVlmRunner {
    fn run(
        &self,
        invocation: VlmProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<VlmProcessOutput, AppError>> + Send>> {
        let prompts = Arc::clone(&self.prompts);
        let responses = Arc::clone(&self.responses);
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(AppError::ErrCancelled);
            }
            if let Some(p) = invocation
                .args
                .windows(2)
                .find(|w| w[0] == "-p")
                .map(|w| w[1].clone())
            {
                prompts.lock().expect("lock prompts").push(p);
            }
            let stdout = {
                let mut guard = responses.lock().expect("lock responses");
                if guard.is_empty() {
                    "{}".to_string()
                } else {
                    guard.remove(0)
                }
            };
            Ok(VlmProcessOutput {
                status_code: 0,
                stdout,
                stderr: String::new(),
            })
        })
    }
}

fn setup_vlm_runtime(
    root: &Path,
    responses: Vec<&str>,
) -> (VlmRuntimeCore<ScriptedVlmRunner>, Arc<ScriptedVlmRunner>) {
    let models_dir = root.join("models");
    let runtimes_dir = root.join("runtimes");
    fs::create_dir_all(&models_dir).expect("create models dir");
    fs::create_dir_all(&runtimes_dir).expect("create runtimes dir");

    fs::write(models_dir.join("smolvlm-500m-instruct.gguf"), b"GGUF").expect("write model");
    fs::write(
        models_dir.join("smolvlm-500m-instruct.mmproj.gguf"),
        b"MMPROJ",
    )
    .expect("write mmproj");

    let pack_dir = runtimes_dir.join("llama-cpp-cpu-win-x64").join("b13718");
    fs::create_dir_all(&pack_dir).expect("create pack dir");
    let server = pack_dir.join("llama-server.exe");
    fs::write(&server, b"srv").expect("write srv");
    fs::write(pack_dir.join("llama-mtmd-cli.exe"), b"mtmd").expect("write mtmd");
    fs::write(pack_dir.join("llama-cli.exe"), b"cli").expect("write cli");

    let registry = serde_json::json!({
        "runtimes": {
            "llama-cpp-cpu-win-x64": {
                "runtime_id": "llama-cpp-cpu-win-x64",
                "version": "b13718",
                "channel": "stable",
                "installed_dir": pack_dir.to_string_lossy(),
                "entrypoint_path": server.to_string_lossy(),
                "sha256": "a".repeat(64),
                "size_bytes": 1024
            }
        }
    });
    fs::write(
        runtimes_dir.join("installed_runtimes.json"),
        serde_json::to_string_pretty(&registry).expect("json"),
    )
    .expect("write registry");

    let config = ConfigStore::with_defaults(root.join("settings.json"));
    let mut active = BTreeMap::new();
    active.insert("gguf".to_string(), "llama-cpp-cpu-win-x64".to_string());
    config
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Cpu),
            model_storage_dir: Some(Some(models_dir.to_string_lossy().into_owned())),
            active_runtimes: Some(active),
            ..PartialAppSettings::default()
        })
        .expect("update config");

    let manifest = RuntimeManifest {
        manifest_version: 2,
        updated_at: "2026-12-26T10:00:00Z".to_string(),
        runtimes: vec![RuntimeManifestEntry {
            id: "llama-cpp-cpu-win-x64".to_string(),
            name: "CPU llama.cpp".to_string(),
            format: RuntimeFormat::Gguf,
            backend_type: RuntimeBackendType::Cpu,
            channel: RuntimeChannel::Stable,
            version: "b13718".to_string(),
            description: "CPU".to_string(),
            release_notes: "notes".to_string(),
            url: "https://example.com/cpu.zip".to_string(),
            sha256: "a".repeat(64),
            size_bytes: 1024,
            license: "MIT".to_string(),
            archive_filename: "cpu.zip".to_string(),
            entrypoint_binary: "llama-server.exe".to_string(),
            required_simd: vec!["x86_64".to_string()],
            min_vram_mb: 0,
        }],
    };

    let hw = HardwareSurvey {
        os: "windows".to_string(),
        cpu: CpuInfo {
            name: "CPU".to_string(),
            arch: "x86_64".to_string(),
            logical_cores: 8,
            simd_features: vec!["x86_64".to_string(), "avx2".to_string()],
            compatible: true,
        },
        ram_mb: Some(16_384),
        vram_mb: Some(0),
        gpus: vec![GpuInfo {
            name: "None".to_string(),
            vendor: GpuVendor::Software,
            vram_mb: Some(0),
            hardware_accelerated: false,
            adapter_index: None,
        }],
        directml_available: false,
        recommended_provider: ExecutionProvider::Cpu,
    };

    let model_manager = ModelManager::new(
        config.clone(),
        models_dir,
        Arc::new(NoopModelDownloadEmitter),
    );
    let runtime_manager = RuntimeManager::with_dependencies(
        runtimes_dir,
        RuntimeManagerDependencies {
            manifest_override: Some(manifest),
            hardware_override: Some(hw),
            disk_checker: Arc::new(SystemDiskSpaceChecker),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );
    let runner = Arc::new(ScriptedVlmRunner::new(responses));
    let vlm =
        VlmRuntimeCore::with_runner(config, model_manager, runtime_manager, Arc::clone(&runner));
    (vlm, runner)
}

fn sample_metadata() -> YtMetadata {
    YtMetadata {
        id: "dQw4w9WgXcQ".to_string(),
        title: "Review Kamera Mirrorless Murah Terbaik 2026".to_string(),
        description: "Perbandingan lengkap kamera mirrorless entry-level untuk kreator pemula."
            .to_string(),
        duration_sec: 720,
        chapters: vec![
            YtChapter {
                title: "Unboxing & Desain".to_string(),
                start_time_sec: 0.0,
                end_time_sec: 120.0,
            },
            YtChapter {
                title: "Tes Low Light".to_string(),
                start_time_sec: 120.0,
                end_time_sec: 420.0,
            },
        ],
        captions_available: true,
        caption_languages: vec!["id".to_string()],
        thumbnails: Vec::new(),
    }
}

fn sample_transcript() -> YtTranscript {
    YtTranscript {
        language: Some("id".to_string()),
        source: YtTranscriptSource::Captions,
        cues: vec![YtTranscriptCue {
            start_sec: 5.0,
            end_sec: 12.0,
            text: "Kamera ini harganya di bawah lima juta tapi hasilnya tajam banget.".to_string(),
        }],
        full_text: "Kamera ini harganya di bawah lima juta tapi hasilnya tajam banget.".to_string(),
    }
}

fn create_scored_frames(dir: &Path, count: usize) -> Vec<YtScoredFrame> {
    (0..count)
        .map(|i| {
            let path = dir.join(format!("frame_{i}.png"));
            let color = Rgb([
                ((i * 40 + 30) % 255) as u8,
                ((i * 60 + 80) % 255) as u8,
                ((i * 80 + 120) % 255) as u8,
            ]);
            RgbImage::from_pixel(640, 360, color)
                .save(&path)
                .expect("save frame");
            YtScoredFrame {
                index: i,
                path,
                timestamp_sec: (i as f64) * 15.0,
                width: 640,
                height: 360,
                heuristics: YtFrameHeuristicMetrics {
                    laplacian_variance: 150.0,
                    sharpness_score: 0.85,
                    mean_luminance: 0.5,
                    luminance_std: 0.2,
                    exposure_score: 0.9,
                    contrast_score: 0.8,
                    rejected_as_transition: false,
                },
                faces: Vec::new(),
                face_score: 0.7,
                composite_score: 0.85 - (i as f32 * 0.05),
            }
        })
        .collect()
}

#[test]
fn builds_blueprint_prompt_with_custom_instructions_and_bounded_context() {
    let dir = TempDirGuard::new("prompt_test");
    let frames = create_scored_frames(dir.path(), 3);
    let mut meta = sample_metadata();
    meta.description = "Detail sangat panjang ".repeat(400);

    let req = YtBlueprintPlanRequest {
        metadata: meta,
        transcript: sample_transcript(),
        candidates: frames,
        custom_instructions: "Gunakan gaya dramatis warna kuning neon".to_string(),
        output_count: 5,
        language: YtVlmLanguage::Id,
        has_custom_face: true,
        model_id: None,
    };

    let (sys, user) = build_blueprint_prompts(&req);
    assert!(sys.contains("valid JSON only"));
    assert!(user.contains("Gunakan gaya dramatis warna kuning neon"));
    assert!(user.contains("Requested Variants: 5"));
    assert!(user.contains("Language: \"id\""));
    assert!(user.contains("Custom User Face Provided: true"));
    assert!(user.len() < 4500, "context snippet must stay bounded");
}

#[test]
fn parses_and_normalizes_1_to_10_blueprints_from_fenced_vlm_json() {
    let raw = r##"
Here are your concepts:
```json
{
  "concepts": [
    {
      "frame_index": 99,
      "headline": "KAMERA 5 JUTA GILA!",
      "template_id": "bold_left",
      "face_placement": "right",
      "color_grade": "high_contrast",
      "accent_hex": "#FFCC00"
    },
    {
      "frame_index": 1,
      "headline": "TAJAM DI GELAP",
      "template_id": "split_reaction",
      "face_placement": "left",
      "color_grade": "cinematic_warm",
      "accent_hex": "not-a-hex"
    }
  ]
}
```
"##;

    let parsed = parse_and_normalize_blueprints(
        raw,
        5,
        3,
        false,
        "Review Kamera Mirrorless",
        YtVlmLanguage::Id,
    )
    .expect("should parse and pad to requested 5");

    assert_eq!(parsed.len(), 5);
    assert_eq!(parsed[0].frame_index, 2, "frame_index clamped to max 2");
    assert_eq!(parsed[0].headline, "KAMERA 5 JUTA GILA!");
    assert_eq!(parsed[0].template_id, YtBlueprintTemplateId::BoldLeft);
    assert_eq!(
        parsed[0].face_placement,
        YtBlueprintFacePlacement::None,
        "has_custom_face=false must clear face_placement"
    );
    assert_eq!(parsed[0].accent_hex, "#FFCC00");
    assert!(
        parsed[1].accent_hex.starts_with('#') && parsed[1].accent_hex.len() == 7,
        "invalid hex must normalize to #RRGGBB"
    );

    let single =
        parse_and_normalize_blueprints(raw, 1, 3, true, "Review Kamera", YtVlmLanguage::En)
            .expect("should truncate to 1");
    assert_eq!(single.len(), 1);
    assert_eq!(single[0].face_placement, YtBlueprintFacePlacement::Right);
}

#[tokio::test]
async fn plans_multimodal_blueprints_for_id_and_en_with_custom_instructions_and_immediate_unload() {
    let dir = TempDirGuard::new("plan_vlm");
    let frames = create_scored_frames(dir.path(), 4);
    let (vlm, runner) = setup_vlm_runtime(
        dir.path(),
        vec![
            r##"{"concepts":[{"frame_index":0,"headline":"WAJIB PUNYA!","template_id":"bold_left","face_placement":"right","color_grade":"vibrant","accent_hex":"#FACC15"},{"frame_index":2,"headline":"HASIL TAJAM!","template_id":"center_drama","face_placement":"left","color_grade":"cool_tech","accent_hex":"#38BDF8"},{"frame_index":1,"headline":"CUMA 5 JUTA","template_id":"bold_right","face_placement":"left","color_grade":"high_contrast","accent_hex":"#F97316"}]}"##,
        ],
    );

    let res = plan_thumbnail_blueprints(
        &vlm,
        &YtBlueprintPlanRequest {
            metadata: sample_metadata(),
            transcript: sample_transcript(),
            candidates: frames,
            custom_instructions: "Fokus harga terjangkau".to_string(),
            output_count: 3,
            language: YtVlmLanguage::Id,
            has_custom_face: true,
            model_id: None,
        },
        &CancellationToken::new(),
    )
    .await
    .expect("blueprint plan ok");

    assert!(res.used_vlm);
    assert_eq!(res.concepts.len(), 3);
    assert_eq!(res.concepts[0].headline, "WAJIB PUNYA!");
    assert_eq!(res.concepts[1].color_grade, YtColorGrade::CoolTech);
    assert_eq!(vlm.active_sessions(), 0, "VLM must unload immediately");
    assert!(runner.prompts.lock().expect("lock")[0].contains("Fokus harga terjangkau"));
}

#[tokio::test]
async fn edit_with_ai_mutates_blueprint_for_16x9_and_9x16_and_renders_under_2mb() {
    let dir = TempDirGuard::new("edit_ai");
    let preview = dir.path().join("preview.png");
    RgbImage::from_pixel(1280, 720, Rgb([30, 60, 120]))
        .save(&preview)
        .expect("save preview");

    let (vlm, runner) = setup_vlm_runtime(
        dir.path(),
        vec![
            r##"{"frame_index":0,"headline":"STOP BELI MAHAL!","template_id":"center_drama","face_placement":"left","color_grade":"high_contrast","accent_hex":"#EF4444"}"##,
        ],
    );

    let current = YtThumbnailBlueprint {
        frame_index: 0,
        headline: "KAMERA MURAH".to_string(),
        template_id: YtBlueprintTemplateId::BoldLeft,
        face_placement: YtBlueprintFacePlacement::Right,
        color_grade: YtColorGrade::Vibrant,
        accent_hex: "#FACC15".to_string(),
    };

    let edited = edit_thumbnail_blueprint_with_ai(
        &vlm,
        &YtAiEditRequest {
            session_id: "sess-1".to_string(),
            blueprint: current,
            preview_path: Some(preview.clone()),
            instruction: "Buat lebih kontras untuk Shorts 9:16".to_string(),
            aspect_ratio: YtCanvasAspect::Portrait9x16,
            language: YtVlmLanguage::Id,
            has_custom_face: true,
            model_id: None,
        },
        Some("Review kamera murah"),
        &CancellationToken::new(),
    )
    .await
    .expect("edit with AI ok");

    assert_eq!(edited.blueprint.headline, "STOP BELI MAHAL!");
    assert_eq!(
        edited.blueprint.template_id,
        YtBlueprintTemplateId::CenterDrama
    );
    assert_eq!(edited.blueprint.color_grade, YtColorGrade::HighContrast);
    assert_eq!(edited.width, 720);
    assert_eq!(edited.height, 1280);
    assert!(runner.prompts.lock().expect("lock")[0].contains("9:16"));
    assert_eq!(vlm.active_sessions(), 0);
}

#[tokio::test]
async fn generate_video_titles_returns_3_to_5_unique_titles_in_id_and_en() {
    let dir = TempDirGuard::new("titles_vlm");
    let (vlm, _) = setup_vlm_runtime(
        dir.path(),
        vec![
            r#"{"titles":["Kamera 5 Juta Terbaik 2026!","Kamera 5 Juta Terbaik 2026!","Jangan Beli Kamera Sebelum Nonton Ini","Tes Low Light Kamera Murah: Bikin Kaget!","Review Jujur Mirrorless Entry-Level"]}"#,
        ],
    );

    let titles = generate_video_titles_with_vlm(
        &vlm,
        "Review Kamera Mirrorless Murah Terbaik 2026",
        "Kamera entry level tajam di low light",
        "CUMA 5 JUTA!",
        YtVlmLanguage::Id,
        None,
        &CancellationToken::new(),
    )
    .await
    .expect("titles generated");

    assert!((3..=5).contains(&titles.len()), "got {:?}", titles);
    assert_eq!(titles[0], "Kamera 5 Juta Terbaik 2026!");
    assert_eq!(titles.len(), 4, "duplicate title must be deduplicated");
    assert_eq!(vlm.active_sessions(), 0);
}

#[test]
fn render_blueprint_variant_outputs_exact_16x9_and_9x16_under_2mb_with_harmonized_face() {
    let dir = TempDirGuard::new("render_variant");
    let frame_path = dir.path().join("frame.png");
    let mut bg = RgbImage::new(1280, 720);
    for (x, y, px) in bg.enumerate_pixels_mut() {
        *px = Rgb([((x / 5) % 255) as u8, ((y / 3) % 255) as u8, 120]);
    }
    bg.save(&frame_path).expect("save bg");

    let face_rgba = RgbaImage::from_pixel(240, 320, Rgba([210, 165, 135, 255]));
    let prepared_face = PreparedUserFace {
        cutout_rgba: face_rgba,
        metadata: YtFaceCutoutMetadata {
            source_width: 240,
            source_height: 320,
            cutout_width: 240,
            cutout_height: 320,
            cutout_model_id: None,
            cutout_provider: None,
            used_oval_fallback: true,
            upscaled_via_onnx: false,
            upscale_model_id: None,
            upscale_provider: None,
        },
        warnings: Vec::new(),
    };

    let blueprint = YtThumbnailBlueprint {
        frame_index: 0,
        headline: "WAJIB TONTON!".to_string(),
        template_id: YtBlueprintTemplateId::BoldLeft,
        face_placement: YtBlueprintFacePlacement::Right,
        color_grade: YtColorGrade::Vibrant,
        accent_hex: "#FACC15".to_string(),
    };

    let out_16x9 = dir.path().join("variant_16x9.jpg");
    let v16 = render_blueprint_variant(
        &frame_path,
        &blueprint,
        YtCanvasAspect::Landscape16x9,
        Some(&prepared_face),
        &YtFaceHarmonizationConfig::default(),
        &out_16x9,
        0,
    )
    .expect("render 16:9");
    assert_eq!((v16.width, v16.height), (1280, 720));
    assert_eq!(v16.aspect_ratio, "16:9");
    assert!((v16.size_bytes as usize) < YT_MAX_EXPORT_BYTES);
    assert!(out_16x9.is_file());
    let bg_16 = v16
        .background_path
        .as_deref()
        .expect("16:9 variant with face should emit background_path");
    let face_16 = v16
        .face_layer_path
        .as_deref()
        .expect("16:9 variant with face should emit face_layer_path");
    assert!(std::path::Path::new(bg_16).is_file());
    assert!(std::path::Path::new(face_16).is_file());

    let out_9x16 = dir.path().join("variant_9x16.jpg");
    let v9 = render_blueprint_variant(
        &frame_path,
        &blueprint,
        YtCanvasAspect::Portrait9x16,
        Some(&prepared_face),
        &YtFaceHarmonizationConfig::default(),
        &out_9x16,
        1,
    )
    .expect("render 9:16");
    assert_eq!((v9.width, v9.height), (720, 1280));
    assert_eq!(v9.aspect_ratio, "9:16");
    assert!((v9.size_bytes as usize) < YT_MAX_EXPORT_BYTES);
    assert!(out_9x16.is_file());

    let out_no_face = dir.path().join("variant_no_face.jpg");
    let v_no_face = render_blueprint_variant(
        &frame_path,
        &blueprint,
        YtCanvasAspect::Landscape16x9,
        None,
        &YtFaceHarmonizationConfig::default(),
        &out_no_face,
        2,
    )
    .expect("render without face");
    assert!(v_no_face.background_path.is_none());
    assert!(v_no_face.face_layer_path.is_none());
}

#[tokio::test]
async fn session_store_evicts_oldest_entries_beyond_cap_and_serves_generate_video_titles() {
    let dir = TempDirGuard::new("session_store");
    let (vlm, _) = setup_vlm_runtime(
        dir.path(),
        vec![r#"{"titles":["Title One","Title Two","Title Three"]}"#],
    );
    let store = YtSessionStore::with_capacity(2);
    store.insert_context(
        "sess-1",
        sample_metadata(),
        "ctx 1".to_string(),
        YtVlmLanguage::En,
        false,
    );
    store.insert_context(
        "sess-2",
        sample_metadata(),
        "ctx 2".to_string(),
        YtVlmLanguage::En,
        false,
    );
    store.insert_context(
        "sess-3",
        sample_metadata(),
        "ctx 3".to_string(),
        YtVlmLanguage::En,
        false,
    );

    assert!(
        store.get("sess-1").is_none(),
        "oldest session must be evicted"
    );
    assert!(store.get("sess-2").is_some());
    assert!(store.get("sess-3").is_some());

    let titles = generate_video_titles_for_session(
        &store,
        &vlm,
        "sess-3",
        "BEST CAMERA",
        "en",
        &CancellationToken::new(),
    )
    .await
    .expect("titles for active session");
    assert_eq!(titles, vec!["Title One", "Title Two", "Title Three"]);

    let missing = generate_video_titles_for_session(
        &store,
        &vlm,
        "sess-1",
        "BEST CAMERA",
        "en",
        &CancellationToken::new(),
    )
    .await
    .expect_err("evicted session must return ErrValidation");
    assert!(matches!(missing, AppError::ErrValidation(_)));
}

struct CollectingEmitter {
    events: Arc<Mutex<Vec<JobProgressEvent>>>,
}

impl ProgressEmitter for CollectingEmitter {
    fn emit_progress(&self, event: JobProgressEvent) {
        self.events.lock().expect("lock events").push(event);
    }
}

struct UnusedSidecarRunner;

impl YtSidecarRunner for UnusedSidecarRunner {
    fn run_ytdlp<'a>(
        &'a self,
        _args: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        Box::pin(async { Err(AppError::ErrYtUnavailable("unused in ai_edit".to_string())) })
    }

    fn run_sidecar<'a>(
        &'a self,
        _kind: SidecarKind,
        _args: &'a [String],
        _options: SidecarRunOptions,
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        Box::pin(async { Err(AppError::ErrYtUnavailable("unused in ai_edit".to_string())) })
    }
}

struct UnusedOrtSession;
impl YuNetFaceSession for UnusedOrtSession {
    fn detect_faces(
        &mut self,
        _img: &image::DynamicImage,
        _score_threshold: f32,
        _nms_iou: f32,
    ) -> Result<
        Vec<museum_image_generator_lib::features::thumbnail::dto::YtFaceBox>,
        OrtInferenceError,
    > {
        Err(OrtInferenceError::Execution("unused".to_string()))
    }
}
impl ThumbnailFaceOrtSession for UnusedOrtSession {
    fn run_face_cutout(
        &mut self,
        _img: &image::DynamicImage,
        _is_birefnet: bool,
    ) -> Result<Vec<u8>, OrtInferenceError> {
        Err(OrtInferenceError::Execution("unused".to_string()))
    }
    fn run_face_upscale(&mut self, _tile: &RgbImage) -> Result<RgbImage, OrtInferenceError> {
        Err(OrtInferenceError::Execution("unused".to_string()))
    }
}

struct UnusedOrtFactory;
impl OrtSessionFactory for UnusedOrtFactory {
    type Session = UnusedOrtSession;
    fn directml_supported(&self) -> bool {
        false
    }
    fn create_session(
        &self,
        _model_path: &Path,
        _provider: ActiveExecutionProvider,
        _config: &OrtRuntimeConfig,
    ) -> Result<Self::Session, String> {
        Err("unused".to_string())
    }
}

#[tokio::test]
async fn enqueue_yt_analyze_ai_edit_job_updates_blueprint_and_emits_ai_editing_stage() {
    let dir = TempDirGuard::new("yt_job_ai_edit");
    let frame = dir.path().join("source.png");
    RgbImage::from_pixel(1280, 720, Rgb([45, 90, 140]))
        .save(&frame)
        .expect("save frame");

    let (vlm, _) = setup_vlm_runtime(
        dir.path(),
        vec![
            r##"{"frame_index":0,"headline":"EDITED BY AI!","template_id":"bold_right","face_placement":"none","color_grade":"cool_tech","accent_hex":"#38BDF8"}"##,
        ],
    );

    let config = ConfigStore::with_defaults(dir.path().join("settings2.json"));
    let model_manager = ModelManager::new(
        config.clone(),
        dir.path().join("models"),
        Arc::new(NoopModelDownloadEmitter),
    );
    let ort_runtime = OrtRuntimeCore::with_factory(
        config.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        UnusedOrtFactory,
    );
    let store = YtSessionStore::default();
    store.insert_context(
        "sess-job",
        sample_metadata(),
        "context".to_string(),
        YtVlmLanguage::En,
        false,
    );

    let mut opts = serde_json::Map::new();
    opts.insert("mode".to_string(), serde_json::json!("ai_edit"));
    opts.insert("session_id".to_string(), serde_json::json!("sess-job"));
    opts.insert(
        "instruction".to_string(),
        serde_json::json!("Make headline bold blue"),
    );
    opts.insert("aspect_ratio".to_string(), serde_json::json!("16:9"));
    opts.insert(
        "preview_path".to_string(),
        serde_json::json!(frame.to_string_lossy()),
    );
    opts.insert(
        "blueprint".to_string(),
        serde_json::json!({
            "frame_index": 0,
            "headline": "OLD HEADLINE",
            "template_id": "bold_left",
            "face_placement": "none",
            "color_grade": "vibrant",
            "accent_hex": "#FACC15"
        }),
    );

    let payload = JobPayload {
        inputs: Vec::new(),
        output_dir: None,
        options: opts,
    };
    validate_yt_analyze_payload(&payload).expect("valid ai_edit payload");

    let mut bad_opts = payload.options.clone();
    bad_opts.insert("session_id".to_string(), serde_json::json!("../../escaped"));
    let bad_payload = JobPayload {
        inputs: Vec::new(),
        output_dir: None,
        options: bad_opts,
    };
    assert!(
        matches!(
            validate_yt_analyze_payload(&bad_payload),
            Err(AppError::ErrValidation(_))
        ),
        "path-traversal session_id must be rejected"
    );

    let queue = JobQueue::new(1);
    let events = Arc::new(Mutex::new(Vec::new()));
    let emitter = Arc::new(CollectingEmitter {
        events: Arc::clone(&events),
    });

    let handle = enqueue_yt_analyze_job_with_deps(
        &queue,
        payload,
        emitter,
        YtJobDeps::<
            _,
            _,
            _,
            _,
            museum_image_generator_lib::services::whisper_runtime::LocalWhisperProcessRunner,
            museum_image_generator_lib::services::sd_runtime::LocalSdProcessRunner,
        > {
            cache_dir: dir.path().join("cache"),
            sidecar_runner: Arc::new(UnusedSidecarRunner),
            disk_checker: Arc::new(SystemDiskSpaceChecker),
            config_store: config,
            model_manager,
            ort_runtime,
            vlm_runtime: vlm,
            whisper_runtime: None,
            sd_runtime: None,
            session_store: store,
        },
    )
    .expect("enqueue ai_edit job");

    for _ in 0..80 {
        let done = events
            .lock()
            .expect("lock events")
            .iter()
            .any(|ev| ev.job_id == handle.job_id && ev.status.is_terminal());
        if done {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let collected = events.lock().expect("lock events");
    let has_ai_stage = collected.iter().any(|ev| ev.message_key == "ai_editing");
    assert!(has_ai_stage, "expected ai_editing progress stage");
    let terminal = collected
        .iter()
        .find(|ev| ev.job_id == handle.job_id && ev.status == JobStatus::Completed)
        .expect("expected Completed event");
    let res = terminal.result.as_ref().expect("result payload");
    assert_eq!(res["blueprint"]["headline"], "EDITED BY AI!");
    let out_path = PathBuf::from(res["output_path"].as_str().expect("output_path"));
    assert!(out_path.is_file());
    assert!((res["size_bytes"].as_u64().expect("size_bytes") as usize) < YT_MAX_EXPORT_BYTES);
}
