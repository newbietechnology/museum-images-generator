use crate::model::catalog::{ModelFeature, ModelFormat, ModelInfo, ModelInstallStatus};
use crate::model::error::AppError;
use crate::model::provider::ExecutionProvider;
use crate::model::runtime::{RuntimeBackendType, RuntimeFormat};
use crate::model::settings::AppSettings;
use crate::services::config_store::ConfigStore;
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::ModelManager;
use crate::services::runtime_manager::RuntimeManager;
use crate::utils::process::{
    ActiveSessionGuard, BoundedProcessSpec, run_bounded_process, sanitize_stderr_tail,
};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// Default timeout before aborting an optional `P1` `whisper.cpp` transcription run.
pub const DEFAULT_WHISPER_TIMEOUT_SECS: u64 = 180;

const MAX_WHISPER_STDOUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_WHISPER_STDERR_BYTES: usize = 512 * 1024;

/// Request payload for a single one-shot local `whisper.cpp` transcription (`FR-YT-05`).
#[derive(Debug, Clone)]
pub struct WhisperTranscribeRequest {
    pub model_id: Option<String>,
    pub audio_wav_path: PathBuf,
    pub language: Option<String>,
    pub timeout: Duration,
}

/// Result returned by [`WhisperRuntimeCore::transcribe`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhisperTranscribeOutput {
    pub text: String,
    pub model_id: String,
    pub runtime_id: String,
    pub backend_type: RuntimeBackendType,
    pub used_cpu_fallback: bool,
    pub elapsed_ms: u64,
}

/// Subprocess invocation descriptor passed to [`WhisperProcessRunner`].
#[derive(Debug, Clone)]
pub struct WhisperProcessInvocation {
    pub binary_path: PathBuf,
    pub working_dir: PathBuf,
    pub args: Vec<String>,
    pub timeout: Duration,
}

/// Captured exit status and outputs from a one-shot `whisper.cpp` subprocess.
#[derive(Debug, Clone)]
pub struct WhisperProcessOutput {
    pub status_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Pluggable process runner abstraction allowing deterministic offline unit/integration tests.
pub trait WhisperProcessRunner: Send + Sync + 'static {
    fn run(
        &self,
        invocation: WhisperProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<WhisperProcessOutput, AppError>> + Send>>;
}

/// Production `whisper.cpp` one-shot CLI runner with `<= 1s` cancel tree-kill and immediate unload.
#[derive(Default)]
pub struct LocalWhisperProcessRunner;

impl WhisperProcessRunner for LocalWhisperProcessRunner {
    fn run(
        &self,
        invocation: WhisperProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<WhisperProcessOutput, AppError>> + Send>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(AppError::ErrCancelled);
            }
            tokio::task::spawn_blocking(move || {
                let out = run_bounded_process(
                    BoundedProcessSpec {
                        label: "whisper.cpp",
                        binary_path: invocation.binary_path,
                        working_dir: invocation.working_dir,
                        args: invocation.args,
                        timeout: invocation.timeout,
                        max_stdout_bytes: MAX_WHISPER_STDOUT_BYTES,
                        max_stderr_bytes: MAX_WHISPER_STDERR_BYTES,
                    },
                    cancel,
                )?;
                Ok(WhisperProcessOutput {
                    status_code: out.status_code,
                    stdout: out.stdout,
                    stderr: out.stderr,
                })
            })
            .await
            .map_err(|err| {
                AppError::ErrValidation(format!("Whisper worker thread failed: {err}"))
            })?
        })
    }
}

/// Resolves the one-shot `whisper.cpp` CLI executable inside an installed runtime pack directory.
pub fn resolve_whisper_cli_binary(
    installed_dir: &Path,
    entrypoint_path: &Path,
) -> Result<PathBuf, AppError> {
    let candidates = [
        "whisper-cli.exe",
        "whisper-cli",
        "main.exe",
        "main",
        "whisper.exe",
        "whisper",
    ];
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
        "whisper-cli binary not found in installed whisper.cpp runtime pack".to_string(),
    ))
}

