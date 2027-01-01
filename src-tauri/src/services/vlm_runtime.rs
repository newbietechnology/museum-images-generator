use crate::model::catalog::{ModelFeature, ModelFormat, ModelInfo, ModelInstallStatus};
use crate::model::error::AppError;
use crate::model::image::RgbColor;
use crate::model::provider::ExecutionProvider;
use crate::model::runtime::{
    RuntimeBackendType, RuntimeCompatibility, RuntimeFormat, RuntimeInstallStatus,
};
use crate::model::settings::{AppSettings, PerformanceProfile};
use crate::services::config_store::ConfigStore;
use crate::services::image_ops::{ExtractedMetadata, encode_jpeg_mozjpeg, open_validated_reader};
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::ModelManager;
use crate::services::runtime_manager::RuntimeManager;
use image::imageops::{FilterType, resize};
use std::fs;
use std::future::Future;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Hard GPU VRAM ceiling (`6 GB`) enforced across all sequential `/thumbnail` VLM runs.
pub const MAX_VLM_VRAM_BUDGET_MB: u64 = 6144;

/// Maximum pixel width for candidate video frames or preview images passed to the VLM (`FR-YT-04`).
pub const MAX_VLM_IMAGE_WIDTH: u32 = 512;

/// Default inference timeout before aborting the `llama.cpp` child process.
pub const DEFAULT_VLM_TIMEOUT_SECS: u64 = 180;

const MAX_VLM_STDOUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_VLM_STDERR_BYTES: usize = 512 * 1024;
const VLM_JPEG_QUALITY: u8 = 85;
const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Curated OSI-permissive GGUF VLM model tiers supported within the `<= 6 GB` VRAM envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VlmModelTier {
    SmolVlm500M,
    SmolVlm2_2_2B,
    Qwen3Vl2B,
    Qwen3Vl4B,
    GenericGguf,
}

impl VlmModelTier {
    /// Classifies a GGUF VLM model by its catalog ID and filename so context/VRAM budgets
    /// stay strictly within `<= 6 GB` GPU VRAM.
    pub fn classify(model_id: &str, filename: &str) -> Self {
        let combined = format!(
            "{} {}",
            model_id.to_ascii_lowercase(),
            filename.to_ascii_lowercase()
        );
        if combined.contains("smolvlm2") || combined.contains("2.2b") || combined.contains("2-2b") {
            Self::SmolVlm2_2_2B
        } else if combined.contains("smolvlm") {
            Self::SmolVlm500M
        } else if combined.contains("qwen3-vl-4b") || combined.contains("qwen3_vl_4b") {
            Self::Qwen3Vl4B
        } else if combined.contains("qwen3-vl-2b")
            || combined.contains("qwen3_vl_2b")
            || combined.contains("qwen3-vl")
        {
            Self::Qwen3Vl2B
        } else {
            Self::GenericGguf
        }
    }

    fn base_vram_mb(self) -> u64 {
        match self {
            Self::SmolVlm500M => 1536,
            Self::SmolVlm2_2_2B => 3584,
            Self::Qwen3Vl2B => 4608,
            Self::Qwen3Vl4B => 5800,
            Self::GenericGguf => 4608,
        }
    }

    fn default_gpu_layers(self) -> u32 {
        match self {
            Self::SmolVlm500M => 99,
            Self::SmolVlm2_2_2B => 99,
            Self::Qwen3Vl2B => 99,
            // Cap offload layers on 4B so KV cache + mmproj stay strictly <= 5.8 GB VRAM.
            Self::Qwen3Vl4B => 36,
            Self::GenericGguf => 48,
        }
    }

    fn default_ctx_size(self, profile: PerformanceProfile) -> u32 {
        match (self, profile) {
            (_, PerformanceProfile::Eco) => 2048,
            (Self::Qwen3Vl4B, PerformanceProfile::Balanced) => 3072,
            (Self::Qwen3Vl4B, PerformanceProfile::Ultra) => 3584,
            (Self::GenericGguf, _) => 3072,
            _ => 4096,
        }
    }

    fn max_images(self, profile: PerformanceProfile) -> usize {
        match (self, profile) {
            (Self::Qwen3Vl4B, _) | (_, PerformanceProfile::Eco) => 6,
            _ => 8,
        }
    }
}

/// Effective per-run resource budget passed to `llama.cpp` so VRAM never exceeds `6 GB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VlmResourceBudget {
    pub tier: VlmModelTier,
    pub estimated_peak_vram_mb: u64,
    pub ctx_size: u32,
    pub gpu_layers: u32,
    pub threads: usize,
    pub max_tokens: u32,
    pub max_images: usize,
}

