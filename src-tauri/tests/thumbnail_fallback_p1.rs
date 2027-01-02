use image::{DynamicImage, Rgb, RgbImage};
use museum_image_generator_lib::commands::thumbnail::enqueue_yt_analyze_job_with_deps;
use museum_image_generator_lib::features::thumbnail::dto::{
    WARNING_GENERATIVE_UNAVAILABLE_FALLBACK, WARNING_VLM_MISSING_HEURISTIC_FALLBACK,
    YT_MAX_EXPORT_BYTES, YtBlueprintFacePlacement, YtBlueprintPlanRequest, YtBlueprintTemplateId,
    YtCanvasAspect, YtChapter, YtColorGrade, YtFaceBox, YtFrameHeuristicMetrics, YtMetadata,
    YtScoredFrame, YtThumbnailBlueprint, YtTranscript, YtTranscriptSource, YtVlmLanguage,
};
use museum_image_generator_lib::features::thumbnail::face_pipeline::ThumbnailFaceOrtSession;
use museum_image_generator_lib::features::thumbnail::render::{
    build_generative_prompt, finalize_generated_variant,
};
use museum_image_generator_lib::features::thumbnail::service::{
    YtJobDeps, YtSessionStore, generate_video_titles_for_session,
};
use museum_image_generator_lib::features::thumbnail::vlm::{
    plan_heuristic_blueprints, plan_thumbnail_blueprints,
};
use museum_image_generator_lib::features::thumbnail::yunet::YuNetFaceSession;
use museum_image_generator_lib::model::catalog::{
    ModelFeature, ModelFormat, ModelManifest, ModelManifestEntry,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::job::{JobPayload, JobProgressEvent, JobStatus};
use museum_image_generator_lib::model::provider::{
    CpuInfo, ExecutionProvider, GpuInfo, GpuVendor, HardwareSurvey,
};
use museum_image_generator_lib::model::runtime::{
    RuntimeBackendType, RuntimeChannel, RuntimeFormat, RuntimeManifest, RuntimeManifestEntry,
};
use museum_image_generator_lib::model::settings::PerformanceProfile;
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::job_queue::{JobQueue, ProgressEmitter};
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    DiskSpaceChecker, NoopModelDownloadEmitter,
};
use museum_image_generator_lib::services::model_manager::manifest::write_manifest_cache;
use museum_image_generator_lib::services::ort_runtime::{
    ActiveExecutionProvider, OrtInferenceError, OrtRuntimeConfig, OrtRuntimeCore, OrtSessionFactory,
};
use museum_image_generator_lib::services::runtime_manager::{
    DefaultRuntimeArchiveExtractor, INSTALLED_RUNTIMES_FILENAME, NoopRuntimeDownloadEmitter,
    RuntimeManager, RuntimeManagerDependencies,
};
use museum_image_generator_lib::services::sd_runtime::{
    LocalSdProcessRunner, MAX_SD_VRAM_BUDGET_MB, SdGenerateRequest, SdProcessInvocation,
    SdProcessOutput, SdProcessRunner, SdRuntimeCore, compute_sd_budget,
    resolve_flux_companion_paths,
};
use museum_image_generator_lib::services::sidecar_yt::{
    SidecarKind, SidecarOutput, SidecarRunOptions, YT_SESSIONS_SUBDIR, YtSidecarRunner,
};
use museum_image_generator_lib::services::vlm_runtime::{
    VlmProcessInvocation, VlmProcessOutput, VlmProcessRunner, VlmRuntimeCore,
};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-m4ai03-{prefix}-{}", Uuid::new_v4()));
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

struct GenerousDiskChecker;

impl DiskSpaceChecker for GenerousDiskChecker {
    fn available_bytes(
        &self,
        _dir: &Path,
    ) -> Result<u64, museum_image_generator_lib::model::error::AppError> {
        Ok(100 * 1024 * 1024 * 1024)
    }
}

fn mock_gpu_survey() -> HardwareSurvey {
    HardwareSurvey {
        os: "windows".to_string(),
        cpu: CpuInfo {
            name: "Test CPU".to_string(),
            arch: "x86_64".to_string(),
            logical_cores: 8,
            simd_features: vec!["x86_64".to_string(), "avx2".to_string()],
            compatible: true,
        },
        ram_mb: Some(16384),
        vram_mb: Some(6144),
        gpus: vec![GpuInfo {
            name: "Test GPU 6GB".to_string(),
            vendor: GpuVendor::Nvidia,
            vram_mb: Some(6144),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        directml_available: true,
        recommended_provider: ExecutionProvider::DirectMl,
    }
}

fn dummy_runtime_entry(
    id: &str,
    format: RuntimeFormat,
    backend_type: RuntimeBackendType,
    entrypoint_binary: &str,
) -> RuntimeManifestEntry {
    RuntimeManifestEntry {
        id: id.to_string(),
        name: id.to_string(),
        format,
        backend_type,
        channel: RuntimeChannel::Stable,
        version: "1.0.0".to_string(),
        description: "Test pack".to_string(),
        release_notes: "Test".to_string(),
        url: "https://example.com/pack.zip".to_string(),
        sha256: "a".repeat(64),
        size_bytes: 1024,
        license: "MIT".to_string(),
        archive_filename: "pack.zip".to_string(),
        entrypoint_binary: entrypoint_binary.to_string(),
        required_simd: vec!["x86_64".to_string()],
        min_vram_mb: 0,
    }
}

fn install_fake_runtime_packs(runtimes_dir: &Path, entries: &[(&str, &str)]) {
    let mut map = serde_json::Map::new();
    for &(id, binary) in entries {
        let pack_dir = runtimes_dir.join(id).join("1.0.0");
        fs::create_dir_all(&pack_dir).expect("create runtime dir");
        let bin_path = pack_dir.join(binary);
        fs::write(&bin_path, b"fake-binary").expect("write fake binary");
        map.insert(
            id.to_string(),
            serde_json::json!({
                "runtime_id": id,
                "version": "1.0.0",
                "channel": "stable",
                "installed_dir": pack_dir.to_string_lossy(),
                "entrypoint_path": bin_path.to_string_lossy(),
                "sha256": "a".repeat(64),
                "size_bytes": 1024
            }),
        );
    }
    let reg = serde_json::json!({ "version": 1, "runtimes": map });
    fs::write(
        runtimes_dir.join(INSTALLED_RUNTIMES_FILENAME),
        serde_json::to_vec_pretty(&reg).expect("serialize registry"),
    )
    .expect("write installed runtimes");
}

#[test]
fn model_feature_and_runtime_format_support_yt_generative_and_stable_diffusion() {
    assert_eq!(ModelFeature::YtGenerative.as_str(), "yt_generative");
    assert_eq!(
        ModelFeature::parse("yt_generative"),
        Some(ModelFeature::YtGenerative)
    );
    assert_eq!(ModelFeature::parse("yt_transcript"), None);

    assert_eq!(RuntimeFormat::StableDiffusion.as_str(), "stable_diffusion");
    assert_eq!(RuntimeFormat::parse("gguf"), Some(RuntimeFormat::Gguf));
    assert_eq!(RuntimeFormat::parse("whisper"), None);
    assert_eq!(
        RuntimeFormat::parse("stable_diffusion"),
        Some(RuntimeFormat::StableDiffusion)
    );
    assert_eq!(RuntimeFormat::parse("unknown"), None);

    let dir = TempDirGuard::new("rt_active_map");
    install_fake_runtime_packs(
        dir.path(),
        &[
            ("llama-cpp-cpu-win-x64", "llama-cli.exe"),
            ("sd-cpp-vulkan-win-x64", "sd-cli.exe"),
        ],
    );
    let manifest = RuntimeManifest {
        manifest_version: 1,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        runtimes: vec![
            dummy_runtime_entry(
                "llama-cpp-cpu-win-x64",
                RuntimeFormat::Gguf,
                RuntimeBackendType::Cpu,
                "llama-cli.exe",
            ),
            dummy_runtime_entry(
                "sd-cpp-vulkan-win-x64",
                RuntimeFormat::StableDiffusion,
                RuntimeBackendType::Vulkan,
                "sd-cli.exe",
            ),
        ],
    };

    let rt_manager = RuntimeManager::with_dependencies(
        dir.path().to_path_buf(),
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: Some(manifest),
        },
    );

    let mut active_map = BTreeMap::new();
    active_map.insert("gguf".to_string(), "llama-cpp-cpu-win-x64".to_string());
    active_map.insert(
        "stable_diffusion".to_string(),
        "sd-cpp-vulkan-win-x64".to_string(),
    );

    let packs = rt_manager
        .list_runtimes_with_active_map(Some(RuntimeChannel::Stable), &active_map)
        .expect("list runtimes");
    assert_eq!(packs.len(), 2);
    assert!(packs.iter().all(|p| p.is_active));
}

#[derive(Default)]
struct CountingVlmRunner {
    calls: Arc<AtomicUsize>,
}

impl VlmProcessRunner for CountingVlmRunner {
    fn run(
        &self,
        _invocation: VlmProcessInvocation,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<VlmProcessOutput, AppError>> + Send>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {
            Err(AppError::ErrValidation(
                "VLM runner must not be called when model or runtime is missing".to_string(),
            ))
        })
    }
}

fn sample_metadata_with_chapters() -> YtMetadata {
    YtMetadata {
        id: "dQw4w9WgXcQ".to_string(),
        title: "Review Kamera Mirrorless 5 Juta Terbaik Untuk Pemula 2026".to_string(),
        description: "Perbandingan lengkap lensa kit dan low light test.".to_string(),
        duration_sec: 640,
        chapters: vec![
            YtChapter {
                title: "Unboxing dan Desain Bodi".to_string(),
                start_time_sec: 0.0,
                end_time_sec: 120.0,
            },
            YtChapter {
                title: "Tes Low Light Malam Hari".to_string(),
                start_time_sec: 120.0,
                end_time_sec: 360.0,
            },
            YtChapter {
                title: "Kesimpulan Wajib Beli atau Skip".to_string(),
                start_time_sec: 360.0,
                end_time_sec: 640.0,
            },
        ],
        captions_available: false,
        caption_languages: Vec::new(),
        thumbnails: Vec::new(),
    }
}

