use crate::model::catalog::{ModelFeature, ModelFormat, ModelInfo, ModelInstallStatus};
use crate::model::error::AppError;
use crate::model::runtime::{RuntimeBackendType, RuntimeFormat};
use crate::model::settings::{AppSettings, PerformanceProfile};
use crate::services::config_store::ConfigStore;
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::ModelManager;
use crate::services::runtime_manager::RuntimeManager;
use crate::utils::process::{
    ActiveSessionGuard, BoundedProcessSpec, run_bounded_process, sanitize_stderr_tail,
};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// Hard GPU VRAM ceiling (`6 GB`) enforced for optional `P1` `FLUX.2-klein-4B` generative runs.
pub const MAX_SD_VRAM_BUDGET_MB: u64 = 6144;

/// Default timeout before aborting a `stable-diffusion.cpp` generation subprocess.
pub const DEFAULT_SD_TIMEOUT_SECS: u64 = 240;

const MAX_SD_STDOUT_BYTES: usize = 512 * 1024;
const MAX_SD_STDERR_BYTES: usize = 512 * 1024;

/// Computed `<= 6 GB` VRAM resource budget for a single `FLUX.2-klein-4B` generation pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SdResourceBudget {
    pub vram_budget_mb: u64,
    pub width: u32,
    pub height: u32,
    pub steps: u32,
    pub threads: usize,
    pub vae_tiling: bool,
    pub offload_to_cpu: bool,
    pub mmap: bool,
}

/// Computes bounded dimensions (multiples of 64), step count, and mandatory VRAM-saving flags
/// (`--vae-tiling`, `--offload-to-cpu`, `--mmap`) keeping peak VRAM strictly within `<= 6 GB`.
pub fn compute_sd_budget(
    backend: RuntimeBackendType,
    profile: PerformanceProfile,
    detected_vram_mb: u64,
    logical_cores: usize,
    target_width: u32,
    target_height: u32,
) -> SdResourceBudget {
    let portrait = target_height > target_width;
    let (width, height, steps) = match (backend, profile) {
        (RuntimeBackendType::Cpu, _) | (_, PerformanceProfile::Eco) => {
            if portrait {
                (448, 768, 4)
            } else {
                (768, 448, 4)
            }
        }
        (_, PerformanceProfile::Balanced) => {
            if portrait {
                (576, 1024, 4)
            } else {
                (1024, 576, 4)
            }
        }
        (_, PerformanceProfile::Ultra) => {
            if portrait {
                (576, 1024, 6)
            } else {
                (1024, 576, 6)
            }
        }
    };

    let threads = profile.budget(logical_cores).max_cpu_threads;
    let vram_budget_mb = if backend == RuntimeBackendType::Cpu {
        0
    } else if detected_vram_mb == 0 {
        MAX_SD_VRAM_BUDGET_MB
    } else {
        detected_vram_mb.min(MAX_SD_VRAM_BUDGET_MB)
    };

    SdResourceBudget {
        vram_budget_mb,
        width,
        height,
        steps,
        threads,
        vae_tiling: true,
        offload_to_cpu: true,
        mmap: true,
    }
}

/// Companion `Qwen3-4B` text encoder and VAE files resolved inside canonical `model_storage_dir`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FluxCompanionPaths {
    pub text_encoder_path: Option<PathBuf>,
    pub vae_path: Option<PathBuf>,
}