/// Computes bounded `llama.cpp` execution parameters (`-c`, `-ngl`, `-t`, `-n`, max images)
/// adhering strictly to `<= 6 GB` VRAM and `PerformanceProfile` budgets.
pub fn compute_vlm_budget(
    tier: VlmModelTier,
    backend: RuntimeBackendType,
    ep: ExecutionProvider,
    profile: PerformanceProfile,
    host_vram_mb: u64,
    logical_cores: usize,
    requested_max_tokens: u32,
) -> VlmResourceBudget {
    let perf = profile.budget(logical_cores.max(1));
    let ctx_size = tier.default_ctx_size(profile);
    let max_images = tier.max_images(profile);
    let max_tokens = requested_max_tokens.clamp(64, 2048);

    let force_cpu = ep == ExecutionProvider::Cpu || backend == RuntimeBackendType::Cpu;
    let base_vram = tier.base_vram_mb().min(MAX_VLM_VRAM_BUDGET_MB);

    let (gpu_layers, estimated_peak_vram_mb) = if force_cpu {
        (0, 0)
    } else {
        let cap_mb = if host_vram_mb > 0 {
            host_vram_mb.min(MAX_VLM_VRAM_BUDGET_MB)
        } else {
            MAX_VLM_VRAM_BUDGET_MB
        };
        let default_layers = tier.default_gpu_layers();
        if cap_mb >= base_vram {
            (default_layers, base_vram)
        } else if cap_mb < 1536 {
            (0, 0)
        } else {
            let scaled = ((u64::from(default_layers) * cap_mb) / base_vram.max(1)).clamp(4, 99);
            (scaled as u32, cap_mb)
        }
    };

    VlmResourceBudget {
        tier,
        estimated_peak_vram_mb,
        ctx_size,
        gpu_layers,
        threads: perf.max_cpu_threads,
        max_tokens,
        max_images,
    }
}

/// Request payload passed to [`VlmRuntimeCore::infer`].
#[derive(Debug, Clone)]
pub struct VlmInferenceRequest {
    pub model_id: Option<String>,
    pub system_prompt: String,
    pub user_prompt: String,
    pub image_paths: Vec<PathBuf>,
    pub max_tokens: u32,
    pub temperature: f32,
    pub timeout: Duration,
}

impl Default for VlmInferenceRequest {
    fn default() -> Self {
        Self {
            model_id: None,
            system_prompt: String::new(),
            user_prompt: String::new(),
            image_paths: Vec::new(),
            max_tokens: 768,
            temperature: 0.3,
            timeout: Duration::from_secs(DEFAULT_VLM_TIMEOUT_SECS),
        }
    }
}

/// Structured result returned after a one-shot `llama.cpp` VLM run has exited and freed VRAM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VlmInferenceOutput {
    pub text: String,
    pub model_id: String,
    pub runtime_id: String,
    pub backend_type: RuntimeBackendType,
    pub used_cpu_fallback: bool,
    pub used_multimodal: bool,
    pub mmproj_path: Option<PathBuf>,
    pub budget: VlmResourceBudget,
    pub inference_ms: u128,
}

/// Concrete CLI invocation passed to a [`VlmProcessRunner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VlmProcessInvocation {
    pub binary_path: PathBuf,
    pub working_dir: PathBuf,
    pub args: Vec<String>,
    pub timeout: Duration,
}

/// Captured stdout/stderr and exit status from a completed `llama.cpp` CLI process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VlmProcessOutput {
    pub status_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Process runner seam decoupled from OS spawning so `src-tauri/tests/` can run deterministically offline.
pub trait VlmProcessRunner: Send + Sync + 'static {
    fn run(
        &self,
        invocation: VlmProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<VlmProcessOutput, AppError>> + Send>>;

    /// Optional non-blocking probe checking whether a GPU runtime pack exposes at least one
    /// hardware GPU device (`--list-devices`). Returns `None` when probing is not supported.
    fn has_gpu_device(
        &self,
        _binary_path: &Path,
        _working_dir: &Path,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Option<bool>> + Send>> {
        Box::pin(async { None })
    }
}

/// Parses `llama-cli --list-devices` output and returns `true` when at least one non-CPU GPU
/// device is listed (returns `false` for empty output or `Available devices: (none)`).
pub fn parse_llama_list_devices_has_gpu(output: &str) -> bool {
    let mut after_header = false;
    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("available devices") {
            after_header = true;
            continue;
        }
        if !after_header || !line.contains(':') {
            continue;
        }
        if lower.starts_with("cpu") || lower.starts_with("warning") || lower.starts_with("error") {
            continue;
        }
        return true;
    }
    false
}