fn make_scored_frames(dir: &Path, count: usize) -> Vec<YtScoredFrame> {
    (0..count)
        .map(|idx| {
            let p = dir.join(format!("cand_{idx}.jpg"));
            fs::write(&p, b"placeholder").expect("write frame");
            YtScoredFrame {
                index: idx,
                path: p,
                timestamp_sec: (idx as f64) * 15.0,
                width: 1280,
                height: 720,
                heuristics: YtFrameHeuristicMetrics {
                    laplacian_variance: 300.0 - (idx as f32) * 10.0,
                    sharpness_score: 0.9 - (idx as f32) * 0.05,
                    mean_luminance: 130.0,
                    luminance_std: 45.0,
                    exposure_score: 0.88,
                    contrast_score: 0.82,
                    rejected_as_transition: false,
                },
                faces: Vec::new(),
                face_score: 0.6,
                composite_score: 0.9 - (idx as f32) * 0.05,
                is_manual_take: false,
            }
        })
        .collect()
}

fn build_empty_vlm_runtime(dir: &Path) -> (VlmRuntimeCore<CountingVlmRunner>, Arc<AtomicUsize>) {
    let config = ConfigStore::with_defaults(dir.join("settings.json"));
    let models_dir = dir.join("models");
    let runtimes_dir = dir.join("runtimes");
    fs::create_dir_all(&models_dir).expect("models dir");
    fs::create_dir_all(&runtimes_dir).expect("runtimes dir");

    let model_manager = ModelManager::new(
        config.clone(),
        models_dir,
        Arc::new(NoopModelDownloadEmitter),
    );
    let runtime_manager = RuntimeManager::with_dependencies(
        runtimes_dir,
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: None,
        },
    );
    let runner = Arc::new(CountingVlmRunner::default());
    let calls = Arc::clone(&runner.calls);
    (
        VlmRuntimeCore::with_runner(config, model_manager, runtime_manager, runner),
        calls,
    )
}

#[test]
fn heuristic_fallback_generates_1_to_10_distinct_blueprints_from_chapters_title_and_custom_cues() {
    let dir = TempDirGuard::new("heuristic_plan");
    let frames = make_scored_frames(dir.path(), 6);

    for requested in [1usize, 5, 10] {
        let res = plan_heuristic_blueprints(&YtBlueprintPlanRequest {
            metadata: sample_metadata_with_chapters(),
            transcript: YtTranscript::empty(),
            candidates: frames.clone(),
            custom_instructions: "Gaya cinematic warm dengan kontras tinggi".to_string(),
            output_count: requested,
            language: YtVlmLanguage::Id,
            has_custom_face: true,
            model_id: None,
        })
        .expect("heuristic blueprint plan");

        assert!(!res.used_vlm);
        assert_eq!(res.model_id, None);
        assert!(
            res.warnings
                .contains(&WARNING_VLM_MISSING_HEURISTIC_FALLBACK.to_string())
        );
        assert_eq!(res.concepts.len(), requested);
        assert_eq!(res.concepts[0].color_grade, YtColorGrade::CinematicWarm);
        assert!(
            res.concepts
                .iter()
                .all(|c| c.face_placement != YtBlueprintFacePlacement::None)
        );
        if requested >= 3 {
            let unique_headlines: HashSet<&str> =
                res.concepts.iter().map(|c| c.headline.as_str()).collect();
            assert!(
                unique_headlines.len() >= 3,
                "expected distinct chapter/title headlines, got {:?}",
                unique_headlines
            );
            let unique_frames: HashSet<usize> =
                res.concepts.iter().map(|c| c.frame_index).collect();
            assert!(unique_frames.len() >= 3);
        }
    }

    let no_face = plan_heuristic_blueprints(&YtBlueprintPlanRequest {
        metadata: sample_metadata_with_chapters(),
        transcript: YtTranscript::empty(),
        candidates: frames,
        custom_instructions: "cool tech blue vibe".to_string(),
        output_count: 2,
        language: YtVlmLanguage::En,
        has_custom_face: false,
        model_id: None,
    })
    .expect("no-face heuristic plan");
    assert_eq!(no_face.concepts[0].color_grade, YtColorGrade::CoolTech);
    assert!(
        no_face
            .concepts
            .iter()
            .all(|c| c.face_placement == YtBlueprintFacePlacement::None)
    );
}

#[tokio::test]
async fn plan_thumbnail_blueprints_falls_back_when_vlm_model_or_runtime_missing() {
    let dir = TempDirGuard::new("vlm_missing_plan");
    let frames = make_scored_frames(dir.path(), 4);
    let (vlm, calls) = build_empty_vlm_runtime(dir.path());

    let res = plan_thumbnail_blueprints(
        &vlm,
        &YtBlueprintPlanRequest {
            metadata: sample_metadata_with_chapters(),
            transcript: YtTranscript::empty(),
            candidates: frames,
            custom_instructions: String::new(),
            output_count: 4,
            language: YtVlmLanguage::Id,
            has_custom_face: false,
            model_id: None,
        },
        &CancellationToken::new(),
    )
    .await
    .expect("missing VLM must fall back gracefully");

    assert!(!res.used_vlm);
    assert_eq!(res.concepts.len(), 4);
    assert!(
        res.warnings
            .contains(&WARNING_VLM_MISSING_HEURISTIC_FALLBACK.to_string())
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn generate_video_titles_for_session_falls_back_when_vlm_missing() {
    let dir = TempDirGuard::new("vlm_missing_titles");
    let (vlm, calls) = build_empty_vlm_runtime(dir.path());
    let store = YtSessionStore::default();
    store.insert_context(
        "sess-no-vlm",
        sample_metadata_with_chapters(),
        "Tes low light malam hari sangat tajam".to_string(),
        YtVlmLanguage::Id,
        false,
    );

    let id_titles = generate_video_titles_for_session(
        &store,
        &vlm,
        "sess-no-vlm",
        "TES LOW LIGHT",
        "id",
        &CancellationToken::new(),
    )
    .await
    .expect("ID fallback titles");
    assert!((3..=5).contains(&id_titles.len()));
    assert!(
        id_titles
            .iter()
            .all(|t| !t.is_empty() && t.chars().count() <= 100)
    );

    let en_titles = generate_video_titles_for_session(
        &store,
        &vlm,
        "sess-no-vlm",
        "LOW LIGHT TEST",
        "en",
        &CancellationToken::new(),
    )
    .await
    .expect("EN fallback titles");
    assert!((3..=5).contains(&en_titles.len()));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(YtTranscriptSource::Captions.as_str(), "captions");
    assert_eq!(YtTranscriptSource::None.as_str(), "none");
}

#[test]
fn compute_sd_budget_enforces_6gb_vram_with_vae_tiling_and_cpu_offload() {
    assert_eq!(MAX_SD_VRAM_BUDGET_MB, 6144);
    for profile in [
        PerformanceProfile::Eco,
        PerformanceProfile::Balanced,
        PerformanceProfile::Ultra,
    ] {
        let b16 = compute_sd_budget(RuntimeBackendType::Vulkan, profile, 6144, 8, 1280, 720);
        assert!(b16.vram_budget_mb <= MAX_SD_VRAM_BUDGET_MB);
        assert!(b16.vae_tiling);
        assert!(b16.offload_to_cpu);
        assert!(b16.mmap);
        assert!((4..=8).contains(&b16.steps));
        assert_eq!(b16.width % 64, 0);
        assert_eq!(b16.height % 64, 0);
        assert!(b16.width > b16.height);

        let b9 = compute_sd_budget(RuntimeBackendType::Vulkan, profile, 6144, 8, 720, 1280);
        assert!(b9.height > b9.width);
        assert_eq!(b9.width % 64, 0);
        assert_eq!(b9.height % 64, 0);
    }
}

#[test]
fn resolve_flux_companion_paths_finds_qwen3_4b_and_vae_and_rejects_path_escape() {
    let dir = TempDirGuard::new("flux_companions");
    let models_dir = dir.path().join("models");
    fs::create_dir_all(&models_dir).expect("models dir");
    let model_path = models_dir.join("flux2-klein-4b-q4_k_m.gguf");
    let llm_path = models_dir.join("qwen3-4b-pruned-q4_k_m.gguf");
    let vae_path = models_dir.join("flux2-ae.safetensors");
    fs::write(&model_path, b"GGUF").expect("write model");
    fs::write(&llm_path, b"GGUF").expect("write llm");
    fs::write(&vae_path, b"SAFE").expect("write vae");

    // Companion in sibling directory must NOT be picked up.
    let outside_llm = dir.path().join("qwen3-4b-outside.gguf");
    fs::write(&outside_llm, b"GGUF").expect("write outside");

    let companions = resolve_flux_companion_paths(&model_path, &models_dir);
    assert_eq!(
        companions.text_encoder_path.as_deref(),
        Some(llm_path.as_path())
    );
    assert_eq!(companions.vae_path.as_deref(), Some(vae_path.as_path()));
}

struct ScriptedSdRunner {
    fail_first_gpu: Arc<AtomicUsize>,
    seen_args: Mutex<Vec<Vec<String>>>,
}

impl SdProcessRunner for ScriptedSdRunner {
    fn run(
        &self,
        invocation: SdProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<SdProcessOutput, AppError>> + Send>> {
        if cancel.is_cancelled() {
            return Box::pin(async { Err(AppError::ErrCancelled) });
        }
        let call_idx = self.fail_first_gpu.fetch_add(1, Ordering::SeqCst);
        self.seen_args
            .lock()
            .expect("lock sd args")
            .push(invocation.args.clone());

        if call_idx == 0 {
            return Box::pin(async {
                Ok(SdProcessOutput {
                    status_code: 1,
                    stdout: String::new(),
                    stderr: "ggml_vulkan: out of device memory".to_string(),
                })
            });
        }

        // Write a valid synthetic generated PNG to the `-o <path>` argument.
        if let Some(pos) = invocation.args.iter().position(|a| a == "-o")
            && let Some(out_path) = invocation.args.get(pos + 1)
        {
            let img = RgbImage::from_pixel(1024, 576, Rgb([40, 120, 210]));
            img.save(out_path).expect("write generated png");
        }

        Box::pin(async {
            Ok(SdProcessOutput {
                status_code: 0,
                stdout: "sampling completed".to_string(),
                stderr: String::new(),
            })
        })
    }
}

fn setup_sd_runtime(
    dir: &Path,
    fail_first_gpu: bool,
) -> (SdRuntimeCore<ScriptedSdRunner>, Arc<ScriptedSdRunner>) {
    let config = ConfigStore::with_defaults(dir.join("settings.json"));
    let models_dir = dir.join("models");
    let runtimes_dir = dir.join("runtimes");
    fs::create_dir_all(&models_dir).expect("models dir");
    fs::create_dir_all(&runtimes_dir).expect("runtimes dir");

    let manifest = ModelManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        models: vec![ModelManifestEntry {
            id: "flux2-klein-4b-q4km".to_string(),
            name: "FLUX.2-klein-4B (Q4_K_M)".to_string(),
            feature: ModelFeature::YtGenerative,
            version: "1.0.0".to_string(),
            format: ModelFormat::Gguf,
            url: "https://huggingface.co/black-forest-labs/FLUX.2-klein-4B/resolve/main/flux2-klein-4b-q4_k_m.gguf"
                .to_string(),
            sha256: "c".repeat(64),
            size_bytes: 3_600_000_000,
            license: "Apache-2.0".to_string(),
            default: true,
            min_ram_mb: 8192,
            companions: Vec::new(),
        }],
    };
    write_manifest_cache(&models_dir, &manifest).expect("write sd model manifest");
    fs::write(models_dir.join("flux2-klein-4b-q4km.gguf"), b"GGUF-FLUX").expect("write flux");
    fs::write(
        models_dir.join("qwen3-4b-pruned-q4_k_m.gguf"),
        b"GGUF-QWEN3",
    )
    .expect("write qwen3");
    fs::write(models_dir.join("flux2-ae.safetensors"), b"SAFE-VAE").expect("write vae");

    install_fake_runtime_packs(
        &runtimes_dir,
        &[
            ("sd-cpp-vulkan-win-x64", "sd-cli.exe"),
            ("sd-cpp-cpu-win-x64", "sd-cli.exe"),
        ],
    );
    let rt_manifest = RuntimeManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        runtimes: vec![
            dummy_runtime_entry(
                "sd-cpp-vulkan-win-x64",
                RuntimeFormat::StableDiffusion,
                RuntimeBackendType::Vulkan,
                "sd-cli.exe",
            ),
            dummy_runtime_entry(
                "sd-cpp-cpu-win-x64",
                RuntimeFormat::StableDiffusion,
                RuntimeBackendType::Cpu,
                "sd-cli.exe",
            ),
        ],
    };

    let model_manager = ModelManager::new(
        config.clone(),
        models_dir,
        Arc::new(NoopModelDownloadEmitter),
    );
    let runtime_manager = RuntimeManager::with_dependencies(
        runtimes_dir,
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: Some(rt_manifest),
        },
    );
    let runner = Arc::new(ScriptedSdRunner {
        fail_first_gpu: Arc::new(AtomicUsize::new(if fail_first_gpu { 0 } else { 1 })),
        seen_args: Mutex::new(Vec::new()),
    });
    let runtime =
        SdRuntimeCore::with_runner(config, model_manager, runtime_manager, Arc::clone(&runner));
    (runtime, runner)
}