/// Resolves optional companion pruned `Qwen3-4B` GGUF text encoder and VAE files inside
/// `model_storage_dir`, rejecting symlinks or paths escaping canonical `model_storage_dir`.
pub fn resolve_flux_companion_paths(
    diffusion_model_path: &Path,
    model_storage_dir: &Path,
) -> FluxCompanionPaths {
    let Ok(canonical_root) = fs::canonicalize(model_storage_dir) else {
        return FluxCompanionPaths::default();
    };
    let search_dir = diffusion_model_path.parent().unwrap_or(model_storage_dir);
    let Ok(entries) = fs::read_dir(search_dir) else {
        return FluxCompanionPaths::default();
    };

    let mut text_encoder_candidates: Vec<PathBuf> = Vec::new();
    let mut vae_candidates: Vec<PathBuf> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if path == diffusion_model_path {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.file_type().is_symlink() {
            continue;
        }
        let Ok(canonical_file) = fs::canonicalize(&path) else {
            continue;
        };
        if !canonical_file.starts_with(&canonical_root) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".gguf")
            && (lower.contains("qwen3-4b")
                || lower.contains("qwen3_4b")
                || lower.contains("text-encoder")
                || lower.contains("text_encoder"))
        {
            text_encoder_candidates.push(path);
        } else if (lower.ends_with(".safetensors") || lower.ends_with(".gguf"))
            && (lower.contains("vae")
                || lower.contains("-ae.")
                || lower.contains("_ae.")
                || lower == "ae.safetensors")
        {
            vae_candidates.push(path);
        }
    }

    text_encoder_candidates.sort();
    vae_candidates.sort();

    FluxCompanionPaths {
        text_encoder_path: text_encoder_candidates.into_iter().next(),
        vae_path: vae_candidates.into_iter().next(),
    }
}

/// Request payload for a single one-shot `FLUX.2-klein-4B` generative render (`FR-YT-05`).
#[derive(Debug, Clone)]
pub struct SdGenerateRequest {
    pub model_id: Option<String>,
    pub prompt: String,
    pub negative_prompt: String,
    pub reference_images: Vec<PathBuf>,
    pub target_width: u32,
    pub target_height: u32,
    pub output_path: PathBuf,
    pub seed: Option<i64>,
    pub timeout: Duration,
}

/// Result returned by [`SdRuntimeCore::generate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdGenerateOutput {
    pub output_path: PathBuf,
    pub model_id: String,
    pub runtime_id: String,
    pub backend_type: RuntimeBackendType,
    pub used_cpu_fallback: bool,
    pub elapsed_ms: u64,
}

/// Subprocess invocation descriptor passed to [`SdProcessRunner`].
#[derive(Debug, Clone)]
pub struct SdProcessInvocation {
    pub binary_path: PathBuf,
    pub working_dir: PathBuf,
    pub args: Vec<String>,
    pub timeout: Duration,
}

/// Captured exit status and outputs from a one-shot `stable-diffusion.cpp` subprocess.
#[derive(Debug, Clone)]
pub struct SdProcessOutput {
    pub status_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Pluggable process runner abstraction allowing deterministic offline integration tests.
pub trait SdProcessRunner: Send + Sync + 'static {
    fn run(
        &self,
        invocation: SdProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<SdProcessOutput, AppError>> + Send>>;
}

/// Production `stable-diffusion.cpp` one-shot CLI runner (`<= 1s` cancel tree-kill, immediate unload).
#[derive(Default)]
pub struct LocalSdProcessRunner;

impl SdProcessRunner for LocalSdProcessRunner {
    fn run(
        &self,
        invocation: SdProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<SdProcessOutput, AppError>> + Send>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(AppError::ErrCancelled);
            }
            tokio::task::spawn_blocking(move || {
                let out = run_bounded_process(
                    BoundedProcessSpec {
                        label: "stable-diffusion.cpp",
                        binary_path: invocation.binary_path,
                        working_dir: invocation.working_dir,
                        args: invocation.args,
                        timeout: invocation.timeout,
                        max_stdout_bytes: MAX_SD_STDOUT_BYTES,
                        max_stderr_bytes: MAX_SD_STDERR_BYTES,
                    },
                    cancel,
                )?;
                Ok(SdProcessOutput {
                    status_code: out.status_code,
                    stdout: out.stdout,
                    stderr: out.stderr,
                })
            })
            .await
            .map_err(|err| {
                AppError::ErrValidation(format!("Diffusion worker thread failed: {err}"))
            })?
        })
    }
}