/// Production one-shot `llama.cpp` subprocess runner (zero HTTP/localhost servers, immediate
/// process termination on return/error/cancel for guaranteed GPU VRAM unload).
#[derive(Default)]
pub struct LocalLlamaProcessRunner;

impl VlmProcessRunner for LocalLlamaProcessRunner {
    fn run(
        &self,
        invocation: VlmProcessInvocation,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Result<VlmProcessOutput, AppError>> + Send>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(AppError::ErrCancelled);
            }

            tokio::task::spawn_blocking(move || run_blocking_llama_process(invocation, cancel))
                .await
                .map_err(|err| {
                    AppError::ErrValidation(format!("VLM worker thread failed: {err}"))
                })?
        })
    }

    fn has_gpu_device(
        &self,
        binary_path: &Path,
        working_dir: &Path,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Option<bool>> + Send>> {
        let invocation = VlmProcessInvocation {
            binary_path: binary_path.to_path_buf(),
            working_dir: working_dir.to_path_buf(),
            args: vec!["--list-devices".to_string()],
            timeout: Duration::from_secs(5),
        };
        let fut = self.run(invocation, cancel);
        Box::pin(async move {
            let out = fut.await.ok()?;
            if out.status_code != 0 {
                return None;
            }
            Some(parse_llama_list_devices_has_gpu(&format!(
                "{}\n{}",
                out.stdout, out.stderr
            )))
        })
    }
}

fn kill_process_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
    }
}

fn read_bounded_stream<R: Read>(mut reader: R, limit: usize) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let remaining = limit.saturating_sub(buf.len());
                if remaining > 0 {
                    buf.extend_from_slice(&chunk[..n.min(remaining)]);
                }
            }
            Err(_) => break,
        }
    }
    buf
}

fn run_blocking_llama_process(
    invocation: VlmProcessInvocation,
    cancel: CancellationToken,
) -> Result<VlmProcessOutput, AppError> {
    let mut command = Command::new(&invocation.binary_path);
    command
        .current_dir(&invocation.working_dir)
        .args(&invocation.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = command.spawn().map_err(|err| {
        AppError::ErrValidation(format!(
            "Failed to launch local llama.cpp binary '{}': {err}",
            invocation.binary_path.display()
        ))
    })?;

    let child_pid = child.id();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_handle = thread::spawn(move || {
        stdout_pipe.map_or_else(Vec::new, |r| read_bounded_stream(r, MAX_VLM_STDOUT_BYTES))
    });
    let stderr_handle = thread::spawn(move || {
        stderr_pipe.map_or_else(Vec::new, |r| read_bounded_stream(r, MAX_VLM_STDERR_BYTES))
    });

    let started = Instant::now();
    let status = loop {
        if cancel.is_cancelled() {
            kill_process_tree(child_pid);
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            return Err(AppError::ErrCancelled);
        }

        if started.elapsed() >= invocation.timeout {
            kill_process_tree(child_pid);
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            return Err(AppError::ErrValidation(format!(
                "Local llama.cpp inference timed out after {}s",
                invocation.timeout.as_secs()
            )));
        }

        match child.try_wait() {
            Ok(Some(exit_status)) => break exit_status,
            Ok(None) => thread::sleep(PROCESS_POLL_INTERVAL),
            Err(err) => {
                kill_process_tree(child_pid);
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(AppError::ErrValidation(format!(
                    "Failed waiting on local llama.cpp process: {err}"
                )));
            }
        }
    };

    let stdout_bytes = stdout_handle.join().unwrap_or_default();
    let stderr_bytes = stderr_handle.join().unwrap_or_default();

    Ok(VlmProcessOutput {
        status_code: status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
    })
}

/// Resolves a companion multimodal projector (`mmproj`) GGUF inside the model's directory
/// (under canonical `model_storage_dir`) matching `model_id` / model stem.
pub fn resolve_mmproj_path(model_path: &Path, model_id: &str) -> Option<PathBuf> {
    let parent = model_path.parent()?;
    let stem = model_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    let exact_candidates = [
        parent.join(format!("{model_id}.mmproj.gguf")),
        parent.join(format!("mmproj-{model_id}.gguf")),
        parent.join(format!("{stem}.mmproj.gguf")),
        parent.join(format!("{stem}-mmproj.gguf")),
    ];
    for candidate in exact_candidates {
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let model_tokens = extract_match_tokens(model_id);
    if model_tokens.is_empty() {
        return None;
    }

    let entries = fs::read_dir(parent).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            if !path.is_file() {
                return false;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                return false;
            };
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".gguf") || !lower.contains("mmproj") {
                return false;
            }
            let candidate_tokens = extract_match_tokens(name);
            model_tokens
                .iter()
                .all(|token| candidate_tokens.contains(token))
        })
        .collect();
    matches.sort();
    matches.into_iter().next()
}