#[tokio::test]
async fn sd_runtime_generates_multi_ref_image_with_leases_gpu_to_cpu_fallback_and_immediate_unload()
{
    let dir = TempDirGuard::new("sd_runtime_gen");
    let ref_frame = dir.path().join("frame.png");
    let ref_face = dir.path().join("face.png");
    RgbImage::from_pixel(640, 360, Rgb([20, 40, 80]))
        .save(&ref_frame)
        .expect("save frame");
    RgbImage::from_pixel(320, 320, Rgb([200, 160, 130]))
        .save(&ref_face)
        .expect("save face");

    let (sd, runner) = setup_sd_runtime(dir.path(), true);
    assert!(sd.is_available(None));

    let blueprint = YtThumbnailBlueprint {
        frame_index: 0,
        headline: "TES LOW LIGHT!".to_string(),
        template_id: YtBlueprintTemplateId::SplitReaction,
        face_placement: YtBlueprintFacePlacement::Right,
        color_grade: YtColorGrade::CinematicWarm,
        accent_hex: "#FACC15".to_string(),
    };
    let prompt = build_generative_prompt(
        &blueprint,
        "Review Kamera 5 Juta",
        "Dramatic bokeh studio lighting",
        YtCanvasAspect::Landscape16x9,
    );
    assert!(prompt.contains("no text"));

    let raw_out = dir.path().join("generated_raw.png");
    let out = sd
        .generate(
            &SdGenerateRequest {
                model_id: None,
                prompt,
                negative_prompt: "text, watermark, blurry".to_string(),
                reference_images: vec![ref_frame.clone(), ref_face.clone()],
                target_width: 1280,
                target_height: 720,
                output_path: raw_out.clone(),
                seed: Some(42),
                timeout: Duration::from_secs(60),
            },
            &CancellationToken::new(),
        )
        .await
        .expect("sd generate fallback ok");

    assert!(out.used_cpu_fallback);
    assert_eq!(out.model_id, "flux2-klein-4b-q4km");
    assert_eq!(sd.active_sessions(), 0);
    assert!(out.output_path.is_file());

    {
        let args = runner.seen_args.lock().expect("lock args");
        assert_eq!(args.len(), 2);
        assert!(args[0].contains(&"--diffusion-model".to_string()));
        assert!(args[0].contains(&"--llm".to_string()));
        assert!(args[0].contains(&"--vae".to_string()));
        assert!(args[0].contains(&"--sampling-method".to_string()));
        assert!(args[0].contains(&"euler".to_string()));
        assert!(args[0].contains(&"--vae-tiling".to_string()));
        assert!(args[0].contains(&"--offload-to-cpu".to_string()));
        assert_eq!(args[0].iter().filter(|a| a.as_str() == "-r").count(), 2);
    }

    let final_16x9 = dir.path().join("final_16x9.jpg");
    let v16 = finalize_generated_variant(
        &out.output_path,
        &blueprint,
        YtCanvasAspect::Landscape16x9,
        &final_16x9,
        0,
    )
    .expect("finalize 16:9");
    assert_eq!((v16.width, v16.height), (1280, 720));
    assert!((v16.size_bytes as usize) < YT_MAX_EXPORT_BYTES);

    let final_9x16 = dir.path().join("final_9x16.jpg");
    let v9 = finalize_generated_variant(
        &out.output_path,
        &blueprint,
        YtCanvasAspect::Portrait9x16,
        &final_9x16,
        1,
    )
    .expect("finalize 9:16");
    assert_eq!((v9.width, v9.height), (720, 1280));
    assert!((v9.size_bytes as usize) < YT_MAX_EXPORT_BYTES);

    // Pre-cancelled token returns ErrCancelled immediately with 0 active sessions.
    let cancel = CancellationToken::new();
    cancel.cancel();
    let cancelled = sd
        .generate(
            &SdGenerateRequest {
                model_id: None,
                prompt: "studio scene".to_string(),
                negative_prompt: String::new(),
                reference_images: Vec::new(),
                target_width: 1280,
                target_height: 720,
                output_path: dir.path().join("cancelled.png"),
                seed: None,
                timeout: Duration::from_secs(60),
            },
            &cancel,
        )
        .await;
    assert!(matches!(cancelled, Err(AppError::ErrCancelled)));
    assert_eq!(sd.active_sessions(), 0);
}

#[derive(Default)]
struct RecordingProgressEmitter {
    events: Mutex<Vec<JobProgressEvent>>,
}

impl ProgressEmitter for RecordingProgressEmitter {
    fn emit_progress(&self, event: JobProgressEvent) {
        self.events.lock().expect("lock events").push(event);
    }
}

struct FakeYtPipelineSidecar {
    sparse_metadata: bool,
    fail_audio_extract: bool,
}

impl YtSidecarRunner for FakeYtPipelineSidecar {
    fn run_ytdlp<'a>(
        &'a self,
        args: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        self.run_sidecar(
            SidecarKind::YtDlp,
            args,
            SidecarRunOptions {
                timeout: Duration::from_secs(30),
                cancel: CancellationToken::new(),
                on_line: None,
            },
        )
    }

    fn run_sidecar<'a>(
        &'a self,
        kind: SidecarKind,
        args: &'a [String],
        _options: SidecarRunOptions,
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        Box::pin(async move {
            match kind {
                SidecarKind::YtDlp => {
                    if args.iter().any(|a| a == "--dump-single-json") {
                        let desc = if self.sparse_metadata {
                            "Short."
                        } else {
                            "Detailed description covering camera sharpness, lens performance, battery endurance, and low-light video quality across urban night scenes."
                        };
                        let json = serde_json::json!({
                            "id": "dQw4w9WgXcQ",
                            "title": "Camera Low Light Review 2026",
                            "description": desc,
                            "duration": 180,
                            "chapters": [
                                {"title": "Intro Setup", "start_time": 0.0, "end_time": 60.0},
                                {"title": "Night Shootout", "start_time": 60.0, "end_time": 120.0},
                                {"title": "Final Verdict", "start_time": 120.0, "end_time": 180.0}
                            ],
                            "subtitles": {},
                            "automatic_captions": {},
                            "thumbnails": []
                        });
                        return Ok(SidecarOutput {
                            exit_code: 0,
                            stdout: json.to_string(),
                            stderr: String::new(),
                        });
                    }

                    // Download video into `--output <media_dir>/video.%(ext)s`
                    if let Some(pos) = args.iter().position(|a| a == "-o" || a == "--output")
                        && let Some(template) = args.get(pos + 1)
                    {
                        let parent = Path::new(template)
                            .parent()
                            .unwrap_or_else(|| Path::new("."));
                        fs::create_dir_all(parent).expect("create media dir");
                        fs::write(parent.join("video.mp4"), b"fake-mp4-video-stream")
                            .expect("write fake mp4");
                    }
                    Ok(SidecarOutput {
                        exit_code: 0,
                        stdout: String::new(),
                        stderr: String::new(),
                    })
                }
                SidecarKind::Ffmpeg => {
                    if args.iter().any(|a| a == "-version") {
                        return Ok(SidecarOutput {
                            exit_code: 0,
                            stdout: "ffmpeg version n8.1-lgpl\nconfiguration: --enable-shared --disable-gpl\nlibavutil 59.0.0\n".to_string(),
                            stderr: String::new(),
                        });
                    }
                    if args.iter().any(|a| a == "-vn") {
                        if self.fail_audio_extract {
                            return Ok(SidecarOutput {
                                exit_code: 1,
                                stdout: String::new(),
                                stderr: "Output file does not contain any stream".to_string(),
                            });
                        }
                        if let Some(wav_path) = args.last() {
                            fs::write(wav_path, b"RIFF0000WAVEfmt ").expect("write fake wav");
                        }
                        return Ok(SidecarOutput {
                            exit_code: 0,
                            stdout: String::new(),
                            stderr: String::new(),
                        });
                    }
                    // Frame scanning: write 4 crisp synthetic JPEGs to frames_dir
                    if let Some(pattern) = args.last() {
                        let frames_dir = Path::new(pattern)
                            .parent()
                            .unwrap_or_else(|| Path::new("."));
                        fs::create_dir_all(frames_dir).expect("create frames dir");
                        for idx in 1..=4usize {
                            let mut img = RgbImage::new(640, 360);
                            for (x, y, px) in img.enumerate_pixels_mut() {
                                let v = (((x * (idx as u32 + 2) + y * 5) % 200) + 30) as u8;
                                *px = Rgb([v, (v.wrapping_add(40)) % 220 + 20, 140]);
                            }
                            img.save(frames_dir.join(format!("frame_{idx:04}.jpg")))
                                .expect("save scanned frame");
                        }
                    }
                    Ok(SidecarOutput {
                        exit_code: 0,
                        stdout: String::new(),
                        stderr: String::new(),
                    })
                }
            }
        })
    }
}