/// Resolves the one-shot `stable-diffusion.cpp` CLI executable inside an installed runtime pack dir.
pub fn resolve_sd_cli_binary(
    installed_dir: &Path,
    entrypoint_path: &Path,
) -> Result<PathBuf, AppError> {
    let candidates = ["sd-cli.exe", "sd-cli", "sd.exe", "sd"];
    for name in candidates {
        let candidate = installed_dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    if entrypoint_path.is_file() {
        return Ok(entrypoint_path.to_path_buf());
    }
    Err(AppError::ErrModelMissing(
        "sd-cli binary not found in installed stable-diffusion.cpp runtime pack".to_string(),
    ))
}

/// Builds `stable-diffusion.cpp` CLI args for `FLUX.2-klein-4B` (`Q4_K_M`) within `<= 6 GB` VRAM.
pub fn build_sd_cli_args(
    diffusion_model_path: &Path,
    companions: &FluxCompanionPaths,
    request: &SdGenerateRequest,
    budget: SdResourceBudget,
) -> Vec<String> {
    let mut args = vec![
        "--diffusion-model".to_string(),
        diffusion_model_path.to_string_lossy().into_owned(),
    ];

    if let Some(llm_path) = &companions.text_encoder_path {
        args.push("--llm".to_string());
        args.push(llm_path.to_string_lossy().into_owned());
    }
    if let Some(vae_path) = &companions.vae_path {
        args.push("--vae".to_string());
        args.push(vae_path.to_string_lossy().into_owned());
    }

    for ref_img in request.reference_images.iter().filter(|p| p.is_file()) {
        args.push("-r".to_string());
        args.push(ref_img.to_string_lossy().into_owned());
    }

    args.extend([
        "-p".to_string(),
        request.prompt.clone(),
        "-W".to_string(),
        budget.width.to_string(),
        "-H".to_string(),
        budget.height.to_string(),
        "--steps".to_string(),
        budget.steps.to_string(),
        "--cfg-scale".to_string(),
        "1.0".to_string(),
        "--sampling-method".to_string(),
        "euler".to_string(),
        "-t".to_string(),
        budget.threads.max(1).to_string(),
        "-o".to_string(),
        request.output_path.to_string_lossy().into_owned(),
    ]);

    if !request.negative_prompt.trim().is_empty() {
        args.push("-n".to_string());
        args.push(request.negative_prompt.trim().to_string());
    }
    if let Some(seed) = request.seed {
        args.push("-s".to_string());
        args.push(seed.to_string());
    }
    if budget.vae_tiling {
        args.push("--vae-tiling".to_string());
    }
    if budget.offload_to_cpu {
        args.push("--offload-to-cpu".to_string());
    }
    if budget.mmap {
        args.push("--mmap".to_string());
    }

    args
}

struct SdRuntimeInner<R: SdProcessRunner> {
    config_store: ConfigStore,
    model_manager: ModelManager,
    runtime_manager: RuntimeManager,
    runner: Arc<R>,
    active_sessions: Arc<AtomicUsize>,
    vram_gate: Arc<tokio::sync::Mutex<()>>,
}

/// Shared platform service for optional `P1` `FLUX.2-klein-4B` generative rendering via
/// `stable-diffusion.cpp` (`<= 6 GB` VRAM sequential peak with immediate unload, `FR-YT-05`).
pub struct SdRuntimeCore<R: SdProcessRunner> {
    inner: Arc<SdRuntimeInner<R>>,
}

impl<R: SdProcessRunner> Clone for SdRuntimeCore<R> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// Production `stable-diffusion.cpp` runtime backed by local one-shot CLI subprocesses.
pub type SdRuntime = SdRuntimeCore<LocalSdProcessRunner>;

impl SdRuntime {
    /// Creates a production `SdRuntime` bound to `ConfigStore`, `ModelManager`, and `RuntimeManager`.
    pub fn new(
        config_store: ConfigStore,
        model_manager: ModelManager,
        runtime_manager: RuntimeManager,
    ) -> Self {
        Self::with_runner(
            config_store,
            model_manager,
            runtime_manager,
            Arc::new(LocalSdProcessRunner),
        )
    }
}

impl<R: SdProcessRunner> SdRuntimeCore<R> {
    /// Creates an `SdRuntimeCore` with a custom [`SdProcessRunner`] for deterministic offline tests.
    pub fn with_runner(
        config_store: ConfigStore,
        model_manager: ModelManager,
        runtime_manager: RuntimeManager,
        runner: Arc<R>,
    ) -> Self {
        let vram_gate = runtime_manager.vram_gate();
        Self {
            inner: Arc::new(SdRuntimeInner {
                config_store,
                model_manager,
                runtime_manager,
                runner,
                active_sessions: Arc::new(AtomicUsize::new(0)),
                vram_gate,
            }),
        }
    }

    /// Returns the number of currently active `stable-diffusion.cpp` sessions (`0` once unloaded).
    pub fn active_sessions(&self) -> usize {
        self.inner.active_sessions.load(Ordering::SeqCst)
    }

    /// Returns `true` when both an installed `yt_generative` GGUF model and a compatible
    /// installed `stable-diffusion.cpp` runtime pack exist on disk.
    pub fn is_available(&self, requested_model_id: Option<&str>) -> bool {
        let Ok(settings) = self.inner.config_store.get() else {
            return false;
        };
        self.resolve_sd_model(&settings, requested_model_id).is_ok()
            && self
                .inner
                .runtime_manager
                .resolve_active_runtime(RuntimeFormat::StableDiffusion, &settings)
                .is_ok()
    }

    /// Runs a single bounded, cancellable `FLUX.2-klein-4B` generation pass and unloads immediately.
    /// Callers MUST unload `vlm_runtime` and `ort_runtime` before invoking this method.
    pub async fn generate(
        &self,
        request: &SdGenerateRequest,
        cancel: &CancellationToken,
    ) -> Result<SdGenerateOutput, AppError> {
        if cancel.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }
        if request.prompt.trim().is_empty() {
            return Err(AppError::ErrValidation(
                "Generative thumbnail prompt must not be empty".to_string(),
            ));
        }

        let _vram_lock = tokio::select! {
            _ = cancel.cancelled() => return Err(AppError::ErrCancelled),
            guard = self.inner.vram_gate.lock() => guard,
        };
        if cancel.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }

        let started = Instant::now();
        let settings = self.inner.config_store.get()?;
        let (model_info, model_path) =
            self.resolve_sd_model(&settings, request.model_id.as_deref())?;
        let _model_lease = self
            .inner
            .model_manager
            .acquire_model_lease(&model_info.id)?;

        let runtime_selection = self
            .inner
            .runtime_manager
            .resolve_active_runtime(RuntimeFormat::StableDiffusion, &settings)?;
        let mut active_runtime_id = runtime_selection.pack.id.clone();
        let mut active_backend = runtime_selection.pack.backend_type;
        let _primary_runtime_lease = self
            .inner
            .runtime_manager
            .acquire_lease(&active_runtime_id)?;

        let installed_dir = runtime_selection
            .pack
            .installed_path
            .as_deref()
            .map(PathBuf::from)
            .ok_or_else(|| AppError::ErrModelMissing(active_runtime_id.clone()))?;
        let entrypoint_path = runtime_selection
            .pack
            .entrypoint_path
            .as_deref()
            .map(PathBuf::from)
            .ok_or_else(|| AppError::ErrModelMissing(active_runtime_id.clone()))?;
        let primary_binary = resolve_sd_cli_binary(&installed_dir, &entrypoint_path)?;
        let primary_working_dir = primary_binary
            .parent()
            .unwrap_or(&installed_dir)
            .to_path_buf();

        let storage_dir = self.inner.model_manager.resolve_storage_dir()?;
        let companions = resolve_flux_companion_paths(&model_path, &storage_dir);
        let survey = self.inner.runtime_manager.hardware_survey();
        let logical_cores = thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(4);
        let mut active_budget = compute_sd_budget(
            active_backend,
            settings.performance_profile,
            survey.vram_mb.unwrap_or(0),
            logical_cores,
            request.target_width,
            request.target_height,
        );
        let used_refs_count = request
            .reference_images
            .iter()
            .filter(|p| p.is_file())
            .count();

        let _session_guard = ActiveSessionGuard::acquire(Arc::clone(&self.inner.active_sessions));

        let primary_args = build_sd_cli_args(&model_path, &companions, request, active_budget);
        let mut used_cpu_fallback = false;
        let primary_result = self
            .inner
            .runner
            .run(
                SdProcessInvocation {
                    binary_path: primary_binary,
                    working_dir: primary_working_dir,
                    args: primary_args,
                    timeout: request.timeout,
                },
                cancel.clone(),
            )
            .await;

        let primary_failure = match primary_result {
            Ok(out) if out.status_code == 0 => None,
            Ok(out) => Some(format!(
                "exit {}: {}",
                out.status_code,
                sanitize_stderr_tail(&out.stderr, "unknown stable-diffusion.cpp error")
            )),
            Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
            Err(err) => Some(err.to_string()),
        };

        if let Some(reason) = primary_failure {
            if active_backend == RuntimeBackendType::Cpu {
                return Err(AppError::ErrValidation(format!(
                    "stable-diffusion.cpp ({active_runtime_id}) failed ({reason})"
                )));
            }

            let mut last_gpu_id = active_runtime_id.clone();
            let mut last_gpu_reason = reason;
            let mut recovered = false;

            // Mirror vlm_runtime: try an installed Vulkan pack before falling back to CPU.
            if active_backend != RuntimeBackendType::Vulkan
                && let Some((vk_id, vk_binary, vk_dir, _vk_lease)) = self
                    .resolve_leased_fallback_pack(
                        RuntimeBackendType::Vulkan,
                        settings.runtime_update_channel,
                    )
            {
                log_backend(
                    LogLevel::Warn,
                    "services::sd_runtime",
                    Some("/thumbnail"),
                    &format!(
                        "stable-diffusion.cpp GPU backend '{last_gpu_id}' failed ({last_gpu_reason}); retrying on Vulkan pack '{vk_id}'"
                    ),
                );
                let vk_budget = compute_sd_budget(
                    RuntimeBackendType::Vulkan,
                    settings.performance_profile,
                    survey.vram_mb.unwrap_or(0),
                    logical_cores,
                    request.target_width,
                    request.target_height,
                );
                let vk_args = build_sd_cli_args(&model_path, &companions, request, vk_budget);
                let vk_result = self
                    .inner
                    .runner
                    .run(
                        SdProcessInvocation {
                            binary_path: vk_binary,
                            working_dir: vk_dir,
                            args: vk_args,
                            timeout: request.timeout,
                        },
                        cancel.clone(),
                    )
                    .await;

                match vk_result {
                    Ok(out) if out.status_code == 0 => {
                        active_runtime_id = vk_id;
                        active_backend = RuntimeBackendType::Vulkan;
                        active_budget = vk_budget;
                        recovered = true;
                    }
                    Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
                    Ok(out) => {
                        last_gpu_reason = format!(
                            "{last_gpu_reason}; Vulkan fallback '{vk_id}' failed (exit {}: {})",
                            out.status_code,
                            sanitize_stderr_tail(&out.stderr, "unknown stable-diffusion.cpp error")
                        );
                        last_gpu_id = vk_id;
                    }
                    Err(err) => {
                        last_gpu_reason =
                            format!("{last_gpu_reason}; Vulkan fallback '{vk_id}' failed ({err})");
                        last_gpu_id = vk_id;
                    }
                }
            }

            if !recovered {
                let Some((cpu_id, retry_binary, retry_dir, _cpu_lease)) = self
                    .resolve_leased_fallback_pack(
                        RuntimeBackendType::Cpu,
                        settings.runtime_update_channel,
                    )
                else {
                    return Err(AppError::ErrGpuExecution(format!(
                        "stable-diffusion.cpp GPU backend '{last_gpu_id}' failed ({last_gpu_reason}) and no working Vulkan or CPU runtime pack is installed"
                    )));
                };

                log_backend(
                    LogLevel::Warn,
                    "services::sd_runtime",
                    Some("/thumbnail"),
                    &format!(
                        "stable-diffusion.cpp GPU backend '{last_gpu_id}' failed ({last_gpu_reason}); retrying on CPU pack '{cpu_id}'"
                    ),
                );
                active_runtime_id = cpu_id;
                active_backend = RuntimeBackendType::Cpu;
                used_cpu_fallback = true;
                active_budget = compute_sd_budget(
                    RuntimeBackendType::Cpu,
                    settings.performance_profile,
                    0,
                    logical_cores,
                    request.target_width,
                    request.target_height,
                );
                let cpu_args = build_sd_cli_args(&model_path, &companions, request, active_budget);
                let retry_out = self
                    .inner
                    .runner
                    .run(
                        SdProcessInvocation {
                            binary_path: retry_binary,
                            working_dir: retry_dir,
                            args: cpu_args,
                            timeout: request.timeout,
                        },
                        cancel.clone(),
                    )
                    .await?;
                if retry_out.status_code != 0 {
                    return Err(AppError::ErrGpuExecution(format!(
                        "stable-diffusion.cpp GPU backend '{last_gpu_id}' failed ({last_gpu_reason}); CPU fallback '{active_runtime_id}' failed (exit {}: {})",
                        retry_out.status_code,
                        sanitize_stderr_tail(
                            &retry_out.stderr,
                            "unknown stable-diffusion.cpp error"
                        )
                    )));
                }
            }
        }

        if !request.output_path.is_file() {
            return Err(AppError::ErrValidation(format!(
                "stable-diffusion.cpp completed without writing output image '{}'",
                request.output_path.display()
            )));
        }

        let elapsed_ms = started.elapsed().as_millis() as u64;
        log_backend(
            LogLevel::Info,
            "services::sd_runtime",
            Some("/thumbnail"),
            &format!(
                "sd_generate model={} runtime={} backend={} cpu_fallback={} dims={}x{} refs={} elapsed_ms={}",
                model_info.id,
                active_runtime_id,
                active_backend.as_str(),
                used_cpu_fallback,
                active_budget.width,
                active_budget.height,
                used_refs_count,
                elapsed_ms
            ),
        );

        Ok(SdGenerateOutput {
            output_path: request.output_path.clone(),
            model_id: model_info.id,
            runtime_id: active_runtime_id,
            backend_type: active_backend,
            used_cpu_fallback,
            elapsed_ms,
        })
    }

    fn resolve_leased_fallback_pack(
        &self,
        backend_type: RuntimeBackendType,
        channel: crate::model::runtime::RuntimeChannel,
    ) -> Option<(
        String,
        PathBuf,
        PathBuf,
        crate::services::runtime_manager::RuntimeLease,
    )> {
        let pack = self
            .inner
            .runtime_manager
            .resolve_backend_fallback_runtime(RuntimeFormat::StableDiffusion, backend_type, channel)
            .ok()?;
        let id = pack.id.clone();
        let dir = pack.installed_path.as_deref().map(PathBuf::from)?;
        let entry = pack.entrypoint_path.as_deref().map(PathBuf::from)?;
        let bin = resolve_sd_cli_binary(&dir, &entry).ok()?;
        let working_dir = bin.parent().unwrap_or(&dir).to_path_buf();
        let lease = self.inner.runtime_manager.acquire_lease(&id).ok()?;
        Some((id, bin, working_dir, lease))
    }

    fn resolve_sd_model(
        &self,
        settings: &AppSettings,
        requested_model_id: Option<&str>,
    ) -> Result<(ModelInfo, PathBuf), AppError> {
        let models = self.inner.model_manager.list_models()?;
        let installed: Vec<ModelInfo> = models
            .into_iter()
            .filter(|m| {
                m.feature == ModelFeature::YtGenerative
                    && m.format == ModelFormat::Gguf
                    && matches!(
                        m.status,
                        ModelInstallStatus::Installed | ModelInstallStatus::UpdateAvailable
                    )
                    && m.installed_path
                        .as_deref()
                        .is_some_and(|p| Path::new(p).is_file())
            })
            .collect();

        if let Some(req_id) = requested_model_id.map(str::trim).filter(|s| !s.is_empty()) {
            let found = installed
                .into_iter()
                .find(|m| m.id == req_id)
                .ok_or_else(|| AppError::ErrModelMissing(req_id.to_string()))?;
            let path = PathBuf::from(found.installed_path.as_deref().unwrap_or_default());
            return Ok((found, path));
        }

        let preferred_id = settings
            .default_models
            .get(ModelFeature::YtGenerative.as_str())
            .map(String::as_str);
        let chosen = preferred_id
            .and_then(|pid| installed.iter().find(|m| m.id == pid))
            .or_else(|| installed.iter().find(|m| m.is_active_default))
            .or_else(|| installed.iter().find(|m| m.default))
            .or_else(|| installed.first())
            .cloned()
            .ok_or_else(|| AppError::ErrModelMissing("flux2-klein-4b".to_string()))?;
        let path = PathBuf::from(chosen.installed_path.as_deref().unwrap_or_default());
        Ok((chosen, path))
    }
}