fn extract_match_tokens(raw: &str) -> Vec<String> {
    raw.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| {
            part.len() >= 2
                && !matches!(
                    *part,
                    "gguf" | "mmproj" | "instruct" | "model" | "q4" | "q8" | "f16" | "fp16" | "km"
                )
        })
        .map(str::to_string)
        .collect()
}

/// Resolves the one-shot CLI executable (`llama-mtmd-cli` / `llama-cli`) inside an installed
/// `llama.cpp` runtime pack directory (never launching `llama-server`).
pub fn resolve_llama_cli_binary(
    installed_dir: &Path,
    entrypoint_path: &Path,
    requires_multimodal: bool,
) -> Result<PathBuf, AppError> {
    let candidates: &[&str] = if requires_multimodal {
        #[cfg(windows)]
        {
            &["llama-mtmd-cli.exe", "llama-llava-cli.exe", "llama-cli.exe"]
        }
        #[cfg(not(windows))]
        {
            &["llama-mtmd-cli", "llama-llava-cli", "llama-cli"]
        }
    } else {
        #[cfg(windows)]
        {
            &["llama-cli.exe", "llama-mtmd-cli.exe"]
        }
        #[cfg(not(windows))]
        {
            &["llama-cli", "llama-mtmd-cli"]
        }
    };

    for name in candidates {
        let candidate = installed_dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    let entry_name = entrypoint_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if entrypoint_path.is_file() && !entry_name.contains("server") {
        return Ok(entrypoint_path.to_path_buf());
    }

    Err(AppError::ErrValidation(format!(
        "Installed llama.cpp runtime pack in '{}' does not contain a local CLI binary (expected llama-mtmd-cli or llama-cli)",
        installed_dir.display()
    )))
}

/// Builds bounded one-shot `llama.cpp` CLI arguments (`-m`, optional `--mmproj`/`--image`,
/// `-c`, `-ngl`, `-t`, `-n`, `--temp`, `--single-turn` for text-only `llama-cli`).
pub fn build_llama_cli_args(
    model_path: &Path,
    mmproj_path: Option<&Path>,
    prepared_images: &[PathBuf],
    system_prompt: &str,
    user_prompt: &str,
    budget: VlmResourceBudget,
    temperature: f32,
) -> Vec<String> {
    let mut args = vec![
        "-m".to_string(),
        model_path.to_string_lossy().into_owned(),
        "-c".to_string(),
        budget.ctx_size.to_string(),
        "-ngl".to_string(),
        budget.gpu_layers.to_string(),
        "-t".to_string(),
        budget.threads.to_string(),
        "-n".to_string(),
        budget.max_tokens.to_string(),
        "--temp".to_string(),
        format!("{:.2}", temperature.clamp(0.0, 1.5)),
        "--top-p".to_string(),
        "0.90".to_string(),
        "--log-disable".to_string(),
    ];

    if let Some(mmproj) = mmproj_path
        && !prepared_images.is_empty()
    {
        args.push("--mmproj".to_string());
        args.push(mmproj.to_string_lossy().into_owned());
        args.push(if budget.gpu_layers > 0 {
            "--mmproj-offload".to_string()
        } else {
            "--no-mmproj-offload".to_string()
        });
        for image_path in prepared_images {
            args.push("--image".to_string());
            args.push(image_path.to_string_lossy().into_owned());
        }
    } else {
        args.push("--no-display-prompt".to_string());
        args.push("--single-turn".to_string());
    }

    let trimmed_system = system_prompt.trim();
    if !trimmed_system.is_empty() {
        args.push("-sys".to_string());
        args.push(trimmed_system.to_string());
    }
    args.push("-p".to_string());
    args.push(user_prompt.to_string());

    args
}

/// RAII temp directory holding `<= 512px` resized copies of VLM input frames, deleted on Drop.
struct VlmPreparedImagesGuard {
    temp_dir: PathBuf,
    image_paths: Vec<PathBuf>,
}

impl Drop for VlmPreparedImagesGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.temp_dir);
    }
}