struct StubOrtSession;

impl YuNetFaceSession for StubOrtSession {
    fn detect_faces(
        &mut self,
        _image: &DynamicImage,
        _score_threshold: f32,
        _nms_iou_threshold: f32,
    ) -> Result<Vec<YtFaceBox>, OrtInferenceError> {
        Ok(Vec::new())
    }
}

impl ThumbnailFaceOrtSession for StubOrtSession {
    fn run_face_cutout(
        &mut self,
        image: &DynamicImage,
        _is_birefnet: bool,
    ) -> Result<Vec<u8>, OrtInferenceError> {
        Ok(vec![255; (image.width() * image.height()) as usize])
    }

    fn run_face_upscale(&mut self, tile: &RgbImage) -> Result<RgbImage, OrtInferenceError> {
        Ok(tile.clone())
    }
}

struct StubOrtFactory;

impl OrtSessionFactory for StubOrtFactory {
    type Session = StubOrtSession;

    fn directml_supported(&self) -> bool {
        false
    }

    fn create_session(
        &self,
        _model_path: &Path,
        _provider: ActiveExecutionProvider,
        _config: &OrtRuntimeConfig,
    ) -> Result<Self::Session, String> {
        Ok(StubOrtSession)
    }
}

struct VramCheckingSdRunner {
    ort_runtime: OrtRuntimeCore<StubOrtFactory>,
    vlm_runtime: VlmRuntimeCore<CountingVlmRunner>,
    observed_ort_sessions: Arc<AtomicUsize>,
    observed_vlm_sessions: Arc<AtomicUsize>,
    saw_clean_vram: Arc<AtomicBool>,
}

impl SdProcessRunner for VramCheckingSdRunner {
    fn run(
        &self,
        invocation: SdProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<SdProcessOutput, AppError>> + Send>> {
        if cancel.is_cancelled() {
            return Box::pin(async { Err(AppError::ErrCancelled) });
        }
        let ort_count = self.ort_runtime.cached_session_count();
        let vlm_count = self.vlm_runtime.active_sessions();
        self.observed_ort_sessions
            .store(ort_count, Ordering::SeqCst);
        self.observed_vlm_sessions
            .store(vlm_count, Ordering::SeqCst);
        if ort_count == 0 && vlm_count == 0 {
            self.saw_clean_vram.store(true, Ordering::SeqCst);
        }

        if let Some(pos) = invocation.args.iter().position(|a| a == "-o")
            && let Some(out_path) = invocation.args.get(pos + 1)
        {
            let img = RgbImage::from_pixel(1024, 576, Rgb([75, 130, 195]));
            img.save(out_path).expect("write generated output");
        }

        Box::pin(async {
            Ok(SdProcessOutput {
                status_code: 0,
                stdout: "done".to_string(),
                stderr: String::new(),
            })
        })
    }
}

async fn wait_for_terminal_event(
    emitter: &RecordingProgressEmitter,
    job_id: &str,
) -> JobProgressEvent {
    for _ in 0..200 {
        if let Some(ev) = emitter
            .events
            .lock()
            .expect("lock events")
            .iter()
            .find(|e| e.job_id == job_id && e.status.is_terminal())
            .cloned()
        {
            return ev;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("job '{job_id}' did not reach terminal state in time");
}

#[tokio::test]
async fn yt_analyze_job_succeeds_without_vlm_using_heuristic_fallback_and_cleans_temp_video() {
    let dir = TempDirGuard::new("e2e_no_vlm");
    let cache_dir = dir.path().join("cache");
    fs::create_dir_all(&cache_dir).expect("cache dir");
    let config = ConfigStore::with_defaults(dir.path().join("settings.json"));
    let models_dir = dir.path().join("models");
    let runtimes_dir = dir.path().join("runtimes");
    fs::create_dir_all(&models_dir).expect("models dir");
    fs::create_dir_all(&runtimes_dir).expect("runtimes dir");

    let model_manager = ModelManager::new(
        config.clone(),
        models_dir,
        Arc::new(NoopModelDownloadEmitter),
    );
    let runtime_manager = RuntimeManager::with_dependencies(
        runtimes_dir,
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: None,
        },
    );
    let ort_runtime = OrtRuntimeCore::with_factory(
        config.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        StubOrtFactory,
    );
    let vlm_runtime = VlmRuntimeCore::with_runner(
        config.clone(),
        model_manager.clone(),
        runtime_manager,
        Arc::new(CountingVlmRunner::default()),
    );

    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingProgressEmitter::default());
    let session_store = YtSessionStore::default();
    let mut options = serde_json::Map::new();
    options.insert(
        "url".to_string(),
        serde_json::Value::String("https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string()),
    );
    options.insert("output_count".to_string(), serde_json::json!(3));
    options.insert("language".to_string(), serde_json::json!("en"));

    let handle = enqueue_yt_analyze_job_with_deps(
        &queue,
        JobPayload {
            inputs: vec!["https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string()],
            output_dir: None,
            options,
        },
        Arc::clone(&emitter) as Arc<dyn ProgressEmitter>,
        YtJobDeps::<_, _, _, _, LocalSdProcessRunner> {
            cache_dir: cache_dir.clone(),
            sidecar_runner: Arc::new(FakeYtPipelineSidecar {
                sparse_metadata: false,
                fail_audio_extract: false,
            }),
            disk_checker: Arc::new(GenerousDiskChecker),
            config_store: config,
            model_manager,
            ort_runtime,
            vlm_runtime,
            sd_runtime: None,
            session_store,
        },
    )
    .expect("enqueue heuristic analyze job");

    let done = wait_for_terminal_event(&emitter, &handle.job_id).await;
    assert_eq!(done.status, JobStatus::Completed, "event: {:?}", done);
    let res = done.result.expect("result payload");
    assert_eq!(res.get("used_vlm_fallback"), Some(&serde_json::json!(true)));
    assert_eq!(
        res.get("used_generative_mode"),
        Some(&serde_json::json!(false))
    );
    let warnings = res
        .get("warnings")
        .and_then(|v| v.as_array())
        .expect("warnings array");
    assert!(warnings.contains(&serde_json::json!(WARNING_VLM_MISSING_HEURISTIC_FALLBACK)));

    let items = res
        .get("items")
        .and_then(|v| v.as_array())
        .expect("items array");
    assert_eq!(items.len(), 3);
    for item in items {
        assert_eq!(item.get("width"), Some(&serde_json::json!(1280)));
        assert_eq!(item.get("height"), Some(&serde_json::json!(720)));
        let size = item.get("size_bytes").and_then(|v| v.as_u64()).unwrap_or(0);
        assert!(size > 0 && (size as usize) < YT_MAX_EXPORT_BYTES);
    }

    // Zero leftover temp videos in $APPCACHE/yt_sessions/
    let yt_sessions = cache_dir.join(YT_SESSIONS_SUBDIR);
    let leftover = fs::read_dir(&yt_sessions).map(|rd| rd.count()).unwrap_or(0);
    assert_eq!(leftover, 0, "yt_sessions must be empty after job completes");
}

#[tokio::test]
async fn yt_analyze_job_runs_optional_flux_generative_mode_only_after_ort_and_vlm_unload_and_falls_back_when_absent()
 {
    let dir = TempDirGuard::new("e2e_flux");
    let cache_dir = dir.path().join("cache");
    fs::create_dir_all(&cache_dir).expect("cache dir");
    let config = ConfigStore::with_defaults(dir.path().join("settings.json"));
    let models_dir = dir.path().join("models");
    let runtimes_dir = dir.path().join("runtimes");
    fs::create_dir_all(&models_dir).expect("models dir");
    fs::create_dir_all(&runtimes_dir).expect("runtimes dir");

    let manifest = ModelManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        models: vec![
            ModelManifestEntry {
                id: "yunet-face-detection".to_string(),
                name: "YuNet".to_string(),
                feature: ModelFeature::YtFaceScoring,
                version: "1.0.0".to_string(),
                format: ModelFormat::Onnx,
                url: "https://example.com/yunet.onnx".to_string(),
                sha256: "d".repeat(64),
                size_bytes: 1024,
                license: "MIT".to_string(),
                default: true,
                min_ram_mb: 2048,
                companions: Vec::new(),
            },
            ModelManifestEntry {
                id: "flux2-klein-4b-q4km".to_string(),
                name: "FLUX.2-klein-4B".to_string(),
                feature: ModelFeature::YtGenerative,
                version: "1.0.0".to_string(),
                format: ModelFormat::Gguf,
                url: "https://example.com/flux.gguf".to_string(),
                sha256: "e".repeat(64),
                size_bytes: 3_600_000_000,
                license: "Apache-2.0".to_string(),
                default: true,
                min_ram_mb: 8192,
                companions: Vec::new(),
            },
        ],
    };
    write_manifest_cache(&models_dir, &manifest).expect("write manifest");
    fs::write(models_dir.join("yunet-face-detection.onnx"), b"ONNX").expect("write yunet");
    fs::write(models_dir.join("flux2-klein-4b-q4km.gguf"), b"GGUF").expect("write flux");

    install_fake_runtime_packs(&runtimes_dir, &[("sd-cpp-vulkan-win-x64", "sd-cli.exe")]);
    let rt_manifest = RuntimeManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        runtimes: vec![dummy_runtime_entry(
            "sd-cpp-vulkan-win-x64",
            RuntimeFormat::StableDiffusion,
            RuntimeBackendType::Vulkan,
            "sd-cli.exe",
        )],
    };

    let model_manager = ModelManager::new(
        config.clone(),
        models_dir,
        Arc::new(NoopModelDownloadEmitter),
    );
    let runtime_manager = RuntimeManager::with_dependencies(
        runtimes_dir,
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: Some(rt_manifest),
        },
    );
    let ort_runtime = OrtRuntimeCore::with_factory(
        config.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        StubOrtFactory,
    );
    let vlm_runtime = VlmRuntimeCore::with_runner(
        config.clone(),
        model_manager.clone(),
        runtime_manager.clone(),
        Arc::new(CountingVlmRunner::default()),
    );

