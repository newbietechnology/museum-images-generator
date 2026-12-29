use crate::model::error::AppError;
use crate::model::provider::ExecutionProvider;
use crate::model::settings::PerformanceProfile;
use crate::services::config_store::ConfigStore;
use crate::services::hardware::{
    DirectMlAdapter, select_preferred_directml_adapter, survey_hardware,
};
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::{ModelLease, ModelManager};
use ort::environment::Environment;
use ort::ep;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Maximum number of ONNX sessions kept warm in RAM simultaneously (safe for 8 GB laptops).
pub const DEFAULT_MAX_CACHED_SESSIONS: usize = 2;

/// Default idle duration after which unused ONNX sessions are automatically unloaded.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(120);

/// Default polling interval for the background idle-session reaper.
pub const DEFAULT_IDLE_SWEEP_INTERVAL: Duration = Duration::from_secs(15);

/// Maximum default intra-op CPU threads for ONNX Runtime sessions.
const MAX_DEFAULT_CPU_THREADS: usize = 8;

/// Concrete execution provider actually backing a loaded ONNX Runtime session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActiveExecutionProvider {
    DirectMl,
    Cpu,
}

impl ActiveExecutionProvider {
    /// Converts this active provider into the shared `ExecutionProvider` enum.
    pub fn as_execution_provider(self) -> ExecutionProvider {
        match self {
            Self::DirectMl => ExecutionProvider::DirectMl,
            Self::Cpu => ExecutionProvider::Cpu,
        }
    }

    /// Returns a stable lowercase label for structured backend logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirectMl => "directml",
            Self::Cpu => "cpu",
        }
    }
}

/// Configuration controlling ONNX session caching, idle memory unloading, and CPU threading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrtRuntimeConfig {
    /// Maximum number of warm sessions retained in the LRU cache (`>= 1`).
    pub max_cached_sessions: usize,
    /// Duration an unused session may remain cached before automatic eviction.
    pub idle_timeout: Duration,
    /// Optional explicit CPU intra-op thread count (`None` uses bounded host parallelism).
    pub cpu_intra_threads: Option<usize>,
}

impl Default for OrtRuntimeConfig {
    fn default() -> Self {
        Self {
            max_cached_sessions: DEFAULT_MAX_CACHED_SESSIONS,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            cpu_intra_threads: None,
        }
    }
}

impl OrtRuntimeConfig {
    fn normalized(mut self) -> Self {
        self.max_cached_sessions = self.max_cached_sessions.max(1);
        if let Some(threads) = self.cpu_intra_threads {
            self.cpu_intra_threads = Some(threads.max(1));
        }
        self
    }

    fn resolved_cpu_threads(&self) -> usize {
        self.cpu_intra_threads.unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(2)
                .clamp(1, MAX_DEFAULT_CPU_THREADS)
        })
    }

    /// Resolves effective cache, idle timeout, and CPU thread limits for `profile`,
    /// preserving explicit non-default test/caller overrides.
    pub fn for_profile(&self, profile: PerformanceProfile) -> Self {
        let cores = std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(2);
        let budget = profile.budget(cores);
        let max_cached_sessions = if self.max_cached_sessions == DEFAULT_MAX_CACHED_SESSIONS {
            budget.max_cached_sessions
        } else {
            self.max_cached_sessions
                .min(budget.max_cached_sessions)
                .max(1)
        };
        let idle_timeout = if self.idle_timeout == DEFAULT_IDLE_TIMEOUT {
            Duration::from_secs(budget.idle_timeout_secs)
        } else {
            self.idle_timeout
        };
        let cpu_intra_threads = Some(
            self.cpu_intra_threads
                .unwrap_or(budget.max_cpu_threads)
                .max(1),
        );

        Self {
            max_cached_sessions,
            idle_timeout,
            cpu_intra_threads,
        }
    }
}

/// Outcome returned from an ONNX inference call, including effective provider, adapter, and fallback state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferenceOutcome<T> {
    pub output: T,
    pub requested_provider: ExecutionProvider,
    pub active_provider: ActiveExecutionProvider,
    pub adapter_name: Option<String>,
    pub device_id: Option<i32>,
    pub fallback_to_cpu: bool,
    pub fallback_reason: Option<String>,
}

/// Error returned by an inference closure executed against a checked-out session.
#[derive(Debug)]
pub enum OrtInferenceError {
    /// Runtime inference failure (triggers DirectML -> CPU fallback when running on DirectML).
    Execution(String),
    /// Non-provider application error (validation, cancellation, I/O) propagated immediately.
    App(AppError),
}

impl From<ort::Error> for OrtInferenceError {
    fn from(err: ort::Error) -> Self {
        Self::Execution(err.to_string())
    }
}

impl From<AppError> for OrtInferenceError {
    fn from(err: AppError) -> Self {
        Self::App(err)
    }
}