fn prepare_vlm_images(
    source_paths: &[PathBuf],
    max_images: usize,
) -> Result<VlmPreparedImagesGuard, AppError> {
    let temp_dir = std::env::temp_dir().join(format!("mig_vlm_frames_{}", Uuid::new_v4()));
    if source_paths.is_empty() || max_images == 0 {
        return Ok(VlmPreparedImagesGuard {
            temp_dir,
            image_paths: Vec::new(),
        });
    }

    fs::create_dir_all(&temp_dir).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to create VLM temp frame directory '{}': {err}",
            temp_dir.display()
        ))
    })?;

    let mut prepared = Vec::with_capacity(source_paths.len().min(max_images));
    for (idx, path) in source_paths.iter().take(max_images).enumerate() {
        let decoded = open_validated_reader(path)?.decode().map_err(|err| {
            AppError::ErrImageDecode(format!(
                "Failed to decode VLM input frame '{}': {err}",
                path.display()
            ))
        })?;
        let rgb = decoded.to_rgb8();
        let resized = if rgb.width() > MAX_VLM_IMAGE_WIDTH {
            let scale = f64::from(MAX_VLM_IMAGE_WIDTH) / f64::from(rgb.width());
            let target_h = ((f64::from(rgb.height()) * scale).round() as u32).max(1);
            resize(&rgb, MAX_VLM_IMAGE_WIDTH, target_h, FilterType::Triangle)
        } else {
            rgb
        };
        let jpeg_bytes = encode_jpeg_mozjpeg(
            &image::DynamicImage::ImageRgb8(resized),
            VLM_JPEG_QUALITY,
            RgbColor {
                r: 255,
                g: 255,
                b: 255,
            },
            true,
            &ExtractedMetadata::default(),
        )?;
        let out_path = temp_dir.join(format!("vlm_frame_{idx:02}.jpg"));
        fs::write(&out_path, &jpeg_bytes).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to write VLM temp frame '{}': {err}",
                out_path.display()
            ))
        })?;
        prepared.push(out_path);
    }

    Ok(VlmPreparedImagesGuard {
        temp_dir,
        image_paths: prepared,
    })
}

struct ActiveSessionGuard {
    counter: Arc<AtomicUsize>,
}

impl ActiveSessionGuard {
    fn acquire(counter: &Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::SeqCst);
        Self {
            counter: Arc::clone(counter),
        }
    }
}

impl Drop for ActiveSessionGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

struct VlmRuntimeInner<R: VlmProcessRunner> {
    config_store: ConfigStore,
    model_manager: ModelManager,
    runtime_manager: RuntimeManager,
    runner: Arc<R>,
    active_sessions: Arc<AtomicUsize>,
    // Serializes concurrent VLM invocations so <= 6 GB VRAM is never doubled by overlapping runs.
    vram_gate: Arc<tokio::sync::Mutex<()>>,
}

/// Shared platform service for one-shot local `llama.cpp` GGUF Vision-Language Model inference
/// (`SmolVLM-500M`, `SmolVLM2-2.2B`, `Qwen3-VL-2B`, `Qwen3-VL-4B`, `<= 6 GB` VRAM with immediate unload).
pub struct VlmRuntimeCore<R: VlmProcessRunner> {
    inner: Arc<VlmRuntimeInner<R>>,
}

impl<R: VlmProcessRunner> Clone for VlmRuntimeCore<R> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// Production VLM runtime backed by local one-shot `llama.cpp` CLI subprocesses.
pub type VlmRuntime = VlmRuntimeCore<LocalLlamaProcessRunner>;

impl VlmRuntime {
    /// Creates a production `VlmRuntime` bound to `ConfigStore`, `ModelManager`, and `RuntimeManager`.
    pub fn new(
        config_store: ConfigStore,
        model_manager: ModelManager,
        runtime_manager: RuntimeManager,
    ) -> Self {
        Self::with_runner(
            config_store,
            model_manager,
            runtime_manager,
            Arc::new(LocalLlamaProcessRunner),
        )
    }
}

impl<R: VlmProcessRunner> VlmRuntimeCore<R> {
    /// Creates a `VlmRuntimeCore` with a custom [`VlmProcessRunner`] for deterministic offline tests.
    pub fn with_runner(
        config_store: ConfigStore,
        model_manager: ModelManager,
        runtime_manager: RuntimeManager,
        runner: Arc<R>,
    ) -> Self {
        Self {
            inner: Arc::new(VlmRuntimeInner {
                config_store,
                model_manager,
                runtime_manager,
                runner,
                active_sessions: Arc::new(AtomicUsize::new(0)),
                vram_gate: Arc::new(tokio::sync::Mutex::new(())),
            }),
        }
    }

    /// Returns the number of currently active `llama.cpp` VLM inference sessions (`0` once unloaded).
    pub fn active_sessions(&self) -> usize {
        self.inner.active_sessions.load(Ordering::SeqCst)
    }

    /// Returns `true` when both an installed `yt_context_vlm` GGUF model and a compatible
    /// installed `llama.cpp` runtime pack are available on disk.
    pub fn is_available(&self, requested_model_id: Option<&str>) -> bool {
        let Ok(settings) = self.inner.config_store.get() else {
            return false;
        };
        let model_ok = self
            .resolve_vlm_model(&settings, requested_model_id)
            .is_ok();
        let runtime_ok = self
            .inner
            .runtime_manager
            .resolve_active_runtime(RuntimeFormat::Gguf, &settings)
            .is_ok();
        model_ok && runtime_ok
    }