    let observed_ort = Arc::new(AtomicUsize::new(999));
    let observed_vlm = Arc::new(AtomicUsize::new(999));
    let saw_clean_vram = Arc::new(AtomicBool::new(false));
    let sd_runner = Arc::new(VramCheckingSdRunner {
        ort_runtime: ort_runtime.clone(),
        vlm_runtime: vlm_runtime.clone(),
        observed_ort_sessions: Arc::clone(&observed_ort),
        observed_vlm_sessions: Arc::clone(&observed_vlm),
        saw_clean_vram: Arc::clone(&saw_clean_vram),
    });
    let sd_runtime = SdRuntimeCore::with_runner(
        config.clone(),
        model_manager.clone(),
        runtime_manager,
        sd_runner,
    );

    let queue = JobQueue::new(1);
    let emitter_flux = Arc::new(RecordingProgressEmitter::default());
    let mut options = serde_json::Map::new();
    options.insert(
        "url".to_string(),
        serde_json::Value::String("https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string()),
    );
    options.insert("output_count".to_string(), serde_json::json!(2));
    options.insert("generative_mode".to_string(), serde_json::json!(true));

    let handle = enqueue_yt_analyze_job_with_deps(
        &queue,
        JobPayload {
            inputs: vec!["https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string()],
            output_dir: None,
            options: options.clone(),
        },
        Arc::clone(&emitter_flux) as Arc<dyn ProgressEmitter>,
        YtJobDeps::<_, _, _, _, _> {
            cache_dir: cache_dir.clone(),
            sidecar_runner: Arc::new(FakeYtPipelineSidecar {
                sparse_metadata: false,
                fail_audio_extract: false,
            }),
            disk_checker: Arc::new(GenerousDiskChecker),
            config_store: config.clone(),
            model_manager: model_manager.clone(),
            ort_runtime: ort_runtime.clone(),
            vlm_runtime: vlm_runtime.clone(),
            sd_runtime: Some(sd_runtime),
            session_store: YtSessionStore::default(),
        },
    )
    .expect("enqueue flux job");

    let done = wait_for_terminal_event(&emitter_flux, &handle.job_id).await;
    assert_eq!(done.status, JobStatus::Completed, "event: {:?}", done);
    let res = done.result.expect("flux result");
    assert_eq!(
        res.get("used_generative_mode"),
        Some(&serde_json::json!(true))
    );
    assert!(saw_clean_vram.load(Ordering::SeqCst));
    assert_eq!(observed_ort.load(Ordering::SeqCst), 0);
    assert_eq!(observed_vlm.load(Ordering::SeqCst), 0);

    // Fallback when generative_mode is requested but sd_runtime is absent.
    let emitter_fb = Arc::new(RecordingProgressEmitter::default());
    let handle_fallback = enqueue_yt_analyze_job_with_deps(
        &queue,
        JobPayload {
            inputs: vec!["https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string()],
            output_dir: None,
            options,
        },
        Arc::clone(&emitter_fb) as Arc<dyn ProgressEmitter>,
        YtJobDeps::<_, _, _, _, LocalSdProcessRunner> {
            cache_dir,
            sidecar_runner: Arc::new(FakeYtPipelineSidecar {
                sparse_metadata: false,
                fail_audio_extract: false,
            }),
            disk_checker: Arc::new(GenerousDiskChecker),
            config_store: config,
            model_manager,
            ort_runtime,
            vlm_runtime,
            sd_runtime: None,
            session_store: YtSessionStore::default(),
        },
    )
    .expect("enqueue fallback job");

    let done_fb = wait_for_terminal_event(&emitter_fb, &handle_fallback.job_id).await;
    assert_eq!(done_fb.status, JobStatus::Completed, "event: {:?}", done_fb);
    let res_fb = done_fb.result.expect("fallback result");
    assert_eq!(
        res_fb.get("used_generative_mode"),
        Some(&serde_json::json!(false))
    );
    let warnings_fb = res_fb
        .get("warnings")
        .and_then(|v| v.as_array())
        .expect("warnings_fb");
    assert!(warnings_fb.contains(&serde_json::json!(WARNING_GENERATIVE_UNAVAILABLE_FALLBACK)));
}

#[tokio::test]
async fn yt_ai_edit_job_supports_optional_flux_generative_refinement_in_9x16() {
    let dir = TempDirGuard::new("e2e_ai_edit_flux");
    let cache_dir = dir.path().join("cache");
    fs::create_dir_all(&cache_dir).expect("cache dir");
    let preview = dir.path().join("preview.png");
    RgbImage::from_pixel(1280, 720, Rgb([45, 70, 110]))
        .save(&preview)
        .expect("save preview");

    let (sd_runtime, _) = setup_sd_runtime(dir.path(), false);
    let config = ConfigStore::with_defaults(dir.path().join("settings.json"));
    let models_dir = dir.path().join("models");
    let runtimes_dir = dir.path().join("runtimes");
    let model_manager = ModelManager::new(
        config.clone(),
        models_dir,
        Arc::new(NoopModelDownloadEmitter),
    );
    let runtime_manager = RuntimeManager::with_dependencies(
        runtimes_dir,
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: None,
        },
    );
    let ort_runtime = OrtRuntimeCore::with_factory(
        config.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        StubOrtFactory,
    );
    let vlm_runtime = VlmRuntimeCore::with_runner(
        config.clone(),
        model_manager.clone(),
        runtime_manager,
        Arc::new(CountingVlmRunner::default()),
    );

    let queue = JobQueue::new(1);
    let emitter_edit = Arc::new(RecordingProgressEmitter::default());
    let blueprint = YtThumbnailBlueprint {
        frame_index: 0,
        headline: "MANTAP!".to_string(),
        template_id: YtBlueprintTemplateId::CenterDrama,
        face_placement: YtBlueprintFacePlacement::None,
        color_grade: YtColorGrade::HighContrast,
        accent_hex: "#EF4444".to_string(),
    };
    let mut options = serde_json::Map::new();
    options.insert("mode".to_string(), serde_json::json!("ai_edit"));
    options.insert(
        "session_id".to_string(),
        serde_json::json!("sess-flux-9x16"),
    );
    options.insert(
        "instruction".to_string(),
        serde_json::json!("Make dramatic neon Shorts studio background"),
    );
    options.insert("aspect_ratio".to_string(), serde_json::json!("9:16"));
    options.insert(
        "preview_path".to_string(),
        serde_json::json!(preview.to_string_lossy().to_string()),
    );
    options.insert(
        "blueprint".to_string(),
        serde_json::to_value(&blueprint).expect("blueprint json"),
    );
    options.insert("generative_mode".to_string(), serde_json::json!(true));

    let handle = enqueue_yt_analyze_job_with_deps(
        &queue,
        JobPayload {
            inputs: vec![preview.to_string_lossy().into_owned()],
            output_dir: None,
            options,
        },
        Arc::clone(&emitter_edit) as Arc<dyn ProgressEmitter>,
        YtJobDeps::<_, _, _, _, _> {
            cache_dir,
            sidecar_runner: Arc::new(FakeYtPipelineSidecar {
                sparse_metadata: false,
                fail_audio_extract: false,
            }),
            disk_checker: Arc::new(GenerousDiskChecker),
            config_store: config,
            model_manager,
            ort_runtime,
            vlm_runtime,
            sd_runtime: Some(sd_runtime),
            session_store: YtSessionStore::default(),
        },
    )
    .expect("enqueue ai_edit flux job");

    let done = wait_for_terminal_event(&emitter_edit, &handle.job_id).await;
    assert_eq!(done.status, JobStatus::Completed, "event: {:?}", done);
    let res = done.result.expect("ai_edit result");
    assert_eq!(res.get("width"), Some(&serde_json::json!(720)));
    assert_eq!(res.get("height"), Some(&serde_json::json!(1280)));
    assert_eq!(
        res.get("used_generative_mode"),
        Some(&serde_json::json!(true))
    );
    let size = res.get("size_bytes").and_then(|v| v.as_u64()).unwrap_or(0);
    assert!(size > 0 && (size as usize) < YT_MAX_EXPORT_BYTES);
}

fn encode_png_data_url(img: &image::RgbaImage) -> String {
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgba8(img.clone())
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .expect("encode png mask");
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::with_capacity(png_bytes.len().div_ceil(3) * 4);
    for chunk in png_bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        b64.push(TABLE[(b0 >> 2) as usize] as char);
        b64.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            b64.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            b64.push('=');
        }
        if chunk.len() > 2 {
            b64.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            b64.push('=');
        }
    }
    format!("data:image/png;base64,{b64}")
}

