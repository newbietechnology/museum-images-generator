use image::{Rgb, RgbImage};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::provider::{
    CpuInfo, ExecutionProvider, GpuInfo, GpuVendor, HardwareSurvey,
};
use museum_image_generator_lib::model::runtime::{
    RuntimeBackendType, RuntimeChannel, RuntimeFormat, RuntimeManifest, RuntimeManifestEntry,
};
use museum_image_generator_lib::model::settings::{PartialAppSettings, PerformanceProfile};
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    NoopModelDownloadEmitter, SystemDiskSpaceChecker,
};
use museum_image_generator_lib::services::runtime_manager::{
    DefaultRuntimeArchiveExtractor, NoopRuntimeDownloadEmitter, RuntimeManager,
    RuntimeManagerDependencies,
};
use museum_image_generator_lib::services::vlm_runtime::{
    MAX_VLM_IMAGE_WIDTH, MAX_VLM_VRAM_BUDGET_MB, VlmInferenceRequest, VlmModelTier,
    VlmProcessInvocation, VlmProcessOutput, VlmProcessRunner, VlmRuntimeCore, build_llama_cli_args,
    compute_vlm_budget, parse_llama_list_devices_has_gpu, resolve_mmproj_path,
};
use std::collections::BTreeMap;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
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

fn sample_gpu_hardware(vram_mb: u64) -> HardwareSurvey {
    HardwareSurvey {
        os: "windows".to_string(),
        cpu: CpuInfo {
            name: "Test CPU".to_string(),
            arch: "x86_64".to_string(),
            logical_cores: 8,
            simd_features: vec!["x86_64".to_string(), "avx".to_string(), "avx2".to_string()],
            compatible: true,
        },
        ram_mb: Some(16_384),
        vram_mb: Some(vram_mb),
        gpus: vec![GpuInfo {
            name: "NVIDIA GeForce RTX 4060 Laptop GPU".to_string(),
            vendor: GpuVendor::Nvidia,
            vram_mb: Some(vram_mb),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        directml_available: true,
        recommended_provider: ExecutionProvider::Auto,
    }
}

fn fake_runtime_manifest() -> RuntimeManifest {
    RuntimeManifest {
        manifest_version: 2,
        updated_at: "2026-12-26T10:00:00Z".to_string(),
        runtimes: vec![
            RuntimeManifestEntry {
                id: "llama-cpp-cpu-win-x64".to_string(),
                name: "CPU llama.cpp".to_string(),
                format: RuntimeFormat::Gguf,
                backend_type: RuntimeBackendType::Cpu,
                channel: RuntimeChannel::Stable,
                version: "b13718".to_string(),
                description: "CPU pack".to_string(),
                release_notes: "notes".to_string(),
                url: "https://example.com/cpu.zip".to_string(),
                sha256: "a".repeat(64),
                size_bytes: 1024,
                license: "MIT".to_string(),
                archive_filename: "cpu.zip".to_string(),
                entrypoint_binary: "llama-server.exe".to_string(),
                required_simd: vec!["x86_64".to_string()],
                min_vram_mb: 0,
            },
            RuntimeManifestEntry {
                id: "llama-cpp-cuda-win-x64".to_string(),
                name: "CUDA llama.cpp".to_string(),
                format: RuntimeFormat::Gguf,
                backend_type: RuntimeBackendType::Cuda,
                channel: RuntimeChannel::Stable,
                version: "b13718".to_string(),
                description: "CUDA pack".to_string(),
                release_notes: "notes".to_string(),
                url: "https://example.com/cuda.zip".to_string(),
                sha256: "b".repeat(64),
                size_bytes: 2048,
                license: "MIT".to_string(),
                archive_filename: "cuda.zip".to_string(),
                entrypoint_binary: "llama-server.exe".to_string(),
                required_simd: vec!["x86_64".to_string()],
                min_vram_mb: 4096,
            },
        ],
    }
}

fn install_fake_runtime_pack(runtimes_dir: &Path, runtime_id: &str, version: &str) -> PathBuf {
    let pack_dir = runtimes_dir.join(runtime_id).join(version);
    fs::create_dir_all(&pack_dir).expect("create runtime pack dir");
    let server_bin = pack_dir.join("llama-server.exe");
    let mtmd_bin = pack_dir.join("llama-mtmd-cli.exe");
    let cli_bin = pack_dir.join("llama-cli.exe");
    fs::write(&server_bin, b"stub-server").expect("write server stub");
    fs::write(&mtmd_bin, b"stub-mtmd").expect("write mtmd stub");
    fs::write(&cli_bin, b"stub-cli").expect("write cli stub");

    let registry_path = runtimes_dir.join("installed_runtimes.json");
    let mut registry: serde_json::Value = if registry_path.is_file() {
        serde_json::from_str(&fs::read_to_string(&registry_path).expect("read registry"))
            .expect("parse registry")
    } else {
        serde_json::json!({ "runtimes": {} })
    };
    registry["runtimes"][runtime_id] = serde_json::json!({
        "runtime_id": runtime_id,
        "version": version,
        "channel": "stable",
        "installed_dir": pack_dir.to_string_lossy(),
        "entrypoint_path": server_bin.to_string_lossy(),
        "sha256": "a".repeat(64),
        "size_bytes": 1024
    });
    fs::write(
        &registry_path,
        serde_json::to_string_pretty(&registry).expect("serialize registry"),
    )
    .expect("write installed_runtimes.json");

    pack_dir
}

fn setup_test_services(
    root: &Path,
    install_model: bool,
    with_mmproj: bool,
    install_runtimes: &[&str],
    vram_mb: u64,
    ep: ExecutionProvider,
) -> (ConfigStore, ModelManager, RuntimeManager) {
    let settings_path = root.join("settings.json");
    let models_dir = root.join("models");
    let runtimes_dir = root.join("runtimes");
    fs::create_dir_all(&models_dir).expect("create models dir");
    fs::create_dir_all(&runtimes_dir).expect("create runtimes dir");

    let config = ConfigStore::with_defaults(settings_path);
    let mut active_runtimes = BTreeMap::new();
    if let Some(first) = install_runtimes.first() {
        active_runtimes.insert("gguf".to_string(), (*first).to_string());
    }
    config
        .update(PartialAppSettings {
            execution_provider: Some(ep),
            model_storage_dir: Some(Some(models_dir.to_string_lossy().into_owned())),
            active_runtimes: Some(active_runtimes),
            ..PartialAppSettings::default()
        })
        .expect("update test config");

    if install_model {
        fs::write(models_dir.join("smolvlm-500m-instruct.gguf"), b"GGUF-stub")
            .expect("write fake gguf");
        if with_mmproj {
            fs::write(
                models_dir.join("smolvlm-500m-instruct.mmproj.gguf"),
                b"MMPROJ-stub",
            )
            .expect("write fake mmproj");
        }
    }

    for runtime_id in install_runtimes {
        install_fake_runtime_pack(&runtimes_dir, runtime_id, "b13718");
    }

    let model_manager = ModelManager::new(
        config.clone(),
        models_dir,
        Arc::new(NoopModelDownloadEmitter),
    );
    let runtime_manager = RuntimeManager::with_dependencies(
        runtimes_dir,
        RuntimeManagerDependencies {
            manifest_override: Some(fake_runtime_manifest()),
            hardware_override: Some(sample_gpu_hardware(vram_mb)),
            disk_checker: Arc::new(SystemDiskSpaceChecker),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );

    (config, model_manager, runtime_manager)
}

#[derive(Clone)]
struct RecordingRunner {
    calls: Arc<Mutex<Vec<VlmProcessInvocation>>>,
    responses: Arc<Mutex<Vec<Result<VlmProcessOutput, AppError>>>>,
    observed_image_dims: Arc<Mutex<Vec<(u32, u32)>>>,
}

impl RecordingRunner {
    fn with_responses(responses: Vec<Result<VlmProcessOutput, AppError>>) -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            responses: Arc::new(Mutex::new(responses)),
            observed_image_dims: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl VlmProcessRunner for RecordingRunner {
    fn run(
        &self,
        invocation: VlmProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<VlmProcessOutput, AppError>> + Send>> {
        let calls = Arc::clone(&self.calls);
        let responses = Arc::clone(&self.responses);
        let dims = Arc::clone(&self.observed_image_dims);
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(AppError::ErrCancelled);
            }
            for window in invocation.args.windows(2) {
                if window[0] == "--image" {
                    let img = image::open(&window[1]).expect("open prepared temp image");
                    dims.lock()
                        .expect("lock dims")
                        .push((img.width(), img.height()));
                }
            }
            calls.lock().expect("lock calls").push(invocation);
            let mut guard = responses.lock().expect("lock responses");
            if guard.is_empty() {
                Ok(VlmProcessOutput {
                    status_code: 0,
                    stdout: r#"{"concepts":[]}"#.to_string(),
                    stderr: String::new(),
                })
            } else {
                guard.remove(0)
            }
        })
    }
}

struct BlockingRunner {
    started: Arc<Notify>,
    release: Arc<Notify>,
}

impl VlmProcessRunner for BlockingRunner {
    fn run(
        &self,
        _invocation: VlmProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<VlmProcessOutput, AppError>> + Send>> {
        let started = Arc::clone(&self.started);
        let release = Arc::clone(&self.release);
        Box::pin(async move {
            started.notify_one();
            tokio::select! {
                _ = cancel.cancelled() => Err(AppError::ErrCancelled),
                _ = release.notified() => Ok(VlmProcessOutput {
                    status_code: 0,
                    stdout: r#"{"titles":["Title A","Title B","Title C"]}"#.to_string(),
                    stderr: String::new(),
                }),
            }
        })
    }
}

#[test]
fn classifies_curated_vlm_tiers_and_enforces_6gb_vram_budget() {
    assert_eq!(
        VlmModelTier::classify("smolvlm-500m-instruct", "SmolVLM-500M-Instruct-Q8_0.gguf"),
        VlmModelTier::SmolVlm500M
    );
    assert_eq!(
        VlmModelTier::classify(
            "smolvlm2-2-2b-instruct-gguf",
            "SmolVLM2-2.2B-Instruct-Q4_K_M.gguf"
        ),
        VlmModelTier::SmolVlm2_2_2B
    );
    assert_eq!(
        VlmModelTier::classify("qwen3-vl-2b-instruct", "Qwen3-VL-2B-Instruct-Q4_K_M.gguf"),
        VlmModelTier::Qwen3Vl2B
    );
    assert_eq!(
        VlmModelTier::classify("qwen3-vl-4b-instruct", "Qwen3-VL-4B-Instruct-Q4_K_M.gguf"),
        VlmModelTier::Qwen3Vl4B
    );

    for tier in [
        VlmModelTier::SmolVlm500M,
        VlmModelTier::SmolVlm2_2_2B,
        VlmModelTier::Qwen3Vl2B,
        VlmModelTier::Qwen3Vl4B,
        VlmModelTier::GenericGguf,
    ] {
        let budget = compute_vlm_budget(
            tier,
            RuntimeBackendType::Cuda,
            ExecutionProvider::Auto,
            PerformanceProfile::Balanced,
            6144,
            8,
            1024,
        );
        assert!(
            budget.estimated_peak_vram_mb <= MAX_VLM_VRAM_BUDGET_MB,
            "tier {tier:?} exceeded 6 GB cap: {}",
            budget.estimated_peak_vram_mb
        );
        assert!(budget.gpu_layers > 0);
        assert!(budget.ctx_size >= 2048);
    }

    let cpu_budget = compute_vlm_budget(
        VlmModelTier::Qwen3Vl4B,
        RuntimeBackendType::Cuda,
        ExecutionProvider::Cpu,
        PerformanceProfile::Eco,
        8192,
        8,
        512,
    );
    assert_eq!(cpu_budget.gpu_layers, 0);
    assert_eq!(cpu_budget.ctx_size, 2048);
    assert!(cpu_budget.threads <= 2);
}

#[test]
fn resolves_mmproj_from_canonical_model_storage_dir() {
    let dir = TempDirGuard::new("mmproj");
    let model_path = dir.path().join("qwen3-vl-2b-instruct.gguf");
    fs::write(&model_path, b"gguf").expect("write model");
    fs::write(dir.path().join("mmproj-unrelated-model.gguf"), b"other").expect("write unrelated");
    fs::write(
        dir.path().join("mmproj-Qwen3-VL-4B-Q8_0.gguf"),
        b"wrong-size",
    )
    .expect("write sibling 4b mmproj");
    assert_eq!(
        resolve_mmproj_path(&model_path, "qwen3-vl-2b-instruct"),
        None,
        "must not pair Qwen3-VL-4B mmproj with Qwen3-VL-2B"
    );

    let matching = dir.path().join("mmproj-Qwen3-VL-2B-Q8_0.gguf");
    fs::write(&matching, b"mmproj").expect("write matching mmproj");
    assert_eq!(
        resolve_mmproj_path(&model_path, "qwen3-vl-2b-instruct"),
        Some(matching)
    );
}

#[tokio::test]
async fn infer_acquires_and_immediately_releases_model_and_runtime_leases() {
    let dir = TempDirGuard::new("vlm_leases");
    let (config, model_manager, runtime_manager) = setup_test_services(
        dir.path(),
        true,
        false,
        &["llama-cpp-cpu-win-x64"],
        0,
        ExecutionProvider::Cpu,
    );

    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let runner = Arc::new(BlockingRunner {
        started: Arc::clone(&started),
        release: Arc::clone(&release),
    });
    let vlm = VlmRuntimeCore::with_runner(
        config,
        model_manager.clone(),
        runtime_manager.clone(),
        runner,
    );
    let cancel = CancellationToken::new();

    let vlm_task = vlm.clone();
    let cancel_task = cancel.clone();
    let handle = tokio::spawn(async move {
        vlm_task
            .infer(
                &VlmInferenceRequest {
                    model_id: None,
                    system_prompt: "Output JSON only.".to_string(),
                    user_prompt: "Generate titles".to_string(),
                    image_paths: Vec::new(),
                    max_tokens: 256,
                    temperature: 0.4,
                    timeout: Duration::from_secs(30),
                },
                &cancel_task,
            )
            .await
    });

    started.notified().await;
    assert_eq!(vlm.active_sessions(), 1);
    assert!(
        matches!(
            model_manager.delete_model("smolvlm-500m-instruct"),
            Err(AppError::ErrValidation(_))
        ),
        "model lease must block delete_model while VLM is active"
    );
    assert!(
        matches!(
            runtime_manager.delete_runtime("llama-cpp-cpu-win-x64"),
            Err(AppError::ErrValidation(_))
        ),
        "runtime lease must block delete_runtime while VLM is active"
    );

    release.notify_one();
    let out = handle.await.expect("join task").expect("vlm infer ok");
    assert_eq!(out.model_id, "smolvlm-500m-instruct");
    assert_eq!(vlm.active_sessions(), 0);

    model_manager
        .delete_model("smolvlm-500m-instruct")
        .expect("model lease must be released immediately after VLM returns");
    runtime_manager
        .delete_runtime("llama-cpp-cpu-win-x64")
        .expect("runtime lease must be released immediately after VLM returns");
}

#[tokio::test]
async fn infer_resizes_large_images_to_512px_and_cleans_up_temp_dir_on_completion() {
    let dir = TempDirGuard::new("vlm_images");
    let (config, model_manager, runtime_manager) = setup_test_services(
        dir.path(),
        true,
        true,
        &["llama-cpp-cuda-win-x64"],
        6144,
        ExecutionProvider::Auto,
    );

    let frame_path = dir.path().join("frame_0.png");
    let wide = RgbImage::from_pixel(1280, 720, Rgb([40, 120, 200]));
    wide.save(&frame_path).expect("save test frame");

    let runner = Arc::new(RecordingRunner::with_responses(vec![Ok(
        VlmProcessOutput {
            status_code: 0,
            stdout: r#"{"concepts":[]}"#.to_string(),
            stderr: String::new(),
        },
    )]));
    let vlm =
        VlmRuntimeCore::with_runner(config, model_manager, runtime_manager, Arc::clone(&runner));

    let out = vlm
        .infer(
            &VlmInferenceRequest {
                model_id: None,
                system_prompt: "You are a thumbnail strategist.".to_string(),
                user_prompt: "Analyze frame".to_string(),
                image_paths: vec![frame_path],
                max_tokens: 512,
                temperature: 0.3,
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect("multimodal infer should succeed");

    assert!(out.used_multimodal);
    assert!(out.mmproj_path.is_some());
    assert_eq!(out.backend_type, RuntimeBackendType::Cuda);

    let observed = runner.observed_image_dims.lock().expect("lock dims");
    assert_eq!(observed.len(), 1);
    assert_eq!(observed[0].0, MAX_VLM_IMAGE_WIDTH);
    assert_eq!(observed[0].1, 288);

    let calls = runner.calls.lock().expect("lock calls");
    assert_eq!(calls.len(), 1);
    assert!(calls[0].binary_path.ends_with("llama-mtmd-cli.exe"));
    let prepared_img_arg = calls[0]
        .args
        .windows(2)
        .find(|w| w[0] == "--image")
        .map(|w| PathBuf::from(&w[1]))
        .expect("--image arg must be passed");
    assert!(
        !prepared_img_arg.exists(),
        "temporary resized VLM frame must be deleted immediately on drop"
    );
}

#[tokio::test]
async fn infer_falls_back_to_cpu_when_gpu_backend_fails_in_auto_mode() {
    let dir = TempDirGuard::new("vlm_fallback");
    let (config, model_manager, runtime_manager) = setup_test_services(
        dir.path(),
        true,
        false,
        &["llama-cpp-cuda-win-x64", "llama-cpp-cpu-win-x64"],
        6144,
        ExecutionProvider::Auto,
    );

    let runner = Arc::new(RecordingRunner::with_responses(vec![
        Ok(VlmProcessOutput {
            status_code: 1,
            stdout: String::new(),
            stderr: "CUDA out of memory".to_string(),
        }),
        Ok(VlmProcessOutput {
            status_code: 0,
            stdout: r#"{"titles":["A","B","C"]}"#.to_string(),
            stderr: String::new(),
        }),
    ]));
    let vlm =
        VlmRuntimeCore::with_runner(config, model_manager, runtime_manager, Arc::clone(&runner));

    let out = vlm
        .infer(
            &VlmInferenceRequest {
                model_id: None,
                system_prompt: "JSON".to_string(),
                user_prompt: "Titles".to_string(),
                image_paths: Vec::new(),
                max_tokens: 256,
                temperature: 0.4,
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect("Auto mode should retry on CPU and succeed");

    assert!(out.used_cpu_fallback);
    assert_eq!(out.backend_type, RuntimeBackendType::Cpu);
    assert_eq!(out.budget.gpu_layers, 0);
    assert_eq!(runner.calls.lock().expect("lock calls").len(), 2);
}

#[tokio::test]
async fn infer_returns_err_gpu_execution_when_gpu_fails_and_no_cpu_pack_installed() {
    let dir = TempDirGuard::new("vlm_gpu_err");
    let (config, model_manager, runtime_manager) = setup_test_services(
        dir.path(),
        true,
        false,
        &["llama-cpp-cuda-win-x64"],
        6144,
        ExecutionProvider::DirectMl,
    );

    let runner = Arc::new(RecordingRunner::with_responses(vec![Ok(
        VlmProcessOutput {
            status_code: 1,
            stdout: String::new(),
            stderr: "CUDA driver error".to_string(),
        },
    )]));
    let vlm = VlmRuntimeCore::with_runner(config, model_manager, runtime_manager, runner);

    let err = vlm
        .infer(
            &VlmInferenceRequest {
                model_id: None,
                system_prompt: "JSON".to_string(),
                user_prompt: "Titles".to_string(),
                image_paths: Vec::new(),
                max_tokens: 256,
                temperature: 0.4,
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect_err("GPU failure with no CPU pack must surface ErrGpuExecution");

    assert!(matches!(err, AppError::ErrGpuExecution(_)), "got {err:?}");
    assert_eq!(vlm.active_sessions(), 0);
}

#[tokio::test]
async fn infer_fails_with_err_model_missing_when_vlm_or_runtime_absent() {
    let dir = TempDirGuard::new("vlm_missing");
    let (config, model_manager, runtime_manager) = setup_test_services(
        dir.path(),
        false,
        false,
        &["llama-cpp-cpu-win-x64"],
        0,
        ExecutionProvider::Cpu,
    );
    let runner = Arc::new(RecordingRunner::with_responses(Vec::new()));
    let vlm = VlmRuntimeCore::with_runner(config, model_manager, runtime_manager, runner);

    let err = vlm
        .infer(
            &VlmInferenceRequest {
                model_id: None,
                system_prompt: "JSON".to_string(),
                user_prompt: "Titles".to_string(),
                image_paths: Vec::new(),
                max_tokens: 128,
                temperature: 0.4,
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect_err("missing VLM model must return ErrModelMissing");

    assert!(matches!(err, AppError::ErrModelMissing(_)), "got {err:?}");
}

#[tokio::test]
async fn infer_honors_cancellation_and_releases_active_session_immediately() {
    let dir = TempDirGuard::new("vlm_cancel");
    let (config, model_manager, runtime_manager) = setup_test_services(
        dir.path(),
        true,
        false,
        &["llama-cpp-cpu-win-x64"],
        0,
        ExecutionProvider::Cpu,
    );

    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let runner = Arc::new(BlockingRunner {
        started: Arc::clone(&started),
        release,
    });
    let vlm = VlmRuntimeCore::with_runner(config, model_manager, runtime_manager, runner);
    let cancel = CancellationToken::new();

    let vlm_task = vlm.clone();
    let cancel_task = cancel.clone();
    let handle = tokio::spawn(async move {
        vlm_task
            .infer(
                &VlmInferenceRequest {
                    model_id: None,
                    system_prompt: "JSON".to_string(),
                    user_prompt: "Titles".to_string(),
                    image_paths: Vec::new(),
                    max_tokens: 128,
                    temperature: 0.4,
                    timeout: Duration::from_secs(30),
                },
                &cancel_task,
            )
            .await
    });

    started.notified().await;
    cancel.cancel();

    let err = handle.await.expect("join").expect_err("must cancel");
    assert!(matches!(err, AppError::ErrCancelled), "got {err:?}");
    assert_eq!(vlm.active_sessions(), 0);
}

#[test]
fn build_llama_cli_args_uses_single_turn_for_text_and_mmproj_offload_for_multimodal() {
    let model = Path::new("C:\\models\\smolvlm2-2-2b-instruct-gguf.gguf");
    let mmproj = Path::new("C:\\models\\mmproj-smolvlm2-2-2b.gguf");
    let img = vec![PathBuf::from("C:\\tmp\\frame.jpg")];
    let gpu_budget = compute_vlm_budget(
        VlmModelTier::SmolVlm2_2_2B,
        RuntimeBackendType::Vulkan,
        ExecutionProvider::Auto,
        PerformanceProfile::Balanced,
        16_384,
        8,
        512,
    );
    let cpu_budget = compute_vlm_budget(
        VlmModelTier::SmolVlm2_2_2B,
        RuntimeBackendType::Cpu,
        ExecutionProvider::Cpu,
        PerformanceProfile::Balanced,
        0,
        8,
        512,
    );

    let text_args = build_llama_cli_args(model, None, &[], "Sys", "User", gpu_budget, 0.3);
    assert!(text_args.iter().any(|a| a == "--single-turn"));
    assert!(text_args.iter().any(|a| a == "--no-display-prompt"));
    assert!(
        !text_args.iter().any(|a| a == "-no-cnv"),
        "llama-cli b13718 removed -no-cnv"
    );

    let mm_gpu_args =
        build_llama_cli_args(model, Some(mmproj), &img, "Sys", "User", gpu_budget, 0.3);
    assert!(mm_gpu_args.iter().any(|a| a == "--mmproj-offload"));
    assert!(
        !mm_gpu_args
            .iter()
            .any(|a| a == "--no-display-prompt" || a == "-no-cnv" || a == "--single-turn"),
        "llama-mtmd-cli rejects --no-display-prompt and -no-cnv"
    );

    let mm_cpu_args =
        build_llama_cli_args(model, Some(mmproj), &img, "Sys", "User", cpu_budget, 0.3);
    assert!(mm_cpu_args.iter().any(|a| a == "--no-mmproj-offload"));

    assert!(!parse_llama_list_devices_has_gpu(
        "Available devices:\n  (none)\n"
    ));
    assert!(!parse_llama_list_devices_has_gpu(
        "Available devices:\n  CPU: x86_64\n"
    ));
    assert!(parse_llama_list_devices_has_gpu(
        "Available devices:\n  Vulkan0: AMD Radeon RX 9060 XT (16304 MiB, 15419 MiB free)\n"
    ));
}

#[tokio::test]
async fn infer_promotes_zero_device_rocm_pack_to_working_vulkan_gpu_pack() {
    struct ProbingRunner {
        calls: Arc<Mutex<Vec<VlmProcessInvocation>>>,
    }

    impl VlmProcessRunner for ProbingRunner {
        fn run(
            &self,
            invocation: VlmProcessInvocation,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Result<VlmProcessOutput, AppError>> + Send>> {
            let calls = Arc::clone(&self.calls);
            Box::pin(async move {
                calls.lock().expect("lock calls").push(invocation);
                Ok(VlmProcessOutput {
                    status_code: 0,
                    stdout: r#"{"concepts":[]}"#.to_string(),
                    stderr: String::new(),
                })
            })
        }

        fn has_gpu_device(
            &self,
            _binary_path: &Path,
            working_dir: &Path,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Option<bool>> + Send>> {
            let dir_str = working_dir.to_string_lossy().to_ascii_lowercase();
            let has_gpu = dir_str.contains("llama-cpp-vulkan");
            Box::pin(async move { Some(has_gpu) })
        }
    }

    let dir = TempDirGuard::new("vlm_gpu_switch");
    let settings_path = dir.path().join("settings.json");
    let models_dir = dir.path().join("models");
    let runtimes_dir = dir.path().join("runtimes");
    fs::create_dir_all(&models_dir).expect("create models dir");
    fs::create_dir_all(&runtimes_dir).expect("create runtimes dir");

    let config = ConfigStore::with_defaults(settings_path);
    let mut active_runtimes = BTreeMap::new();
    active_runtimes.insert("gguf".to_string(), "llama-cpp-rocm-win-x64".to_string());
    config
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Auto),
            model_storage_dir: Some(Some(models_dir.to_string_lossy().into_owned())),
            active_runtimes: Some(active_runtimes),
            ..PartialAppSettings::default()
        })
        .expect("update config");

    fs::write(
        models_dir.join("smolvlm2-2-2b-instruct-gguf.gguf"),
        b"GGUF-stub",
    )
    .expect("write smolvlm2 stub");
    install_fake_runtime_pack(&runtimes_dir, "llama-cpp-rocm-win-x64", "b13718");
    install_fake_runtime_pack(&runtimes_dir, "llama-cpp-vulkan-win-x64", "b13718");

    let amd_hardware = HardwareSurvey {
        os: "windows".to_string(),
        cpu: CpuInfo {
            name: "AMD Ryzen".to_string(),
            arch: "x86_64".to_string(),
            logical_cores: 12,
            simd_features: vec!["x86_64".to_string(), "avx".to_string(), "avx2".to_string()],
            compatible: true,
        },
        ram_mb: Some(32_768),
        vram_mb: Some(16_304),
        gpus: vec![GpuInfo {
            name: "AMD Radeon RX 9060 XT".to_string(),
            vendor: GpuVendor::Amd,
            vram_mb: Some(16_304),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        directml_available: true,
        recommended_provider: ExecutionProvider::Auto,
    };

    let manifest = RuntimeManifest {
        manifest_version: 2,
        updated_at: "2026-12-26T10:00:00Z".to_string(),
        runtimes: vec![
            RuntimeManifestEntry {
                id: "llama-cpp-rocm-win-x64".to_string(),
                name: "ROCm llama.cpp".to_string(),
                format: RuntimeFormat::Gguf,
                backend_type: RuntimeBackendType::Rocm,
                channel: RuntimeChannel::Stable,
                version: "b13718".to_string(),
                description: "ROCm".to_string(),
                release_notes: "notes".to_string(),
                url: "https://example.com/rocm.zip".to_string(),
                sha256: "c".repeat(64),
                size_bytes: 2048,
                license: "MIT".to_string(),
                archive_filename: "rocm.zip".to_string(),
                entrypoint_binary: "llama-server.exe".to_string(),
                required_simd: vec!["x86_64".to_string()],
                min_vram_mb: 4096,
            },
            RuntimeManifestEntry {
                id: "llama-cpp-vulkan-win-x64".to_string(),
                name: "Vulkan llama.cpp".to_string(),
                format: RuntimeFormat::Gguf,
                backend_type: RuntimeBackendType::Vulkan,
                channel: RuntimeChannel::Stable,
                version: "b13718".to_string(),
                description: "Vulkan".to_string(),
                release_notes: "notes".to_string(),
                url: "https://example.com/vulkan.zip".to_string(),
                sha256: "d".repeat(64),
                size_bytes: 2048,
                license: "MIT".to_string(),
                archive_filename: "vulkan.zip".to_string(),
                entrypoint_binary: "llama-server.exe".to_string(),
                required_simd: vec!["x86_64".to_string()],
                min_vram_mb: 2048,
            },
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
            manifest_override: Some(manifest),
            hardware_override: Some(amd_hardware),
            disk_checker: Arc::new(SystemDiskSpaceChecker),
            emitter: Arc::new(NoopRuntimeDownloadEmitter),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );

    let runner = Arc::new(ProbingRunner {
        calls: Arc::new(Mutex::new(Vec::new())),
    });
    let vlm =
        VlmRuntimeCore::with_runner(config, model_manager, runtime_manager, Arc::clone(&runner));

    let out = vlm
        .infer(
            &VlmInferenceRequest {
                model_id: Some("smolvlm2-2-2b-instruct-gguf".to_string()),
                system_prompt: "JSON only".to_string(),
                user_prompt: "Analyze".to_string(),
                image_paths: Vec::new(),
                max_tokens: 256,
                temperature: 0.3,
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect("should switch from 0-device ROCm to Vulkan GPU pack");

    assert_eq!(out.runtime_id, "llama-cpp-vulkan-win-x64");
    assert_eq!(out.backend_type, RuntimeBackendType::Vulkan);
    assert!(!out.used_cpu_fallback);
    assert_eq!(out.budget.gpu_layers, 99);
}

#[tokio::test]
async fn infer_falls_back_from_zero_device_rocm_to_cpu_when_vulkan_is_absent() {
    struct ZeroDeviceRocmRunner {
        calls: Arc<Mutex<Vec<VlmProcessInvocation>>>,
    }

    impl VlmProcessRunner for ZeroDeviceRocmRunner {
        fn run(
            &self,
            invocation: VlmProcessInvocation,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Result<VlmProcessOutput, AppError>> + Send>> {
            self.calls.lock().expect("lock calls").push(invocation);
            Box::pin(async {
                Ok(VlmProcessOutput {
                    status_code: 0,
                    stdout: r#"{"concepts":[]}"#.to_string(),
                    stderr: String::new(),
                })
            })
        }

        fn has_gpu_device(
            &self,
            binary_path: &Path,
            _working_dir: &Path,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Option<bool>> + Send>> {
            let is_rocm = binary_path.to_string_lossy().contains("rocm");
            Box::pin(async move { if is_rocm { Some(false) } else { Some(true) } })
        }
    }

    let dir = TempDirGuard::new("vlm_rocm_to_cpu");
    // Even with ONNX EP set to DirectMl, 0-device ROCm with no Vulkan must fall back cleanly to CPU pack.
    let (config, model_manager, runtime_manager) = setup_test_services(
        dir.path(),
        true,
        false,
        &["llama-cpp-rocm-win-x64", "llama-cpp-cpu-win-x64"],
        16_304,
        ExecutionProvider::DirectMl,
    );
    config
        .update(PartialAppSettings {
            active_runtimes: Some(std::collections::BTreeMap::from([(
                "gguf".to_string(),
                "llama-cpp-rocm-win-x64".to_string(),
            )])),
            ..Default::default()
        })
        .expect("set rocm active");

    let runner = Arc::new(ZeroDeviceRocmRunner {
        calls: Arc::new(Mutex::new(Vec::new())),
    });
    let vlm =
        VlmRuntimeCore::with_runner(config, model_manager, runtime_manager, Arc::clone(&runner));
    let out = vlm
        .infer(
            &VlmInferenceRequest {
                model_id: None,
                system_prompt: "JSON".to_string(),
                user_prompt: "Analyze".to_string(),
                image_paths: Vec::new(),
                max_tokens: 128,
                temperature: 0.3,
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect("0-device ROCm without Vulkan must fall back to CPU pack");

    assert_eq!(out.runtime_id, "llama-cpp-cpu-win-x64");
    assert_eq!(out.backend_type, RuntimeBackendType::Cpu);
    assert!(out.used_cpu_fallback);
    assert_eq!(out.budget.gpu_layers, 0);
}

#[tokio::test]
async fn infer_never_returns_err_gpu_execution_for_cpu_or_cli_flag_errors() {
    let dir = TempDirGuard::new("vlm_non_gpu_errors");
    let (cpu_cfg, cpu_mm, cpu_rm) = setup_test_services(
        dir.path(),
        true,
        false,
        &["llama-cpp-cpu-win-x64"],
        0,
        ExecutionProvider::Cpu,
    );
    let cpu_runner = Arc::new(RecordingRunner::with_responses(vec![Ok(
        VlmProcessOutput {
            status_code: 1,
            stdout: String::new(),
            stderr: "model file truncated".to_string(),
        },
    )]));
    let cpu_vlm = VlmRuntimeCore::with_runner(cpu_cfg, cpu_mm, cpu_rm, cpu_runner);
    let cpu_err = cpu_vlm
        .infer(
            &VlmInferenceRequest {
                model_id: None,
                system_prompt: "JSON".to_string(),
                user_prompt: "Titles".to_string(),
                image_paths: Vec::new(),
                max_tokens: 128,
                temperature: 0.3,
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect_err("CPU failure must fail");
    assert!(
        matches!(cpu_err, AppError::ErrValidation(_)),
        "CPU failure must not be mislabeled as ErrGpuExecution, got {cpu_err:?}"
    );

    let dir2 = TempDirGuard::new("vlm_cli_flag_err");
    let (auto_cfg, auto_mm, auto_rm) = setup_test_services(
        dir2.path(),
        true,
        false,
        &["llama-cpp-cuda-win-x64", "llama-cpp-cpu-win-x64"],
        6144,
        ExecutionProvider::Auto,
    );
    let cli_runner = Arc::new(RecordingRunner::with_responses(vec![Ok(
        VlmProcessOutput {
            status_code: 1,
            stdout: String::new(),
            stderr: "error: invalid argument: -no-cnv".to_string(),
        },
    )]));
    let auto_vlm = VlmRuntimeCore::with_runner(auto_cfg, auto_mm, auto_rm, Arc::clone(&cli_runner));
    let cli_err = auto_vlm
        .infer(
            &VlmInferenceRequest {
                model_id: None,
                system_prompt: "JSON".to_string(),
                user_prompt: "Titles".to_string(),
                image_paths: Vec::new(),
                max_tokens: 128,
                temperature: 0.3,
                timeout: Duration::from_secs(30),
            },
            &CancellationToken::new(),
        )
        .await
        .expect_err("invalid CLI flag must fail");
    assert!(
        matches!(cli_err, AppError::ErrValidation(_)),
        "CLI argument error must return ErrValidation (not ErrGpuExecution), got {cli_err:?}"
    );
    assert_eq!(
        cli_runner.calls.lock().expect("lock calls").len(),
        1,
        "invalid CLI flag must not waste a CPU fallback retry"
    );
}