/// Diagnostic snapshot of a cached session entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedSessionInfo {
    pub model_id: String,
    pub model_path: PathBuf,
    pub provider: ActiveExecutionProvider,
    pub profile: PerformanceProfile,
    pub active_uses: usize,
    pub idle_for: Duration,
}

/// Session factory seam decoupling `OrtRuntimeCore` cache/fallback orchestration from `ort::Session`
/// so integration tests can deterministically exercise DirectML init/runtime fallbacks offline.
pub trait OrtSessionFactory: Send + Sync + 'static {
    type Session: Send + 'static;

    /// Returns `true` when this factory can attempt DirectML GPU initialization on the current host.
    fn directml_supported(&self) -> bool;

    /// Returns the preferred hardware DirectML adapter (`device_id` + display name), if known.
    fn directml_adapter(&self) -> Option<DirectMlAdapter> {
        None
    }

    /// Creates a new inference session from `model_path` using `provider`.
    fn create_session(
        &self,
        model_path: &Path,
        provider: ActiveExecutionProvider,
        config: &OrtRuntimeConfig,
    ) -> Result<Self::Session, String>;
}

/// Production `ort` session factory supporting Windows DirectML GPU and CPU execution providers.
#[derive(Debug, Default, Clone, Copy)]
pub struct RealOrtSessionFactory;

static ORT_ENV_INIT: OnceLock<Result<Environment, String>> = OnceLock::new();

fn ensure_ort_environment() -> Result<&'static Environment, String> {
    match ORT_ENV_INIT.get_or_init(|| {
        ort::init()
            .with_name("museum-image-generator")
            .build()
            .map_err(|err| format!("Failed to initialize ONNX Runtime environment: {err}"))
    }) {
        Ok(env) => Ok(env),
        Err(err) => Err(err.clone()),
    }
}

impl OrtSessionFactory for RealOrtSessionFactory {
    type Session = Session;