#[tokio::test]
async fn yt_ai_edit_job_composites_masked_flux_edit_strictly_inside_selection_area() {
    let dir = TempDirGuard::new("e2e_ai_edit_masked_flux");
    let cache_dir = dir.path().join("cache");
    fs::create_dir_all(&cache_dir).expect("cache dir");
    let preview = dir.path().join("preview.png");
    // Warm red base thumbnail (1280x720) so cool blue SD output [40, 120, 210] contrasts sharply
    RgbImage::from_pixel(1280, 720, Rgb([220, 50, 30]))
        .save(&preview)
        .expect("save preview");

    // Mask covering right half only (x >= 700, white opaque; left half transparent)
    let mut mask = image::RgbaImage::from_pixel(1280, 720, image::Rgba([0, 0, 0, 0]));
    for y in 160..560 {
        for x in 760..1180 {
            mask.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
        }
    }
    let mask_data_url = encode_png_data_url(&mask);

    let (sd_runtime, sd_runner) = setup_sd_runtime(dir.path(), false);
    let config = ConfigStore::with_defaults(dir.path().join("settings.json"));
    let model_manager = ModelManager::new(
        config.clone(),
        dir.path().join("models"),
        Arc::new(NoopModelDownloadEmitter),
    );
    let runtime_manager = RuntimeManager::with_dependencies(
        dir.path().join("runtimes"),
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: None,
        },
    );
    let ort_runtime = OrtRuntimeCore::with_factory(
        config.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        StubOrtFactory,
    );
    let vlm_runtime = VlmRuntimeCore::with_runner(
        config.clone(),
        model_manager.clone(),
        runtime_manager,
        Arc::new(CountingVlmRunner::default()),
    );

    let queue = JobQueue::new(1);
    let emitter_edit = Arc::new(RecordingProgressEmitter::default());
    let blueprint = YtThumbnailBlueprint {
        frame_index: 0,
        headline: "NEW OBJECT".to_string(),
        template_id: YtBlueprintTemplateId::BoldLeft,
        face_placement: YtBlueprintFacePlacement::None,
        color_grade: YtColorGrade::Vibrant,
        accent_hex: "#FACC15".to_string(),
    };
    let mut options = serde_json::Map::new();
    options.insert("mode".to_string(), serde_json::json!("ai_edit"));
    options.insert("session_id".to_string(), serde_json::json!("sess-masked"));
    options.insert(
        "instruction".to_string(),
        serde_json::json!("add golden trophy in selected area"),
    );
    options.insert("aspect_ratio".to_string(), serde_json::json!("16:9"));
    options.insert(
        "preview_path".to_string(),
        serde_json::json!(preview.to_string_lossy().to_string()),
    );
    options.insert(
        "blueprint".to_string(),
        serde_json::to_value(&blueprint).expect("blueprint json"),
    );
    options.insert(
        "mask_png_base64".to_string(),
        serde_json::json!(mask_data_url),
    );
    options.insert(
        "mask_bounds".to_string(),
        serde_json::json!({ "x": 760, "y": 160, "width": 420, "height": 400 }),
    );

    let handle = enqueue_yt_analyze_job_with_deps(
        &queue,
        JobPayload {
            inputs: vec![preview.to_string_lossy().into_owned()],
            output_dir: None,
            options,
        },
        Arc::clone(&emitter_edit) as Arc<dyn ProgressEmitter>,
        YtJobDeps::<_, _, _, _, _> {
            cache_dir,
            sidecar_runner: Arc::new(FakeYtPipelineSidecar {
                sparse_metadata: false,
                fail_audio_extract: false,
            }),
            disk_checker: Arc::new(GenerousDiskChecker),
            config_store: config,
            model_manager,
            ort_runtime,
            vlm_runtime,
            sd_runtime: Some(sd_runtime),
            session_store: YtSessionStore::default(),
        },
    )
    .expect("enqueue masked ai_edit job");

    let done = wait_for_terminal_event(&emitter_edit, &handle.job_id).await;
    assert_eq!(done.status, JobStatus::Completed, "event: {:?}", done);
    let res = done.result.expect("ai_edit result");
    assert_eq!(
        res.get("used_generative_mode"),
        Some(&serde_json::json!(true))
    );

    // Verify SD prompt received the region cue ("right") and instruction
    let sd_calls = sd_runner.seen_args.lock().expect("lock sd args").clone();
    assert_eq!(sd_calls.len(), 1);
    let prompt_text = sd_calls[0].join(" ");
    assert!(
        prompt_text.contains("right") && prompt_text.contains("add golden trophy"),
        "prompt missing region/instruction: {prompt_text}"
    );

    // Verify output compositing: unselected left pixel stays warm red, masked right pixel turns blue
    let out_path = res
        .get("output_path")
        .and_then(|v| v.as_str())
        .expect("output_path");
    let out_img = image::open(out_path)
        .expect("open composited output")
        .to_rgb8();
    assert_eq!(out_img.dimensions(), (1280, 720));
    let unselected_px = out_img.get_pixel(120, 360);
    let masked_px = out_img.get_pixel(960, 360);
    assert!(
        unselected_px[0] > 180 && unselected_px[2] < 70,
        "unselected area should preserve red base frame, got {:?}",
        unselected_px
    );
    assert!(
        masked_px[2] > 170 && masked_px[0] < 80,
        "masked area should reflect generated blue output, got {:?}",
        masked_px
    );
}

#[tokio::test]
async fn yt_ai_edit_job_emits_generative_fallback_warning_when_mask_sent_without_sd_runtime() {
    let dir = TempDirGuard::new("e2e_ai_edit_masked_no_sd");
    let cache_dir = dir.path().join("cache");
    fs::create_dir_all(&cache_dir).expect("cache dir");
    let preview = dir.path().join("preview.png");
    RgbImage::from_pixel(1280, 720, Rgb([45, 70, 110]))
        .save(&preview)
        .expect("save preview");

    let mask = image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
    let mask_data_url = encode_png_data_url(&mask);

    let config = ConfigStore::with_defaults(dir.path().join("settings.json"));
    let models_dir = dir.path().join("models");
    let runtimes_dir = dir.path().join("runtimes");
    let model_manager = ModelManager::new(
        config.clone(),
        models_dir.clone(),
        Arc::new(NoopModelDownloadEmitter),
    );
    let runtime_manager = RuntimeManager::with_dependencies(
        runtimes_dir.clone(),
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: None,
        },
    );

    // Install fake VLM model + llama.cpp runtime so VLM path succeeds while SD is absent.
    fs::create_dir_all(&models_dir).expect("models dir");
    let vlm_model = models_dir.join("smolvlm-500m-instruct-q8_0.gguf");
    fs::write(&vlm_model, b"GGUF-FAKE-VLM").expect("write vlm model");
    let rt_dir = runtimes_dir.join("llama-cpp-cpu");
    fs::create_dir_all(&rt_dir).expect("rt dir");
    let rt_bin = rt_dir.join("llama-mtmd-cli.exe");
    fs::write(&rt_bin, b"EXE").expect("write fake cli");

    let mut active_runtimes = std::collections::BTreeMap::new();
    active_runtimes.insert("gguf".to_string(), "llama-cpp-cpu".to_string());
    config
        .update(
            museum_image_generator_lib::model::settings::PartialAppSettings {
                model_storage_dir: Some(Some(models_dir.to_string_lossy().into_owned())),
                active_runtimes: Some(active_runtimes),
                ..Default::default()
            },
        )
        .expect("save settings");

    let ort_runtime = OrtRuntimeCore::with_factory(
        config.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        StubOrtFactory,
    );
    let vlm_runtime = VlmRuntimeCore::with_runner(
        config.clone(),
        model_manager.clone(),
        runtime_manager,
        Arc::new(CountingVlmRunner::default()),
    );

    let queue = JobQueue::new(1);
    let emitter_edit = Arc::new(RecordingProgressEmitter::default());
    let blueprint = YtThumbnailBlueprint {
        frame_index: 0,
        headline: "ORIGINAL".to_string(),
        template_id: YtBlueprintTemplateId::BoldLeft,
        face_placement: YtBlueprintFacePlacement::None,
        color_grade: YtColorGrade::Vibrant,
        accent_hex: "#FACC15".to_string(),
    };
    let mut options = serde_json::Map::new();
    options.insert("mode".to_string(), serde_json::json!("ai_edit"));
    options.insert("instruction".to_string(), serde_json::json!("add object"));
    options.insert("aspect_ratio".to_string(), serde_json::json!("16:9"));
    options.insert(
        "preview_path".to_string(),
        serde_json::json!(preview.to_string_lossy().to_string()),
    );
    options.insert(
        "blueprint".to_string(),
        serde_json::to_value(&blueprint).expect("blueprint json"),
    );
    options.insert(
        "mask_png_base64".to_string(),
        serde_json::json!(mask_data_url),
    );

    let handle = enqueue_yt_analyze_job_with_deps(
        &queue,
        JobPayload {
            inputs: vec![preview.to_string_lossy().into_owned()],
            output_dir: None,
            options,
        },
        Arc::clone(&emitter_edit) as Arc<dyn ProgressEmitter>,
        YtJobDeps::<_, _, _, _, LocalSdProcessRunner> {
            cache_dir,
            sidecar_runner: Arc::new(FakeYtPipelineSidecar {
                sparse_metadata: false,
                fail_audio_extract: false,
            }),
            disk_checker: Arc::new(GenerousDiskChecker),
            config_store: config,
            model_manager,
            ort_runtime,
            vlm_runtime,
            sd_runtime: None,
            session_store: YtSessionStore::default(),
        },
    )
    .expect("enqueue masked fallback ai_edit job");

    let done = wait_for_terminal_event(&emitter_edit, &handle.job_id).await;
    // Without an installed VLM catalog entry or SD runtime, this cleanly surfaces ErrModelMissing("flux2-klein-4b")
    // OR if VLM runs, emits generative_mode_unavailable_fallback.
    if done.status == JobStatus::Failed {
        assert_eq!(done.error_code.as_deref(), Some("ErrModelMissing"));
    } else {
        assert_eq!(done.status, JobStatus::Completed);
        let res = done.result.expect("ai_edit result");
        assert_eq!(
            res.get("used_generative_mode"),
            Some(&serde_json::json!(false))
        );
        let warnings = res
            .get("warnings")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        assert!(
            warnings
                .iter()
                .any(|w| w.as_str() == Some("generative_mode_unavailable_fallback")),
            "expected generative_mode_unavailable_fallback warning, got {:?}",
            warnings
        );
    }
}