/// Builds one-shot `whisper.cpp` CLI arguments bounded to CPU thread & VRAM budgets.
pub fn build_whisper_cli_args(
    model_path: &Path,
    audio_wav_path: &Path,
    language: Option<&str>,
    threads: usize,
    use_gpu: bool,
) -> Vec<String> {
    let mut args = vec![
        "-m".to_string(),
        model_path.to_string_lossy().into_owned(),
        "-f".to_string(),
        audio_wav_path.to_string_lossy().into_owned(),
        "-t".to_string(),
        threads.max(1).to_string(),
        "-nt".to_string(),
        "--no-prints".to_string(),
    ];

    if let Some(lang) = language.map(str::trim).filter(|l| {
        !l.is_empty() && l.len() <= 16 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        args.push("-l".to_string());
        args.push(lang.to_ascii_lowercase());
    } else {
        args.push("-l".to_string());
        args.push("auto".to_string());
    }

    if !use_gpu {
        args.push("--no-gpu".to_string());
    }

    args
}

struct WhisperRuntimeInner<R: WhisperProcessRunner> {
    config_store: ConfigStore,
    model_manager: ModelManager,
    runtime_manager: RuntimeManager,
    runner: Arc<R>,
    active_sessions: Arc<AtomicUsize>,
    vram_gate: Arc<tokio::sync::Mutex<()>>,
}

/// Shared platform service for optional `P1` local `whisper.cpp` audio transcription (`FR-YT-05`).
pub struct WhisperRuntimeCore<R: WhisperProcessRunner> {
    inner: Arc<WhisperRuntimeInner<R>>,
}

impl<R: WhisperProcessRunner> Clone for WhisperRuntimeCore<R> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// Production `whisper.cpp` runtime backed by local one-shot CLI subprocesses.
pub type WhisperRuntime = WhisperRuntimeCore<LocalWhisperProcessRunner>;

impl WhisperRuntime {
    /// Creates a production `WhisperRuntime` bound to `ConfigStore`, `ModelManager`, and `RuntimeManager`.
    pub fn new(
        config_store: ConfigStore,
        model_manager: ModelManager,
        runtime_manager: RuntimeManager,
    ) -> Self {
        Self::with_runner(
            config_store,
            model_manager,
            runtime_manager,
            Arc::new(LocalWhisperProcessRunner),
        )
    }
}

impl<R: WhisperProcessRunner> WhisperRuntimeCore<R> {
    /// Creates a `WhisperRuntimeCore` with a custom [`WhisperProcessRunner`] for deterministic tests.
    pub fn with_runner(
        config_store: ConfigStore,
        model_manager: ModelManager,
        runtime_manager: RuntimeManager,
        runner: Arc<R>,
    ) -> Self {
        let vram_gate = runtime_manager.vram_gate();
        Self {
            inner: Arc::new(WhisperRuntimeInner {
                config_store,
                model_manager,
                runtime_manager,
                runner,
                active_sessions: Arc::new(AtomicUsize::new(0)),
                vram_gate,
            }),
        }
    }

    /// Returns the number of currently active `whisper.cpp` sessions (`0` once unloaded).
    pub fn active_sessions(&self) -> usize {
        self.inner.active_sessions.load(Ordering::SeqCst)
    }

    /// Returns `true` when both an installed `yt_transcript` model and a compatible
    /// installed `whisper.cpp` runtime pack exist on disk.
    pub fn is_available(&self, requested_model_id: Option<&str>) -> bool {
        let Ok(settings) = self.inner.config_store.get() else {
            return false;
        };
        self.resolve_whisper_model(&settings, requested_model_id)
            .is_ok()
            && self
                .inner
                .runtime_manager
                .resolve_active_runtime(RuntimeFormat::Whisper, &settings)
                .is_ok()
    }

    /// Runs a single bounded, cancellable `whisper.cpp` transcription and unloads immediately.
    pub async fn transcribe(
        &self,
        request: &WhisperTranscribeRequest,
        cancel: &CancellationToken,
    ) -> Result<WhisperTranscribeOutput, AppError> {
        if cancel.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }
        if !request.audio_wav_path.is_file() {
            return Err(AppError::ErrValidation(format!(
                "Whisper audio WAV file '{}' does not exist",
                request.audio_wav_path.display()
            )));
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
            self.resolve_whisper_model(&settings, request.model_id.as_deref())?;
        let _model_lease = self
            .inner
            .model_manager
            .acquire_model_lease(&model_info.id)?;

        let runtime_selection = self
            .inner
            .runtime_manager
            .resolve_active_runtime(RuntimeFormat::Whisper, &settings)?;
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
        let primary_binary = resolve_whisper_cli_binary(&installed_dir, &entrypoint_path)?;

        let logical_cores = thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(4);
        let threads = settings
            .performance_profile
            .budget(logical_cores)
            .max_cpu_threads;
        let use_gpu = active_backend != RuntimeBackendType::Cpu
            && settings.execution_provider != ExecutionProvider::Cpu;

        let _session_guard = ActiveSessionGuard::acquire(Arc::clone(&self.inner.active_sessions));

        let primary_args = build_whisper_cli_args(
            &model_path,
            &request.audio_wav_path,
            request.language.as_deref(),
            threads,
            use_gpu,
        );
        let mut used_cpu_fallback = false;
        let primary_result = self
            .inner
            .runner
            .run(
                WhisperProcessInvocation {
                    binary_path: primary_binary.clone(),
                    working_dir: installed_dir.clone(),
                    args: primary_args,
                    timeout: request.timeout,
                },
                cancel.clone(),
            )
            .await;

        let (primary_failed_reason, succeeded_output) = match primary_result {
            Ok(out) if out.status_code == 0 => (None, Some(out)),
            Ok(out) => (
                Some(format!(
                    "exit {}: {}",
                    out.status_code,
                    sanitize_stderr_tail(&out.stderr, "unknown whisper.cpp error")
                )),
                None,
            ),
            Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
            Err(err) => (Some(err.to_string()), None),
        };

        let final_out = if let Some(out) = succeeded_output {
            out
        } else {
            let reason =
                primary_failed_reason.unwrap_or_else(|| "unknown whisper.cpp error".to_string());
            if use_gpu && settings.execution_provider == ExecutionProvider::Auto {
                log_backend(
                    LogLevel::Warn,
                    "services::whisper_runtime",
                    Some("/thumbnail"),
                    &format!(
                        "whisper.cpp GPU backend '{active_runtime_id}' failed ({reason}); retrying on CPU (--no-gpu)"
                    ),
                );
                let mut cpu_settings = settings.clone();
                cpu_settings.execution_provider = ExecutionProvider::Cpu;
                let (retry_binary, retry_dir, _cpu_lease) = match self
                    .inner
                    .runtime_manager
                    .resolve_active_runtime(RuntimeFormat::Whisper, &cpu_settings)
                {
                    Ok(cpu_sel) => {
                        let cpu_id = cpu_sel.pack.id.clone();
                        let cdir = cpu_sel.pack.installed_path.as_deref().map(PathBuf::from);
                        let centry = cpu_sel.pack.entrypoint_path.as_deref().map(PathBuf::from);
                        if let (Some(cdir), Some(centry)) = (cdir, centry)
                            && let Ok(cbin) = resolve_whisper_cli_binary(&cdir, &centry)
                            && let Ok(lease) = self.inner.runtime_manager.acquire_lease(&cpu_id)
                        {
                            active_runtime_id = cpu_id;
                            (cbin, cdir, Some(lease))
                        } else {
                            (primary_binary, installed_dir, None)
                        }
                    }
                    Err(_) => (primary_binary, installed_dir, None),
                };
                active_backend = RuntimeBackendType::Cpu;
                used_cpu_fallback = true;
                let cpu_args = build_whisper_cli_args(
                    &model_path,
                    &request.audio_wav_path,
                    request.language.as_deref(),
                    threads,
                    false,
                );
                let retry_out = self
                    .inner
                    .runner
                    .run(
                        WhisperProcessInvocation {
                            binary_path: retry_binary,
                            working_dir: retry_dir,
                            args: cpu_args,
                            timeout: request.timeout,
                        },
                        cancel.clone(),
                    )
                    .await?;
                if retry_out.status_code != 0 {
                    return Err(AppError::ErrValidation(format!(
                        "whisper.cpp CPU fallback failed (exit {}): {}",
                        retry_out.status_code,
                        sanitize_stderr_tail(&retry_out.stderr, "unknown whisper.cpp error")
                    )));
                }
                retry_out
            } else if use_gpu {
                return Err(AppError::ErrGpuExecution(format!(
                    "whisper.cpp GPU backend '{active_runtime_id}' failed ({reason})"
                )));
            } else {
                return Err(AppError::ErrValidation(format!(
                    "whisper.cpp failed ({reason})"
                )));
            }
        };

        let elapsed_ms = started.elapsed().as_millis() as u64;
        log_backend(
            LogLevel::Info,
            "services::whisper_runtime",
            Some("/thumbnail"),
            &format!(
                "whisper_transcribe model={} runtime={} backend={} cpu_fallback={} chars={} elapsed_ms={}",
                model_info.id,
                active_runtime_id,
                active_backend.as_str(),
                used_cpu_fallback,
                final_out.stdout.len(),
                elapsed_ms
            ),
        );

        Ok(WhisperTranscribeOutput {
            text: final_out.stdout.trim().to_string(),
            model_id: model_info.id,
            runtime_id: active_runtime_id,
            backend_type: active_backend,
            used_cpu_fallback,
            elapsed_ms,
        })
    }

    fn resolve_whisper_model(
        &self,
        settings: &AppSettings,
        requested_model_id: Option<&str>,
    ) -> Result<(ModelInfo, PathBuf), AppError> {
        let models = self.inner.model_manager.list_models()?;
        let installed: Vec<ModelInfo> = models
            .into_iter()
            .filter(|m| {
                m.feature == ModelFeature::YtTranscript
                    && matches!(m.format, ModelFormat::Ggml | ModelFormat::Gguf)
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
            .get(ModelFeature::YtTranscript.as_str())
            .map(String::as_str);
        let chosen = preferred_id
            .and_then(|pid| installed.iter().find(|m| m.id == pid))
            .or_else(|| installed.iter().find(|m| m.is_active_default))
            .or_else(|| installed.iter().find(|m| m.default))
            .or_else(|| installed.first())
            .cloned()
            .ok_or_else(|| AppError::ErrModelMissing("whisper-tiny".to_string()))?;
        let path = PathBuf::from(chosen.installed_path.as_deref().unwrap_or_default());
        Ok((chosen, path))
    }
}