    fn directml_supported(&self) -> bool {
        #[cfg(windows)]
        {
            ep::directml::api().is_some() && self.directml_adapter().is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn directml_adapter(&self) -> Option<DirectMlAdapter> {
        #[cfg(windows)]
        {
            let survey = survey_hardware();
            if survey.directml_available {
                select_preferred_directml_adapter(&survey)
            } else {
                None
            }
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    fn create_session(
        &self,
        model_path: &Path,
        provider: ActiveExecutionProvider,
        config: &OrtRuntimeConfig,
    ) -> Result<Self::Session, String> {
        let env = ensure_ort_environment()?;

        let mut builder = Session::builder(env)
            .map_err(|err| format!("Failed to create ONNX Runtime session builder: {err}"))?;

        let opt_level = match provider {
            ActiveExecutionProvider::DirectMl => GraphOptimizationLevel::Level3,
            ActiveExecutionProvider::Cpu if config.max_cached_sessions <= 1 => {
                GraphOptimizationLevel::Level1
            }
            ActiveExecutionProvider::Cpu => GraphOptimizationLevel::Level3,
        };
        builder = builder
            .with_optimization_level(opt_level)
            .map_err(|err| format!("Failed to set ONNX graph optimization level: {err}"))?;

        match provider {
            ActiveExecutionProvider::DirectMl => {
                #[cfg(windows)]
                {
                    let dml_ep = if let Some(adapter) = self.directml_adapter() {
                        ep::DirectML::default()
                            .with_device_id(adapter.device_id)
                            .build()
                            .error_on_failure()
                    } else {
                        ep::DirectML::default()
                            .with_device_filter(ep::directml::DeviceFilter::Gpu)
                            .with_performance_preference(
                                ep::directml::PerformancePreference::HighPerformance,
                            )
                            .build()
                            .error_on_failure()
                    };

                    // DirectML requires disabling parallel execution and memory pattern optimization
                    // per Microsoft ONNX Runtime DirectML guidelines; capping CPU threads prevents
                    // ORT from spinning all host CPU cores while kernels run on the discrete GPU.
                    builder = builder
                        .with_parallel_execution(false)
                        .map_err(|err| {
                            format!("Failed to configure DirectML parallel execution flag: {err}")
                        })?
                        .with_memory_pattern(false)
                        .map_err(|err| {
                            format!("Failed to configure DirectML memory pattern flag: {err}")
                        })?
                        .with_intra_threads(1)
                        .map_err(|err| {
                            format!("Failed to configure DirectML intra-op thread count: {err}")
                        })?
                        .with_inter_threads(1)
                        .map_err(|err| {
                            format!("Failed to configure DirectML inter-op thread count: {err}")
                        })?
                        .with_execution_providers([dml_ep])
                        .map_err(|err| {
                            format!("Failed to register DirectML execution provider: {err}")
                        })?;
                }
                #[cfg(not(windows))]
                {
                    return Err(
                        "DirectML execution provider is only supported on Windows".to_string()
                    );
                }
            }
            ActiveExecutionProvider::Cpu => {
                let threads = config.resolved_cpu_threads();
                builder = builder
                    .with_intra_threads(threads)
                    .map_err(|err| format!("Failed to set CPU intra-op thread count: {err}"))?
                    .with_execution_providers([ep::CPU::default().build().error_on_failure()])
                    .map_err(|err| format!("Failed to register CPU execution provider: {err}"))?;
            }
        }

        builder
            .commit_from_file(model_path)
            .map_err(|err| format!("Failed to load ONNX session ({}): {err}", provider.as_str()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SessionCacheKey {
    model_id: String,
    model_path: PathBuf,
    provider: ActiveExecutionProvider,
    profile: PerformanceProfile,
}

struct CachedSessionEntry<S> {
    session: Arc<Mutex<S>>,
    active_uses: usize,
    last_used: Instant,
    lru_tick: u64,
}

struct SessionCacheState<S> {
    entries: HashMap<SessionCacheKey, CachedSessionEntry<S>>,
}

impl<S> Default for SessionCacheState<S> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }
}

struct OrtRuntimeInner<F: OrtSessionFactory> {
    config_store: ConfigStore,
    model_manager: ModelManager,
    config: OrtRuntimeConfig,
    factory: F,
    cache: Arc<Mutex<SessionCacheState<F::Session>>>,
    lru_clock: AtomicU64,
    directml_degraded_models: Mutex<HashSet<String>>,
}

struct SessionCheckout<S> {
    key: SessionCacheKey,
    session: Arc<Mutex<S>>,
    cache: Arc<Mutex<SessionCacheState<S>>>,
    _lease: ModelLease,
}

impl<S> Drop for SessionCheckout<S> {
    fn drop(&mut self) {
        let mut state = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(entry) = state.entries.get_mut(&self.key)
            && Arc::ptr_eq(&entry.session, &self.session)
        {
            entry.active_uses = entry.active_uses.saturating_sub(1);
            entry.last_used = Instant::now();
        }
    }
}

/// Shared ONNX Runtime service managing canonical model lookup, active `ModelLease` locking,
/// DirectML -> CPU fallback, bounded LRU session caching, and automatic idle memory unloading.
pub struct OrtRuntimeCore<F: OrtSessionFactory> {
    inner: Arc<OrtRuntimeInner<F>>,
}

impl<F: OrtSessionFactory> Clone for OrtRuntimeCore<F> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// Production ONNX Runtime service registered as Tauri managed state.
pub type OrtRuntime = OrtRuntimeCore<RealOrtSessionFactory>;

impl OrtRuntime {
    /// Creates a production `OrtRuntime` using default session cache limits (`max 2`, `120s` idle).
    pub fn new(config_store: ConfigStore, model_manager: ModelManager) -> Self {
        Self::with_config(config_store, model_manager, OrtRuntimeConfig::default())
    }

    /// Creates a production `OrtRuntime` with custom cache/idle/thread configuration.
    pub fn with_config(
        config_store: ConfigStore,
        model_manager: ModelManager,
        config: OrtRuntimeConfig,
    ) -> Self {
        Self::with_factory(config_store, model_manager, config, RealOrtSessionFactory)
    }
}

impl<F: OrtSessionFactory> OrtRuntimeCore<F> {
    /// Creates an `OrtRuntimeCore` backed by a custom [`OrtSessionFactory`] (used by tests).
    pub fn with_factory(
        config_store: ConfigStore,
        model_manager: ModelManager,
        config: OrtRuntimeConfig,
        factory: F,
    ) -> Self {
        Self {
            inner: Arc::new(OrtRuntimeInner {
                config_store,
                model_manager,
                config: config.normalized(),
                factory,
                cache: Arc::new(Mutex::new(SessionCacheState::default())),
                lru_clock: AtomicU64::new(1),
                directml_degraded_models: Mutex::new(HashSet::new()),
            }),
        }
    }

    /// Returns `true` when DirectML previously failed for any model and `Auto` mode is bypassing
    /// GPU probing for degraded model(s).
    pub fn is_directml_degraded(&self) -> bool {
        let degraded = self
            .inner
            .directml_degraded_models
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        !degraded.is_empty()
    }

    /// Returns `true` when DirectML previously failed for `model_id`.
    pub fn is_model_directml_degraded(&self, model_id: &str) -> bool {
        let degraded = self
            .inner
            .directml_degraded_models
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        degraded.contains(model_id.trim())
    }

    /// Clears any recorded DirectML degradation state (e.g. after provider or profile changes).
    pub fn reset_provider_health(&self) {
        let mut degraded = self
            .inner
            .directml_degraded_models
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        degraded.clear();
    }

    fn mark_model_directml_degraded(&self, model_id: &str) {
        let mut degraded = self
            .inner
            .directml_degraded_models
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        degraded.insert(model_id.to_string());
    }

    fn clear_model_directml_degraded(&self, model_id: &str) {
        let mut degraded = self
            .inner
            .directml_degraded_models
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        degraded.remove(model_id);
    }

    fn effective_profile_config(&self) -> (PerformanceProfile, OrtRuntimeConfig) {
        let profile = self
            .inner
            .config_store
            .get()
            .map(|settings| settings.performance_profile)
            .unwrap_or_default();
        (profile, self.inner.config.for_profile(profile))
    }

    /// Runs an inference closure against `model_id` using the configured `execution_provider`
    /// from `$APPCONFIG/settings.json` (with automatic DirectML -> CPU fallback).
    pub fn run_session<T, R>(
        &self,
        model_id: &str,
        run_fn: R,
    ) -> Result<InferenceOutcome<T>, AppError>
    where
        R: FnMut(&mut F::Session) -> Result<T, OrtInferenceError>,
    {
        let requested_provider = self.inner.config_store.get()?.execution_provider;
        self.run_session_with_provider(model_id, requested_provider, run_fn)
    }

    /// Runs an inference closure against `model_id` with an explicit `ExecutionProvider` override,
    /// enforcing canonical `model_storage_dir` resolution, active `ModelLease` locking, and
    /// DirectML -> CPU fallback on both initialization and runtime GPU errors.
    pub fn run_session_with_provider<T, R>(
        &self,
        model_id: &str,
        requested_provider: ExecutionProvider,
        mut run_fn: R,
    ) -> Result<InferenceOutcome<T>, AppError>
    where
        R: FnMut(&mut F::Session) -> Result<T, OrtInferenceError>,
    {
        let trimmed_id = model_id.trim();
        if trimmed_id.is_empty() {
            return Err(AppError::ErrValidation(
                "Model ID must not be empty".to_string(),
            ));
        }

        // Hold an active lease across path resolution, session creation, and inference so
        // `delete_model` and `model_storage_dir` migration cannot race with active jobs.
        let lease = self.inner.model_manager.acquire_model_lease(trimmed_id)?;
        let model_path = self
            .inner
            .model_manager
            .resolve_installed_model_path(trimmed_id)?;
        validate_onnx_extension(&model_path)?;
        let (profile, effective_config) = self.effective_profile_config();

        let adapter = self.inner.factory.directml_adapter();
        let adapter_name = adapter.as_ref().map(|a| a.name.clone());
        let device_id = adapter.as_ref().map(|a| a.device_id);

        match requested_provider {
            ExecutionProvider::Cpu => {
                let output = self.execute_on_provider(
                    ProviderExecRequest {
                        model_id: trimmed_id,
                        model_path: &model_path,
                        provider: ActiveExecutionProvider::Cpu,
                        profile,
                        config: &effective_config,
                    },
                    lease,
                    &mut run_fn,
                )?;
                log_inference_execution(
                    trimmed_id,
                    requested_provider,
                    ActiveExecutionProvider::Cpu,
                    None,
                    None,
                    None,
                );
                Ok(InferenceOutcome {
                    output,
                    requested_provider,
                    active_provider: ActiveExecutionProvider::Cpu,
                    adapter_name: None,
                    device_id: None,
                    fallback_to_cpu: false,
                    fallback_reason: None,
                })
            }
            ExecutionProvider::DirectMl => {
                if !self.inner.factory.directml_supported() {
                    let reason = "DirectML GPU execution provider is unavailable on this host (no hardware D3D12 GPU or DirectML runtime)".to_string();
                    log_directml_failure(
                        trimmed_id,
                        "host-check",
                        adapter_name.as_deref(),
                        device_id,
                        &reason,
                    );
                    return Err(AppError::ErrGpuExecution(reason));
                }

                match self.execute_on_provider_raw(
                    ProviderExecRequest {
                        model_id: trimmed_id,
                        model_path: &model_path,
                        provider: ActiveExecutionProvider::DirectMl,
                        profile,
                        config: &effective_config,
                    },
                    lease,
                    &mut run_fn,
                ) {
                    Ok(output) => {
                        self.clear_model_directml_degraded(trimmed_id);
                        log_inference_execution(
                            trimmed_id,
                            requested_provider,
                            ActiveExecutionProvider::DirectMl,
                            adapter_name.as_deref(),
                            device_id,
                            None,
                        );
                        Ok(InferenceOutcome {
                            output,
                            requested_provider,
                            active_provider: ActiveExecutionProvider::DirectMl,
                            adapter_name,
                            device_id,
                            fallback_to_cpu: false,
                            fallback_reason: None,
                        })
                    }
                    Err(ProviderExecutionError::App(app_err)) => Err(app_err),
                    Err(ProviderExecutionError::Init(reason)) => {
                        if is_model_graph_error(&reason) {
                            log_model_graph_error(
                                trimmed_id,
                                ActiveExecutionProvider::DirectMl,
                                &reason,
                            );
                            return Err(AppError::ErrValidation(format!(
                                "ONNX model '{trimmed_id}' is incompatible with ONNX Runtime: {reason}"
                            )));
                        }
                        log_directml_failure(
                            trimmed_id,
                            "session-init",
                            adapter_name.as_deref(),
                            device_id,
                            &reason,
                        );
                        Err(format_directml_error(
                            adapter_name.as_deref(),
                            device_id,
                            &reason,
                        ))
                    }
                    Err(ProviderExecutionError::Runtime(reason)) => {
                        if is_model_input_error(&reason) {
                            return Err(AppError::ErrValidation(format!(
                                "ONNX model '{trimmed_id}' rejected input tensor shape/type: {reason}"
                            )));
                        }
                        self.invalidate_entry(&SessionCacheKey {
                            model_id: trimmed_id.to_string(),
                            model_path: model_path.clone(),
                            provider: ActiveExecutionProvider::DirectMl,
                            profile,
                        });
                        log_directml_failure(
                            trimmed_id,
                            "runtime",
                            adapter_name.as_deref(),
                            device_id,
                            &reason,
                        );
                        Err(format_directml_error(
                            adapter_name.as_deref(),
                            device_id,
                            &reason,
                        ))
                    }
                }
            }
            ExecutionProvider::Auto => {
                let fallback_reason = if self.is_model_directml_degraded(trimmed_id) {
                    Some(
                        "DirectML previously failed for this model; using CPU fallback until provider settings reset"
                            .to_string(),
                    )
                } else if !self.inner.factory.directml_supported() {
                    let reason =
                        "DirectML execution provider is unavailable on this host".to_string();
                    log_directml_fallback(
                        trimmed_id,
                        "host-check",
                        adapter_name.as_deref(),
                        device_id,
                        &reason,
                    );
                    Some(reason)
                } else {
                    // Acquire a second lease handle for the DirectML attempt while keeping the
                    // primary lease alive in case we fall back to CPU cleanly.
                    let dml_lease = self.inner.model_manager.acquire_model_lease(trimmed_id)?;
                    match self.execute_on_provider_raw(
                        ProviderExecRequest {
                            model_id: trimmed_id,
                            model_path: &model_path,
                            provider: ActiveExecutionProvider::DirectMl,
                            profile,
                            config: &effective_config,
                        },
                        dml_lease,
                        &mut run_fn,
                    ) {
                        Ok(output) => {
                            self.clear_model_directml_degraded(trimmed_id);
                            drop(lease);
                            log_inference_execution(
                                trimmed_id,
                                requested_provider,
                                ActiveExecutionProvider::DirectMl,
                                adapter_name.as_deref(),
                                device_id,
                                None,
                            );
                            return Ok(InferenceOutcome {
                                output,
                                requested_provider,
                                active_provider: ActiveExecutionProvider::DirectMl,
                                adapter_name,
                                device_id,
                                fallback_to_cpu: false,
                                fallback_reason: None,
                            });
                        }
                        Err(ProviderExecutionError::App(app_err)) => {
                            return Err(app_err);
                        }
                        Err(ProviderExecutionError::Init(reason)) => {
                            if is_model_graph_error(&reason) {
                                log_model_graph_error(
                                    trimmed_id,
                                    ActiveExecutionProvider::DirectMl,
                                    &reason,
                                );
                                return Err(AppError::ErrValidation(format!(
                                    "ONNX model '{trimmed_id}' is incompatible with ONNX Runtime: {reason}"
                                )));
                            }
                            self.mark_model_directml_degraded(trimmed_id);
                            log_directml_fallback(
                                trimmed_id,
                                "session-init",
                                adapter_name.as_deref(),
                                device_id,
                                &reason,
                            );
                            Some(reason)
                        }
                        Err(ProviderExecutionError::Runtime(reason)) => {
                            if is_model_input_error(&reason) {
                                return Err(AppError::ErrValidation(format!(
                                    "ONNX model '{trimmed_id}' rejected input tensor shape/type: {reason}"
                                )));
                            }
                            self.mark_model_directml_degraded(trimmed_id);
                            self.invalidate_entry(&SessionCacheKey {
                                model_id: trimmed_id.to_string(),
                                model_path: model_path.clone(),
                                provider: ActiveExecutionProvider::DirectMl,
                                profile,
                            });
                            log_directml_fallback(
                                trimmed_id,
                                "runtime",
                                adapter_name.as_deref(),
                                device_id,
                                &reason,
                            );
                            Some(reason)
                        }
                    }
                };

                let output = self.execute_on_provider(
                    ProviderExecRequest {
                        model_id: trimmed_id,
                        model_path: &model_path,
                        provider: ActiveExecutionProvider::Cpu,
                        profile,
                        config: &effective_config,
                    },
                    lease,
                    &mut run_fn,
                )?;

                log_inference_execution(
                    trimmed_id,
                    requested_provider,
                    ActiveExecutionProvider::Cpu,
                    None,
                    None,
                    fallback_reason.as_deref(),
                );
                Ok(InferenceOutcome {
                    output,
                    requested_provider,
                    active_provider: ActiveExecutionProvider::Cpu,
                    adapter_name: None,
                    device_id: None,
                    fallback_to_cpu: true,
                    fallback_reason,
                })
            }
        }
    }

    /// Unloads all idle cached sessions whose elapsed idle time is at least the active profile's
    /// idle timeout. Returns the number of evicted sessions.
    pub fn unload_idle_sessions(&self) -> usize {
        self.unload_idle_sessions_at(Instant::now())
    }

    /// Unloads idle cached sessions relative to `now` (deterministic helper for tests/reaper).
    pub fn unload_idle_sessions_at(&self, now: Instant) -> usize {
        let (_, effective_config) = self.effective_profile_config();
        let timeout = effective_config.idle_timeout;
        let evicted = {
            let mut state = self
                .inner
                .cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let before = state.entries.len();
            state.entries.retain(|_, entry| {
                entry.active_uses > 0 || now.saturating_duration_since(entry.last_used) < timeout
            });
            before.saturating_sub(state.entries.len())
        };

        if evicted > 0 {
            log_backend(
                LogLevel::Info,
                "services::ort_runtime",
                None,
                &format!(
                    "Unloaded {evicted} idle ONNX session(s) after {}s timeout",
                    timeout.as_secs()
                ),
            );
        }

        evicted
    }

    /// Evicts any idle cached sessions belonging to `model_id` (leaves actively leased sessions
    /// untouched). Returns the number of unloaded sessions.
    pub fn unload_model(&self, model_id: &str) -> usize {
        let trimmed = model_id.trim();
        let mut state = self
            .inner
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let before = state.entries.len();
        state
            .entries
            .retain(|key, entry| key.model_id != trimmed || entry.active_uses > 0);
        before.saturating_sub(state.entries.len())
    }

    /// Evicts all idle cached ONNX sessions (e.g., before loading a GGUF VLM on 8 GB laptops or
    /// migrating `model_storage_dir`). Active in-flight sessions are preserved.
    pub fn unload_all(&self) -> usize {
        let evicted = {
            let mut state = self
                .inner
                .cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let before = state.entries.len();
            state.entries.retain(|_, entry| entry.active_uses > 0);
            before.saturating_sub(state.entries.len())
        };

        if evicted > 0 {
            log_backend(
                LogLevel::Info,
                "services::ort_runtime",
                None,
                &format!("Unloaded {evicted} cached ONNX session(s)"),
            );
        }

        evicted
    }

    /// Returns the number of sessions currently resident in the cache.
    pub fn cached_session_count(&self) -> usize {
        let state = self
            .inner
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.entries.len()
    }

    /// Returns a snapshot of all currently cached sessions for diagnostics and testing.
    pub fn cached_sessions(&self) -> Vec<CachedSessionInfo> {
        let now = Instant::now();
        let state = self
            .inner
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state
            .entries
            .iter()
            .map(|(key, entry)| CachedSessionInfo {
                model_id: key.model_id.clone(),
                model_path: key.model_path.clone(),
                provider: key.provider,
                profile: key.profile,
                active_uses: entry.active_uses,
                idle_for: now.saturating_duration_since(entry.last_used),
            })
            .collect()
    }

    /// Runs the periodic idle-session reaper loop until `cancel` is triggered.
    pub async fn run_idle_reaper(&self, sweep_interval: Duration, cancel: CancellationToken) {
        let interval = sweep_interval.max(Duration::from_millis(10));
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // Skip immediate first tick at t=0.
        ticker.tick().await;

        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                _ = ticker.tick() => {
                    self.unload_idle_sessions();
                }
            }
        }
    }

    /// Spawns a periodic background Tokio task that reaps idle ONNX sessions until `cancel` fires.
    pub fn spawn_idle_reaper(
        &self,
        sweep_interval: Duration,
        cancel: CancellationToken,
    ) -> JoinHandle<()> {
        let runtime = self.clone();
        tokio::spawn(async move {
            runtime.run_idle_reaper(sweep_interval, cancel).await;
        })
    }

    fn execute_on_provider<T, R>(
        &self,
        req: ProviderExecRequest<'_>,
        lease: ModelLease,
        run_fn: &mut R,
    ) -> Result<T, AppError>
    where
        R: FnMut(&mut F::Session) -> Result<T, OrtInferenceError>,
    {
        match self.execute_on_provider_raw(req, lease, run_fn) {
            Ok(value) => Ok(value),
            Err(ProviderExecutionError::App(err)) => Err(err),
            Err(ProviderExecutionError::Init(reason))
            | Err(ProviderExecutionError::Runtime(reason)) => match req.provider {
                ActiveExecutionProvider::DirectMl => Err(AppError::ErrGpuExecution(reason)),
                ActiveExecutionProvider::Cpu if is_model_input_error(&reason) => {
                    Err(AppError::ErrValidation(format!(
                        "ONNX model '{}' rejected input tensor shape/type: {reason}",
                        req.model_id
                    )))
                }
                ActiveExecutionProvider::Cpu if is_model_graph_error(&reason) => {
                    log_model_graph_error(req.model_id, ActiveExecutionProvider::Cpu, &reason);
                    Err(AppError::ErrValidation(format!(
                        "ONNX model '{}' is incompatible with ONNX Runtime: {reason}",
                        req.model_id
                    )))
                }
                ActiveExecutionProvider::Cpu => Err(AppError::ErrImageDecode(format!(
                    "CPU ONNX inference failed for '{}': {reason}",
                    req.model_id
                ))),
            },
        }
    }

    fn execute_on_provider_raw<T, R>(
        &self,
        req: ProviderExecRequest<'_>,
        lease: ModelLease,
        run_fn: &mut R,
    ) -> Result<T, ProviderExecutionError>
    where
        R: FnMut(&mut F::Session) -> Result<T, OrtInferenceError>,
    {
        let checkout = self
            .checkout_session(
                req.model_id,
                req.model_path,
                req.provider,
                req.profile,
                req.config,
                lease,
            )
            .map_err(ProviderExecutionError::Init)?;

        let mut session_guard = checkout.session.lock().map_err(|_| {
            ProviderExecutionError::Runtime(format!(
                "ONNX session mutex poisoned for model '{}' ({})",
                req.model_id,
                req.provider.as_str()
            ))
        })?;

        match run_fn(&mut session_guard) {
            Ok(output) => Ok(output),
            Err(OrtInferenceError::Execution(reason)) => {
                Err(ProviderExecutionError::Runtime(reason))
            }
            Err(OrtInferenceError::App(err)) => Err(ProviderExecutionError::App(err)),
        }
    }

    fn checkout_session(
        &self,
        model_id: &str,
        model_path: &Path,
        provider: ActiveExecutionProvider,
        profile: PerformanceProfile,
        effective_config: &OrtRuntimeConfig,
        lease: ModelLease,
    ) -> Result<SessionCheckout<F::Session>, String> {
        let key = SessionCacheKey {
            model_id: model_id.to_string(),
            model_path: model_path.to_path_buf(),
            provider,
            profile,
        };

        // Fast path: reuse warm session if already cached.
        {
            let mut state = self
                .inner
                .cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(entry) = state.entries.get_mut(&key) {
                entry.active_uses += 1;
                entry.last_used = Instant::now();
                entry.lru_tick = self.next_lru_tick();
                return Ok(SessionCheckout {
                    key,
                    session: Arc::clone(&entry.session),
                    cache: Arc::clone(&self.inner.cache),
                    _lease: lease,
                });
            }
        }

        // Slow path: initialize outside cache lock so other models are never blocked.
        let created = self
            .inner
            .factory
            .create_session(model_path, provider, effective_config)?;
        let created_arc = Arc::new(Mutex::new(created));

        let session_arc = {
            let mut state = self
                .inner
                .cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());

            // Evict any expired idle entries opportunistically before inserting.
            let now = Instant::now();
            let timeout = effective_config.idle_timeout;
            state.entries.retain(|_, entry| {
                entry.active_uses > 0 || now.saturating_duration_since(entry.last_used) < timeout
            });

            if let Some(existing) = state.entries.get_mut(&key) {
                existing.active_uses += 1;
                existing.last_used = now;
                existing.lru_tick = self.next_lru_tick();
                Arc::clone(&existing.session)
            } else {
                let tick = self.next_lru_tick();
                state.entries.insert(
                    key.clone(),
                    CachedSessionEntry {
                        session: Arc::clone(&created_arc),
                        active_uses: 1,
                        last_used: now,
                        lru_tick: tick,
                    },
                );
                self.evict_lru_idle_entries(&mut state, effective_config.max_cached_sessions);
                created_arc
            }
        };

        Ok(SessionCheckout {
            key,
            session: session_arc,
            cache: Arc::clone(&self.inner.cache),
            _lease: lease,
        })
    }

    fn invalidate_entry(&self, key: &SessionCacheKey) {
        let mut state = self
            .inner
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.entries.remove(key);
    }

    fn evict_lru_idle_entries(&self, state: &mut SessionCacheState<F::Session>, limit: usize) {
        while state.entries.len() > limit {
            let lru_idle_key = state
                .entries
                .iter()
                .filter(|(_, entry)| entry.active_uses == 0)
                .min_by_key(|(_, entry)| entry.lru_tick)
                .map(|(key, _)| key.clone());

            match lru_idle_key {
                Some(key) => {
                    state.entries.remove(&key);
                }
                None => break,
            }
        }
    }

    fn next_lru_tick(&self) -> u64 {
        self.inner.lru_clock.fetch_add(1, Ordering::Relaxed)
    }
}

#[derive(Clone, Copy)]
struct ProviderExecRequest<'a> {
    model_id: &'a str,
    model_path: &'a Path,
    provider: ActiveExecutionProvider,
    profile: PerformanceProfile,
    config: &'a OrtRuntimeConfig,
}

enum ProviderExecutionError {
    Init(String),
    Runtime(String),
    App(AppError),
}

fn validate_onnx_extension(path: &Path) -> Result<(), AppError> {
    let is_onnx = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"));
    if !is_onnx {
        return Err(AppError::ErrValidation(format!(
            "Model file '{}' is not an .onnx model",
            path.display()
        )));
    }
    Ok(())
}

fn is_model_input_error(reason: &str) -> bool {
    let lower = reason.to_ascii_lowercase();
    lower.contains("got invalid dimensions")
        || lower.contains("invalid dimensions")
        || lower.contains("unexpected input data type")
        || lower.contains("invalid rank for input")
        || lower.contains("invalid feed input name")
        || lower.contains("missing input")
}

/// Detects provider-independent ONNX model graph/schema failures at load time so broken exports
/// (e.g. Opset 18 DFT shape-inference errors) fail with `ErrValidation` instead of misleading
/// `ErrGpuExecution` or `ErrImageDecode` errors or tripping DirectML fallback state.
fn is_model_graph_error(reason: &str) -> bool {
    let lower = reason.to_ascii_lowercase();
    lower.contains("shapeinferenceerror")
        || lower.contains("typeinferenceerror")
        || lower.contains("invalidgraph")
        || lower.contains("one-sided dft requires real input")
        || lower.contains("unsupported model ir version")
        || lower.contains("no opset import")
        || lower.contains("unknown domain")
        || lower.contains("failed to load model")
}

fn log_model_graph_error(model_id: &str, provider: ActiveExecutionProvider, reason: &str) {
    log_backend(
        LogLevel::Error,
        "services::ort_runtime",
        None,
        &format!(
            "Incompatible ONNX model graph for '{model_id}' ({}); re-download or replace the model file: {reason}",
            provider.as_str()
        ),
    );
}

fn format_directml_error(
    adapter_name: Option<&str>,
    device_id: Option<i32>,
    reason: &str,
) -> AppError {
    let target = match (adapter_name, device_id) {
        (Some(name), Some(id)) => format!("{name} (device_id={id})"),
        (Some(name), None) => name.to_string(),
        (None, Some(id)) => format!("device_id={id}"),
        (None, None) => "default DirectML adapter".to_string(),
    };
    AppError::ErrGpuExecution(format!("DirectML failed on {target}: {reason}"))
}

fn log_directml_fallback(
    model_id: &str,
    stage: &str,
    adapter_name: Option<&str>,
    device_id: Option<i32>,
    reason: &str,
) {
    let adapter = adapter_name.unwrap_or("unknown");
    let dev = device_id.map_or_else(|| "none".to_string(), |id| id.to_string());
    log_backend(
        LogLevel::Warn,
        "services::ort_runtime",
        None,
        &format!(
            "DirectML {stage} failed for model '{model_id}' (adapter='{adapter}', device_id={dev}), falling back to CPU execution provider: {reason}"
        ),
    );
}

fn log_directml_failure(
    model_id: &str,
    stage: &str,
    adapter_name: Option<&str>,
    device_id: Option<i32>,
    reason: &str,
) {
    let adapter = adapter_name.unwrap_or("unknown");
    let dev = device_id.map_or_else(|| "none".to_string(), |id| id.to_string());
    log_backend(
        LogLevel::Error,
        "services::ort_runtime",
        None,
        &format!(
            "Explicit DirectML {stage} failed for model '{model_id}' (adapter='{adapter}', device_id={dev}): {reason}"
        ),
    );
}

fn log_inference_execution(
    model_id: &str,
    requested: ExecutionProvider,
    active: ActiveExecutionProvider,
    adapter_name: Option<&str>,
    device_id: Option<i32>,
    fallback_reason: Option<&str>,
) {
    let req_str = match requested {
        ExecutionProvider::Auto => "auto",
        ExecutionProvider::DirectMl => "direct_ml",
        ExecutionProvider::Cpu => "cpu",
    };
    let adapter = adapter_name.unwrap_or("none");
    let dev = device_id.map_or_else(|| "none".to_string(), |id| id.to_string());
    let fallback = fallback_reason.unwrap_or("none");
    log_backend(
        LogLevel::Info,
        "services::ort_runtime",
        None,
        &format!(
            "ONNX inference completed: model='{model_id}' requested_ep={req_str} active_ep={} adapter='{adapter}' device_id={dev} fallback_reason={fallback}",
            active.as_str()
        ),
    );
}