#[test]
fn heuristic_cues_require_whole_words_and_non_ascii_accent_hex_never_panics() {
    let dir = TempDirGuard::new("word_boundary_and_hex");
    let frames = make_scored_frames(dir.path(), 3);

    // "bright" contains "right", "school" contains "cool", "landmark" contains "dark".
    let res = plan_heuristic_blueprints(&YtBlueprintPlanRequest {
        metadata: sample_metadata_with_chapters(),
        transcript: YtTranscript::empty(),
        candidates: frames,
        custom_instructions: "Bright lighting inside a school vlog near a landmark".to_string(),
        output_count: 2,
        language: YtVlmLanguage::En,
        has_custom_face: true,
        model_id: None,
    })
    .expect("plan ok");
    assert_eq!(res.concepts[0].color_grade, YtColorGrade::Vibrant);

    // 6-byte non-ASCII UTF-8 string ("aééa" = 1+2+2+1 = 6 bytes) must not panic in parse_hex_rgb.
    let raw_img = dir.path().join("raw.png");
    RgbImage::from_pixel(320, 180, Rgb([50, 90, 140]))
        .save(&raw_img)
        .expect("save raw");
    let bad_hex_bp = YtThumbnailBlueprint {
        frame_index: 0,
        headline: "TEST".to_string(),
        template_id: YtBlueprintTemplateId::BoldLeft,
        face_placement: YtBlueprintFacePlacement::None,
        color_grade: YtColorGrade::Vibrant,
        accent_hex: "#aééa".to_string(),
    };
    let out_jpg = dir.path().join("out.jpg");
    let variant = finalize_generated_variant(
        &raw_img,
        &bad_hex_bp,
        YtCanvasAspect::Landscape16x9,
        &out_jpg,
        0,
    )
    .expect("non-ascii accent_hex must be ignored without panicking");
    assert_eq!((variant.width, variant.height), (1280, 720));
}

#[test]
fn resolve_flux_companion_paths_rejects_model_directory_outside_storage_root() {
    let dir = TempDirGuard::new("flux_escape");
    let models_dir = dir.path().join("models");
    let outside_dir = dir.path().join("outside");
    fs::create_dir_all(&models_dir).expect("models dir");
    fs::create_dir_all(&outside_dir).expect("outside dir");

    let outside_model = outside_dir.join("flux2-klein-4b.gguf");
    let outside_llm = outside_dir.join("qwen3-4b-pruned.gguf");
    let outside_vae = outside_dir.join("flux2-ae.safetensors");
    fs::write(&outside_model, b"GGUF").expect("write model");
    fs::write(&outside_llm, b"GGUF").expect("write llm");
    fs::write(&outside_vae, b"SAFE").expect("write vae");

    let companions = resolve_flux_companion_paths(&outside_model, &models_dir);
    assert_eq!(companions.text_encoder_path, None);
    assert_eq!(companions.vae_path, None);
}

struct SpawnErrorThenOkSdRunner {
    calls: Arc<AtomicUsize>,
}

impl SdProcessRunner for SpawnErrorThenOkSdRunner {
    fn run(
        &self,
        invocation: SdProcessInvocation,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<SdProcessOutput, AppError>> + Send>> {
        let idx = self.calls.fetch_add(1, Ordering::SeqCst);
        if idx == 0 {
            return Box::pin(async {
                Err(AppError::ErrValidation(
                    "Failed to launch local stable-diffusion.cpp binary: missing vulkan-1.dll"
                        .to_string(),
                ))
            });
        }
        if let Some(pos) = invocation.args.iter().position(|a| a == "-o")
            && let Some(out_path) = invocation.args.get(pos + 1)
        {
            RgbImage::from_pixel(768, 448, Rgb([60, 110, 170]))
                .save(out_path)
                .expect("write cpu fallback png");
        }
        Box::pin(async {
            Ok(SdProcessOutput {
                status_code: 0,
                stdout: "cpu fallback ok".to_string(),
                stderr: String::new(),
            })
        })
    }
}

#[tokio::test]
async fn sd_runtime_falls_back_on_gpu_spawn_error_and_fails_cleanly_when_no_cpu_pack_installed() {
    // Case A: GPU pack fails to launch (ErrValidation), CPU pack IS installed -> falls back to CPU.
    let dir_a = TempDirGuard::new("sd_spawn_fb");
    let (_, _) = setup_sd_runtime(dir_a.path(), true);
    let config_a = ConfigStore::with_defaults(dir_a.path().join("settings.json"));
    let model_manager_a = ModelManager::new(
        config_a.clone(),
        dir_a.path().join("models"),
        Arc::new(NoopModelDownloadEmitter),
    );
    let rt_manifest_a = RuntimeManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        runtimes: vec![
            dummy_runtime_entry(
                "sd-cpp-vulkan-win-x64",
                RuntimeFormat::StableDiffusion,
                RuntimeBackendType::Vulkan,
                "sd-cli.exe",
            ),
            dummy_runtime_entry(
                "sd-cpp-cpu-win-x64",
                RuntimeFormat::StableDiffusion,
                RuntimeBackendType::Cpu,
                "sd-cli.exe",
            ),
        ],
    };
    let rt_manager_a = RuntimeManager::with_dependencies(
        dir_a.path().join("runtimes"),
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: Some(rt_manifest_a),
        },
    );
    let sd_a = SdRuntimeCore::with_runner(
        config_a,
        model_manager_a,
        rt_manager_a,
        Arc::new(SpawnErrorThenOkSdRunner {
            calls: Arc::new(AtomicUsize::new(0)),
        }),
    );
    let out_a = sd_a
        .generate(
            &SdGenerateRequest {
                model_id: None,
                prompt: "clean studio backdrop".to_string(),
                negative_prompt: String::new(),
                reference_images: Vec::new(),
                target_width: 1280,
                target_height: 720,
                output_path: dir_a.path().join("a.png"),
                seed: Some(1),
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect("GPU spawn failure must fall back to installed CPU pack");
    assert!(out_a.used_cpu_fallback);
    assert_eq!(out_a.runtime_id, "sd-cpp-cpu-win-x64");
    assert_eq!(out_a.backend_type, RuntimeBackendType::Cpu);

    // Case B: GPU pack fails and NO CPU pack is installed -> must return ErrGpuExecution (never lie about CPU).
    let dir_b = TempDirGuard::new("sd_no_cpu_pack");
    let config_b = ConfigStore::with_defaults(dir_b.path().join("settings.json"));
    let models_dir_b = dir_b.path().join("models");
    let runtimes_dir_b = dir_b.path().join("runtimes");
    fs::create_dir_all(&models_dir_b).expect("models dir");
    fs::create_dir_all(&runtimes_dir_b).expect("runtimes dir");
    let manifest_b = ModelManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        models: vec![ModelManifestEntry {
            id: "flux2-klein-4b-q4km".to_string(),
            name: "FLUX.2-klein-4B".to_string(),
            feature: ModelFeature::YtGenerative,
            version: "1.0.0".to_string(),
            format: ModelFormat::Gguf,
            url: "https://example.com/flux.gguf".to_string(),
            sha256: "f".repeat(64),
            size_bytes: 3_600_000_000,
            license: "Apache-2.0".to_string(),
            default: true,
            min_ram_mb: 8192,
            companions: Vec::new(),
        }],
    };
    write_manifest_cache(&models_dir_b, &manifest_b).expect("write manifest");
    fs::write(models_dir_b.join("flux2-klein-4b-q4km.gguf"), b"GGUF").expect("write flux");
    install_fake_runtime_packs(&runtimes_dir_b, &[("sd-cpp-vulkan-win-x64", "sd-cli.exe")]);
    let rt_manifest_b = RuntimeManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        runtimes: vec![dummy_runtime_entry(
            "sd-cpp-vulkan-win-x64",
            RuntimeFormat::StableDiffusion,
            RuntimeBackendType::Vulkan,
            "sd-cli.exe",
        )],
    };
    let mm_b = ModelManager::new(
        config_b.clone(),
        models_dir_b,
        Arc::new(NoopModelDownloadEmitter),
    );
    let rm_b = RuntimeManager::with_dependencies(
        runtimes_dir_b,
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: Some(rt_manifest_b),
        },
    );
    let sd_b = SdRuntimeCore::with_runner(
        config_b,
        mm_b,
        rm_b,
        Arc::new(ScriptedSdRunner {
            fail_first_gpu: Arc::new(AtomicUsize::new(0)),
            seen_args: Mutex::new(Vec::new()),
        }),
    );
    let err_b = sd_b
        .generate(
            &SdGenerateRequest {
                model_id: None,
                prompt: "clean studio backdrop".to_string(),
                negative_prompt: String::new(),
                reference_images: Vec::new(),
                target_width: 1280,
                target_height: 720,
                output_path: dir_b.path().join("b.png"),
                seed: Some(1),
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await;
    assert!(
        matches!(err_b, Err(AppError::ErrGpuExecution(_))),
        "expected ErrGpuExecution when GPU fails and no CPU SD pack is installed, got {:?}",
        err_b
    );
}

#[tokio::test]
async fn yt_ai_edit_generative_without_vlm_rejects_missing_preview_path() {
    let dir = TempDirGuard::new("ai_edit_no_frame");
    let cache_dir = dir.path().join("cache");
    fs::create_dir_all(&cache_dir).expect("cache dir");
    let (sd_runtime, _) = setup_sd_runtime(dir.path(), false);
    let config = ConfigStore::with_defaults(dir.path().join("settings.json"));
    let model_manager = ModelManager::new(
        config.clone(),
        dir.path().join("models"),
        Arc::new(NoopModelDownloadEmitter),
    );
    let runtime_manager = RuntimeManager::with_dependencies(
        dir.path().join("runtimes"),
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(mock_gpu_survey()),
            manifest_override: None,
        },
    );
    let ort_runtime = OrtRuntimeCore::with_factory(
        config.clone(),
        model_manager.clone(),
        OrtRuntimeConfig::default(),
        StubOrtFactory,
    );
    let vlm_runtime = VlmRuntimeCore::with_runner(
        config.clone(),
        model_manager.clone(),
        runtime_manager,
        Arc::new(CountingVlmRunner::default()),
    );
    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingProgressEmitter::default());
    let blueprint = YtThumbnailBlueprint {
        frame_index: 0,
        headline: "TEST".to_string(),
        template_id: YtBlueprintTemplateId::BoldLeft,
        face_placement: YtBlueprintFacePlacement::None,
        color_grade: YtColorGrade::Vibrant,
        accent_hex: "#FACC15".to_string(),
    };
    let mut options = serde_json::Map::new();
    options.insert("mode".to_string(), serde_json::json!("ai_edit"));
    options.insert(
        "instruction".to_string(),
        serde_json::json!("Make dramatic"),
    );
    options.insert(
        "blueprint".to_string(),
        serde_json::to_value(&blueprint).expect("bp"),
    );
    options.insert("generative_mode".to_string(), serde_json::json!(true));

    let handle = enqueue_yt_analyze_job_with_deps(
        &queue,
        JobPayload {
            inputs: Vec::new(),
            output_dir: None,
            options,
        },
        Arc::clone(&emitter) as Arc<dyn ProgressEmitter>,
        YtJobDeps::<_, _, _, _, _> {
            cache_dir,
            sidecar_runner: Arc::new(FakeYtPipelineSidecar {
                sparse_metadata: false,
                fail_audio_extract: false,
            }),
            disk_checker: Arc::new(GenerousDiskChecker),
            config_store: config,
            model_manager,
            ort_runtime,
            vlm_runtime,
            sd_runtime: Some(sd_runtime),
            session_store: YtSessionStore::default(),
        },
    )
    .expect("enqueue");

    let done = wait_for_terminal_event(&emitter, &handle.job_id).await;
    assert_eq!(done.status, JobStatus::Failed);
    assert_eq!(done.error_code.as_deref(), Some("ErrValidation"));
    assert!(
        done.error_message
            .as_deref()
            .is_some_and(|msg| !msg.is_empty()),
        "failed JobProgressEvent must carry sanitized error_message detail"
    );
}