    /// Executes one bounded, cancellable local `llama.cpp` VLM inference pass and unloads
    /// immediately upon return, error, or cancellation.
    pub async fn infer(
        &self,
        request: &VlmInferenceRequest,
        cancel: &CancellationToken,
    ) -> Result<VlmInferenceOutput, AppError> {
        if cancel.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }
        if request.user_prompt.trim().is_empty() {
            return Err(AppError::ErrValidation(
                "VLM inference prompt must not be empty".to_string(),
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
            self.resolve_vlm_model(&settings, request.model_id.as_deref())?;
        let _model_lease = self
            .inner
            .model_manager
            .acquire_model_lease(&model_info.id)?;

        let runtime_selection = self
            .inner
            .runtime_manager
            .resolve_active_runtime(RuntimeFormat::Gguf, &settings)?;
        let mut primary_runtime_id = runtime_selection.pack.id.clone();
        let mut primary_backend = runtime_selection.pack.backend_type;
        let mut _primary_runtime_lease = self
            .inner
            .runtime_manager
            .acquire_lease(&primary_runtime_id)?;

        let filename = model_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&model_info.id);
        let tier = VlmModelTier::classify(&model_info.id, filename);
        let survey = self.inner.runtime_manager.hardware_survey();
        let logical_cores = thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(4);

        let mmproj_path = if request.image_paths.is_empty() {
            None
        } else {
            let found = resolve_mmproj_path(&model_path, &model_info.id);
            if found.is_none() {
                log_backend(
                    LogLevel::Warn,
                    "services::vlm_runtime",
                    Some("/thumbnail"),
                    &format!(
                        "No companion mmproj GGUF found for '{}' in model_storage_dir; running text-context VLM pass",
                        model_info.id
                    ),
                );
            }
            found
        };

        let prepared_images = if mmproj_path.is_some() {
            prepare_vlm_images(
                &request.image_paths,
                tier.max_images(settings.performance_profile),
            )?
        } else {
            VlmPreparedImagesGuard {
                temp_dir: PathBuf::new(),
                image_paths: Vec::new(),
            }
        };
        let used_multimodal = mmproj_path.is_some() && !prepared_images.image_paths.is_empty();

        let mut installed_dir = runtime_selection
            .pack
            .installed_path
            .as_deref()
            .map(PathBuf::from)
            .ok_or_else(|| AppError::ErrModelMissing(primary_runtime_id.clone()))?;
        let mut entrypoint_path = runtime_selection
            .pack
            .entrypoint_path
            .as_deref()
            .map(PathBuf::from)
            .ok_or_else(|| AppError::ErrModelMissing(primary_runtime_id.clone()))?;
        let mut primary_binary =
            resolve_llama_cli_binary(&installed_dir, &entrypoint_path, used_multimodal)?;

        // If the selected GPU pack reports zero usable devices (e.g. ROCm on an unsupported
        // Windows GPU), switch to an installed compatible GPU pack (e.g. Vulkan) that exposes one.
        if settings.execution_provider != ExecutionProvider::Cpu
            && primary_backend != RuntimeBackendType::Cpu
            && self
                .inner
                .runner
                .has_gpu_device(&primary_binary, &installed_dir, cancel.clone())
                .await
                == Some(false)
            && let Ok(packs) = self
                .inner
                .runtime_manager
                .list_runtimes(Some(settings.runtime_update_channel), None)
        {
            let mut alternatives: Vec<_> = packs
                .into_iter()
                .filter(|pack| {
                    pack.format == RuntimeFormat::Gguf
                        && pack.id != primary_runtime_id
                        && pack.backend_type != RuntimeBackendType::Cpu
                        && pack.compatibility == RuntimeCompatibility::Compatible
                        && matches!(
                            pack.status,
                            RuntimeInstallStatus::Installed | RuntimeInstallStatus::UpdateAvailable
                        )
                        && pack.installed_path.is_some()
                        && pack.entrypoint_path.is_some()
                })
                .collect();
            alternatives.sort_by_key(|pack| {
                if pack.backend_type == RuntimeBackendType::Vulkan {
                    0u8
                } else {
                    1u8
                }
            });

            for alt in alternatives {
                let Some(alt_dir) = alt.installed_path.as_deref().map(PathBuf::from) else {
                    continue;
                };
                let Some(alt_entry) = alt.entrypoint_path.as_deref().map(PathBuf::from) else {
                    continue;
                };
                let Ok(alt_bin) = resolve_llama_cli_binary(&alt_dir, &alt_entry, used_multimodal)
                else {
                    continue;
                };
                if self
                    .inner
                    .runner
                    .has_gpu_device(&alt_bin, &alt_dir, cancel.clone())
                    .await
                    == Some(true)
                    && let Ok(alt_lease) = self.inner.runtime_manager.acquire_lease(&alt.id)
                {
                    log_backend(
                        LogLevel::Warn,
                        "services::vlm_runtime",
                        Some("/thumbnail"),
                        &format!(
                            "GPU VLM pack '{}' reported no GPU devices; switching to '{}' ({})",
                            primary_runtime_id,
                            alt.id,
                            alt.backend_type.as_str()
                        ),
                    );
                    primary_runtime_id = alt.id;
                    primary_backend = alt.backend_type;
                    installed_dir = alt_dir;
                    entrypoint_path = alt_entry;
                    primary_binary = alt_bin;
                    _primary_runtime_lease = alt_lease;
                    break;
                }
            }
        }

        let budget = compute_vlm_budget(
            tier,
            primary_backend,
            settings.execution_provider,
            settings.performance_profile,
            survey.vram_mb.unwrap_or(0),
            logical_cores,
            request.max_tokens,
        );

        let primary_args = build_llama_cli_args(
            &model_path,
            mmproj_path.as_deref(),
            &prepared_images.image_paths,
            &request.system_prompt,
            &request.user_prompt,
            budget,
            request.temperature,
        );

        let _active_guard = ActiveSessionGuard::acquire(&self.inner.active_sessions);
        let primary_result = self
            .inner
            .runner
            .run(
                VlmProcessInvocation {
                    binary_path: primary_binary.clone(),
                    working_dir: installed_dir.clone(),
                    args: primary_args,
                    timeout: request.timeout,
                },
                cancel.clone(),
            )
            .await;

        let mut active_runtime_id = primary_runtime_id.clone();
        let mut active_backend = primary_backend;
        let mut active_budget = budget;
        let mut used_cpu_fallback = runtime_selection.fallback_to_cpu;

        let process_output = match primary_result {
            Ok(out) if out.status_code == 0 => out,
            Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
            primary_failure => {
                let failure_detail = describe_vlm_failure(&primary_failure);

                let can_retry_cpu = settings.execution_provider == ExecutionProvider::Auto
                    && primary_backend != RuntimeBackendType::Cpu
                    && !is_vlm_cli_error(&failure_detail);

                if !can_retry_cpu {
                    return Err(classify_vlm_error(
                        primary_backend,
                        &format!("llama.cpp ({primary_runtime_id}) failed: {failure_detail}"),
                    ));
                }

                log_backend(
                    LogLevel::Warn,
                    "services::vlm_runtime",
                    Some("/thumbnail"),
                    &format!(
                        "GPU VLM pack '{primary_runtime_id}' failed ({failure_detail}); retrying on CPU (-ngl 0)"
                    ),
                );

                let cpu_budget = compute_vlm_budget(
                    tier,
                    RuntimeBackendType::Cpu,
                    ExecutionProvider::Cpu,
                    settings.performance_profile,
                    0,
                    logical_cores,
                    request.max_tokens,
                );

                let mut cpu_settings = settings.clone();
                cpu_settings.execution_provider = ExecutionProvider::Cpu;
                let (retry_binary, retry_dir, _cpu_lease) = match self
                    .inner
                    .runtime_manager
                    .resolve_active_runtime(RuntimeFormat::Gguf, &cpu_settings)
                {
                    Ok(cpu_sel) => {
                        let cpu_id = cpu_sel.pack.id.clone();
                        let lease = self.inner.runtime_manager.acquire_lease(&cpu_id).ok();
                        let cdir = cpu_sel
                            .pack
                            .installed_path
                            .as_deref()
                            .map(PathBuf::from)
                            .unwrap_or_else(|| installed_dir.clone());
                        let centry = cpu_sel
                            .pack
                            .entrypoint_path
                            .as_deref()
                            .map(PathBuf::from)
                            .unwrap_or_else(|| entrypoint_path.clone());
                        let cbin = resolve_llama_cli_binary(&cdir, &centry, used_multimodal)
                            .unwrap_or_else(|_| primary_binary.clone());
                        active_runtime_id = cpu_id;
                        (cbin, cdir, lease)
                    }
                    Err(_) => (primary_binary.clone(), installed_dir.clone(), None),
                };

                active_backend = RuntimeBackendType::Cpu;
                active_budget = cpu_budget;
                used_cpu_fallback = true;

                let cpu_args = build_llama_cli_args(
                    &model_path,
                    mmproj_path.as_deref(),
                    &prepared_images.image_paths,
                    &request.system_prompt,
                    &request.user_prompt,
                    cpu_budget,
                    request.temperature,
                );

                let retry_out = self
                    .inner
                    .runner
                    .run(
                        VlmProcessInvocation {
                            binary_path: retry_binary,
                            working_dir: retry_dir,
                            args: cpu_args,
                            timeout: request.timeout,
                        },
                        cancel.clone(),
                    )
                    .await?;

                if retry_out.status_code != 0 {
                    let retry_detail = sanitize_stderr_tail(&retry_out.stderr);
                    return Err(AppError::ErrValidation(format!(
                        "llama.cpp CPU fallback failed (exit {}): {retry_detail}",
                        retry_out.status_code
                    )));
                }
                retry_out
            }
        };

        let inference_ms = started.elapsed().as_millis();
        log_backend(
            LogLevel::Info,
            "services::vlm_runtime",
            Some("/thumbnail"),
            &format!(
                "vlm_infer model={} runtime={} backend={} cpu_fallback={} multimodal={} images={} ctx={} ngl={} est_vram_mb={} inference_ms={}",
                model_info.id,
                active_runtime_id,
                active_backend.as_str(),
                used_cpu_fallback,
                used_multimodal,
                prepared_images.image_paths.len(),
                active_budget.ctx_size,
                active_budget.gpu_layers,
                active_budget.estimated_peak_vram_mb,
                inference_ms
            ),
        );

        Ok(VlmInferenceOutput {
            text: process_output.stdout.trim().to_string(),
            model_id: model_info.id,
            runtime_id: active_runtime_id,
            backend_type: active_backend,
            used_cpu_fallback,
            used_multimodal,
            mmproj_path,
            budget: active_budget,
            inference_ms,
        })
    }

    fn resolve_vlm_model(
        &self,
        settings: &AppSettings,
        requested_model_id: Option<&str>,
    ) -> Result<(ModelInfo, PathBuf), AppError> {
        let models = self.inner.model_manager.list_models()?;
        let installed_vlms: Vec<ModelInfo> = models
            .into_iter()
            .filter(|m| {
                m.feature == ModelFeature::YtContextVlm
                    && m.format == ModelFormat::Gguf
                    && matches!(
                        m.status,
                        ModelInstallStatus::Installed | ModelInstallStatus::UpdateAvailable
                    )
                    && m.installed_path.is_some()
            })
            .collect();

        if let Some(explicit_id) = requested_model_id.map(str::trim).filter(|s| !s.is_empty()) {
            let found = installed_vlms
                .into_iter()
                .find(|m| m.id == explicit_id)
                .ok_or_else(|| AppError::ErrModelMissing(explicit_id.to_string()))?;
            let path = self
                .inner
                .model_manager
                .resolve_installed_model_path(&found.id)?;
            return Ok((found, path));
        }

        let configured_default = settings
            .default_models
            .get(ModelFeature::YtContextVlm.as_str())
            .map(String::as_str);

        let chosen = configured_default
            .and_then(|id| installed_vlms.iter().find(|m| m.id == id))
            .or_else(|| installed_vlms.iter().find(|m| m.is_active_default))
            .or_else(|| installed_vlms.iter().find(|m| m.default))
            .or_else(|| installed_vlms.first())
            .cloned()
            .ok_or_else(|| AppError::ErrModelMissing("yt_context_vlm".to_string()))?;

        let path = self
            .inner
            .model_manager
            .resolve_installed_model_path(&chosen.id)?;
        Ok((chosen, path))
    }
}

fn is_vlm_cli_error(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    lower.contains("invalid argument")
        || lower.contains("unknown argument")
        || lower.contains("missing argument")
}

fn classify_vlm_error(backend: RuntimeBackendType, detail: &str) -> AppError {
    if backend == RuntimeBackendType::Cpu || is_vlm_cli_error(detail) {
        AppError::ErrValidation(detail.to_string())
    } else {
        AppError::ErrGpuExecution(detail.to_string())
    }
}

fn describe_vlm_failure(result: &Result<VlmProcessOutput, AppError>) -> String {
    match result {
        Ok(out) => format!(
            "exit {} ({})",
            out.status_code,
            sanitize_stderr_tail(&out.stderr)
        ),
        Err(err) => err.to_string(),
    }
}

fn sanitize_stderr_tail(stderr: &str) -> String {
    let cleaned: String = stderr
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return "no stderr output".to_string();
    }
    let max_chars = 240;
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let tail: String = trimmed
            .chars()
            .rev()
            .take(max_chars)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        format!("...{tail}")
    }
}