struct BackendStatusSdRunner {
    fail_backends: Vec<String>,
    seen_binaries: Mutex<Vec<String>>,
}

impl SdProcessRunner for BackendStatusSdRunner {
    fn run(
        &self,
        invocation: SdProcessInvocation,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<SdProcessOutput, AppError>> + Send>> {
        let bin_str = invocation.binary_path.to_string_lossy().into_owned();
        self.seen_binaries
            .lock()
            .expect("lock bins")
            .push(bin_str.clone());
        let should_fail = self.fail_backends.iter().any(|pat| bin_str.contains(pat));
        let out_path = invocation
            .args
            .windows(2)
            .find(|w| w[0] == "-o")
            .map(|w| PathBuf::from(&w[1]));

        Box::pin(async move {
            if should_fail {
                return Ok(SdProcessOutput {
                    status_code: -1073741515,
                    stdout: String::new(),
                    stderr: String::new(),
                });
            }
            if let Some(path) = out_path {
                RgbImage::from_pixel(64, 64, Rgb([40, 120, 200]))
                    .save(&path)
                    .expect("write mock sd output");
            }
            Ok(SdProcessOutput {
                status_code: 0,
                stdout: "ok".to_string(),
                stderr: String::new(),
            })
        })
    }
}

#[tokio::test]
async fn sd_runtime_falls_back_from_rocm_to_vulkan_before_cpu_and_surfaces_real_pack_error() {
    use museum_image_generator_lib::model::settings::PartialAppSettings;

    let amd_survey = HardwareSurvey {
        os: "windows".to_string(),
        cpu: CpuInfo {
            name: "Test AMD CPU".to_string(),
            arch: "x86_64".to_string(),
            logical_cores: 8,
            simd_features: vec!["x86_64".to_string(), "avx2".to_string()],
            compatible: true,
        },
        ram_mb: Some(16384),
        vram_mb: Some(8192),
        gpus: vec![GpuInfo {
            name: "AMD Radeon RX 9060 XT".to_string(),
            vendor: GpuVendor::Amd,
            vram_mb: Some(8192),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        directml_available: true,
        recommended_provider: ExecutionProvider::DirectMl,
    };

    let dir = TempDirGuard::new("sd_rocm_to_vk");
    let config = ConfigStore::with_defaults(dir.path().join("settings.json"));
    let models_dir = dir.path().join("models");
    let runtimes_dir = dir.path().join("runtimes");
    fs::create_dir_all(&models_dir).expect("models dir");
    fs::create_dir_all(&runtimes_dir).expect("runtimes dir");

    let manifest = ModelManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        models: vec![ModelManifestEntry {
            id: "flux2-klein-4b-q4km".to_string(),
            name: "FLUX.2-klein-4B".to_string(),
            feature: ModelFeature::YtGenerative,
            version: "1.0.0".to_string(),
            format: ModelFormat::Gguf,
            url: "https://example.com/flux.gguf".to_string(),
            sha256: "b".repeat(64),
            size_bytes: 1024,
            license: "Apache-2.0".to_string(),
            default: true,
            min_ram_mb: 8192,
            companions: Vec::new(),
        }],
    };
    write_manifest_cache(&models_dir, &manifest).expect("write manifest");
    fs::write(models_dir.join("flux2-klein-4b-q4km.gguf"), b"GGUF").expect("write flux");

    install_fake_runtime_packs(
        &runtimes_dir,
        &[
            ("sd-cpp-rocm-win-x64", "sd-cli.exe"),
            ("sd-cpp-vulkan-win-x64", "sd-cli.exe"),
            ("sd-cpp-cpu-win-x64", "sd-cli.exe"),
        ],
    );
    let rt_manifest = RuntimeManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        runtimes: vec![
            dummy_runtime_entry(
                "sd-cpp-rocm-win-x64",
                RuntimeFormat::StableDiffusion,
                RuntimeBackendType::Rocm,
                "sd-cli.exe",
            ),
            dummy_runtime_entry(
                "sd-cpp-vulkan-win-x64",
                RuntimeFormat::StableDiffusion,
                RuntimeBackendType::Vulkan,
                "sd-cli.exe",
            ),
            dummy_runtime_entry(
                "sd-cpp-cpu-win-x64",
                RuntimeFormat::StableDiffusion,
                RuntimeBackendType::Cpu,
                "sd-cli.exe",
            ),
        ],
    };

    let mm = ModelManager::new(
        config.clone(),
        models_dir,
        Arc::new(NoopModelDownloadEmitter),
    );
    let rm = RuntimeManager::with_dependencies(
        runtimes_dir,
        RuntimeManagerDependencies {
            http_client: reqwest::Client::new(),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            disk_checker: Arc::new(GenerousDiskChecker),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            hardware_override: Some(amd_survey),
            manifest_override: Some(rt_manifest),
        },
    );

    // 1. On Windows AMD without rocblas.dll/hipblas.dll, auto-ranking prefers Vulkan over ROCm.
    #[cfg(windows)]
    {
        let auto_selected = rm
            .resolve_active_runtime(RuntimeFormat::StableDiffusion, &config.get().expect("cfg"))
            .expect("resolve auto SD runtime");
        assert_eq!(auto_selected.pack.id, "sd-cpp-vulkan-win-x64");
    }

    // 2. When user explicitly selects ROCm and it fails with STATUS_DLL_NOT_FOUND (-1073741515),
    //    sd_runtime falls back to installed Vulkan BEFORE touching CPU.
    let mut active = BTreeMap::new();
    active.insert(
        "stable_diffusion".to_string(),
        "sd-cpp-rocm-win-x64".to_string(),
    );
    config
        .update(PartialAppSettings {
            active_runtimes: Some(active),
            ..Default::default()
        })
        .expect("set active rocm");

    let runner_vk_ok = Arc::new(BackendStatusSdRunner {
        fail_backends: vec!["sd-cpp-rocm-win-x64".to_string()],
        seen_binaries: Mutex::new(Vec::new()),
    });
    let sd_vk = SdRuntimeCore::with_runner(
        config.clone(),
        mm.clone(),
        rm.clone(),
        Arc::clone(&runner_vk_ok),
    );
    let out = sd_vk
        .generate(
            &SdGenerateRequest {
                model_id: None,
                prompt: "add cartoon fish".to_string(),
                negative_prompt: String::new(),
                reference_images: Vec::new(),
                target_width: 1280,
                target_height: 720,
                output_path: dir.path().join("vk_ok.png"),
                seed: Some(1),
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect("ROCm DLL failure must recover via Vulkan pack");
    assert_eq!(out.runtime_id, "sd-cpp-vulkan-win-x64");
    assert_eq!(out.backend_type, RuntimeBackendType::Vulkan);
    assert!(!out.used_cpu_fallback);
    {
        let bins = runner_vk_ok.seen_binaries.lock().expect("lock bins");
        assert_eq!(bins.len(), 2);
        assert!(bins[0].contains("sd-cpp-rocm-win-x64"));
        assert!(bins[1].contains("sd-cpp-vulkan-win-x64"));
    }

    // 3. When ROCm, Vulkan, AND CPU all fail, surface ErrGpuExecution with pack ID + exit code.
    let runner_all_fail = Arc::new(BackendStatusSdRunner {
        fail_backends: vec![
            "sd-cpp-rocm-win-x64".to_string(),
            "sd-cpp-vulkan-win-x64".to_string(),
            "sd-cpp-cpu-win-x64".to_string(),
        ],
        seen_binaries: Mutex::new(Vec::new()),
    });
    let sd_fail = SdRuntimeCore::with_runner(config, mm, rm, Arc::clone(&runner_all_fail));
    let err = sd_fail
        .generate(
            &SdGenerateRequest {
                model_id: None,
                prompt: "add cartoon fish".to_string(),
                negative_prompt: String::new(),
                reference_images: Vec::new(),
                target_width: 1280,
                target_height: 720,
                output_path: dir.path().join("all_fail.png"),
                seed: Some(2),
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect_err("all failing packs must return ErrGpuExecution");
    assert_eq!(err.code(), "ErrGpuExecution");
    let msg = err.to_string();
    assert!(msg.contains("sd-cpp-vulkan-win-x64"), "got: {msg}");
    assert!(msg.contains("-1073741515"), "got: {msg}");
}
