use crate::model::error::AppError;
use crate::model::provider::ExecutionProvider;
use crate::model::runtime::RuntimeChannel;
use crate::utils::concurrency::is_valid_concurrent_jobs;
pub use crate::utils::concurrency::{MAX_CONCURRENT_JOBS, MIN_CONCURRENT_JOBS};
use crate::utils::path::{MAX_FILENAME_SUFFIX_LEN, is_invalid_filename_char};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// Default value for `AppSettings::max_concurrent_jobs`.
pub const DEFAULT_MAX_CONCURRENT_JOBS: u8 = 2;

/// Default filename suffix appended to processed outputs.
pub const DEFAULT_FILENAME_SUFFIX: &str = "_processed";

/// Supported UI theme modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Light,
    Dark,
    #[default]
    System,
}

/// Supported UI locales (`en` and `id` for v1.0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Locale {
    #[default]
    En,
    Id,
}

/// Supported UI font-size scale presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontSize {
    Sm,
    #[default]
    Md,
    Lg,
}

/// Output filename collision handling policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    /// Automatically append ` (1)`, ` (2)`, etc. (default; never silently overwrites).
    #[default]
    AutoRename,
    /// Overwrite existing destination file (never the original source image).
    Overwrite,
    /// Skip writing when destination file already exists.
    Skip,
}

/// Resource-tuning profile controlling local AI threading, session caching, idle unload, and tile budgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceProfile {
    /// Minimize RAM/VRAM and CPU usage (`Hemat`).
    Eco,
    /// Balanced throughput and multitasking (`Seimbang`, default).
    #[default]
    Balanced,
    /// Maximize throughput and quality within safe OOM guards (`Ultra Tinggi`).
    Ultra,
}

/// Effective runtime resource budgets derived from a [`PerformanceProfile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerformanceBudget {
    pub max_cached_sessions: usize,
    pub idle_timeout_secs: u64,
    pub max_cpu_threads: usize,
    pub upscale_gpu_tile_size: u32,
    pub upscale_cpu_tile_size: u32,
    pub max_concurrent_jobs_cap: u8,
}

impl PerformanceProfile {
    /// Computes concrete session cache, idle timeout, CPU thread, tile, and concurrency budgets.
    pub fn budget(self, logical_cores: usize) -> PerformanceBudget {
        let cores = logical_cores.max(1);
        match self {
            Self::Eco => PerformanceBudget {
                max_cached_sessions: 1,
                idle_timeout_secs: 30,
                max_cpu_threads: (cores / 2).clamp(1, 2),
                upscale_gpu_tile_size: 256,
                upscale_cpu_tile_size: 128,
                max_concurrent_jobs_cap: 1,
            },
            Self::Balanced => PerformanceBudget {
                max_cached_sessions: 2,
                idle_timeout_secs: 120,
                max_cpu_threads: ((cores * 3) / 4).max(1).min(cores).min(6),
                upscale_gpu_tile_size: 512,
                upscale_cpu_tile_size: 256,
                max_concurrent_jobs_cap: 2,
            },
            Self::Ultra => PerformanceBudget {
                max_cached_sessions: 3,
                idle_timeout_secs: 300,
                max_cpu_threads: cores.clamp(1, 16),
                upscale_gpu_tile_size: 768,
                upscale_cpu_tile_size: 384,
                max_concurrent_jobs_cap: MAX_CONCURRENT_JOBS,
            },
        }
    }

    /// Computes effective concurrent worker count bounded by both user setting and profile cap.
    pub fn effective_concurrent_jobs(self, configured: u8) -> usize {
        let cap = self.budget(1).max_concurrent_jobs_cap;
        usize::from(configured.min(cap).max(MIN_CONCURRENT_JOBS))
    }
}

/// Output directory, naming, and collision preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    /// Optional default output directory. When `None`, tools default to the source image directory.
    pub default_output_dir: Option<String>,
    /// Default filename suffix appended before the file extension.
    pub filename_suffix: String,
    /// Policy applied when a target output file already exists.
    pub conflict_policy: ConflictPolicy,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            default_output_dir: None,
            filename_suffix: DEFAULT_FILENAME_SUFFIX.to_string(),
            conflict_policy: ConflictPolicy::default(),
        }
    }
}

/// Persisted application settings stored in `$APPCONFIG/settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub locale: Locale,
    pub font_size: FontSize,
    pub execution_provider: ExecutionProvider,
    pub performance_profile: PerformanceProfile,
    /// Canonical base directory used for storing and loading downloaded AI models.
    pub model_storage_dir: Option<String>,
    /// Active default model ID overrides keyed by feature slot (`remove_bg`, `upscale`, etc.).
    pub default_models: BTreeMap<String, String>,
    /// Active runtime pack IDs keyed by model format (e.g., `"gguf"` → `"llama-cpp-rocm-win-x64"`).
    pub active_runtimes: BTreeMap<String, String>,
    /// Update channel used when listing or checking downloadable runtime packs (`Stable` / `Beta`).
    pub runtime_update_channel: RuntimeChannel,
    /// Whether selected runtime extension packs should check/apply updates automatically.
    pub runtime_auto_update: bool,
    pub output: OutputConfig,
    pub max_concurrent_jobs: u8,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::default(),
            locale: Locale::default(),
            font_size: FontSize::default(),
            execution_provider: ExecutionProvider::default(),
            performance_profile: PerformanceProfile::default(),
            model_storage_dir: None,
            default_models: BTreeMap::new(),
            active_runtimes: BTreeMap::new(),
            runtime_update_channel: RuntimeChannel::default(),
            runtime_auto_update: true,
            output: OutputConfig::default(),
            max_concurrent_jobs: DEFAULT_MAX_CONCURRENT_JOBS,
        }
    }
}

/// Partial patch payload for `OutputConfig` in `update_settings`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PartialOutputConfig {
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub default_output_dir: Option<Option<String>>,
    pub filename_suffix: Option<String>,
    pub conflict_policy: Option<ConflictPolicy>,
}

/// Partial patch payload accepted by `update_settings`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PartialAppSettings {
    pub theme: Option<ThemeMode>,
    pub locale: Option<Locale>,
    pub font_size: Option<FontSize>,
    pub execution_provider: Option<ExecutionProvider>,
    pub performance_profile: Option<PerformanceProfile>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub model_storage_dir: Option<Option<String>>,
    pub default_models: Option<BTreeMap<String, String>>,
    pub active_runtimes: Option<BTreeMap<String, String>>,
    pub runtime_update_channel: Option<RuntimeChannel>,
    pub runtime_auto_update: Option<bool>,
    pub output: Option<PartialOutputConfig>,
    pub max_concurrent_jobs: Option<u8>,
}

impl AppSettings {
    /// Applies a partial settings patch onto a cloned copy and validates the resulting config.
    pub fn apply_patch(&self, patch: PartialAppSettings) -> Result<Self, AppError> {
        let mut next = self.clone();

        if let Some(theme) = patch.theme {
            next.theme = theme;
        }
        if let Some(locale) = patch.locale {
            next.locale = locale;
        }
        if let Some(font_size) = patch.font_size {
            next.font_size = font_size;
        }
        if let Some(execution_provider) = patch.execution_provider {
            next.execution_provider = execution_provider;
        }
        if let Some(performance_profile) = patch.performance_profile {
            next.performance_profile = performance_profile;
        }
        if let Some(model_storage_dir) = patch.model_storage_dir {
            next.model_storage_dir = model_storage_dir.map(|p| p.trim().to_string());
        }
        if let Some(default_models) = patch.default_models {
            next.default_models = default_models
                .into_iter()
                .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                .collect();
        }
        if let Some(active_runtimes) = patch.active_runtimes {
            next.active_runtimes = active_runtimes
                .into_iter()
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
                .collect();
        }
        if let Some(runtime_update_channel) = patch.runtime_update_channel {
            next.runtime_update_channel = runtime_update_channel;
        }
        if let Some(runtime_auto_update) = patch.runtime_auto_update {
            next.runtime_auto_update = runtime_auto_update;
        }
        if let Some(output_patch) = patch.output {
            if let Some(default_output_dir) = output_patch.default_output_dir {
                next.output.default_output_dir = default_output_dir.map(|p| p.trim().to_string());
            }
            if let Some(filename_suffix) = output_patch.filename_suffix {
                next.output.filename_suffix = filename_suffix;
            }
            if let Some(conflict_policy) = output_patch.conflict_policy {
                next.output.conflict_policy = conflict_policy;
            }
        }
        if let Some(max_concurrent_jobs) = patch.max_concurrent_jobs {
            next.max_concurrent_jobs = max_concurrent_jobs;
        }

        next.validate()?;
        Ok(next)
    }

    /// Validates all fields against domain invariants.
    pub fn validate(&self) -> Result<(), AppError> {
        if !is_valid_concurrent_jobs(self.max_concurrent_jobs) {
            return Err(AppError::ErrValidation(format!(
                "max_concurrent_jobs must be between {MIN_CONCURRENT_JOBS} and {MAX_CONCURRENT_JOBS}, got {}",
                self.max_concurrent_jobs
            )));
        }

        validate_optional_dir("model_storage_dir", self.model_storage_dir.as_deref())?;
        validate_string_map("default_models", &self.default_models)?;
        validate_string_map("active_runtimes", &self.active_runtimes)?;
        validate_optional_dir(
            "output.default_output_dir",
            self.output.default_output_dir.as_deref(),
        )?;
        validate_filename_suffix(&self.output.filename_suffix)?;

        Ok(())
    }
}

fn validate_string_map(field: &str, map: &BTreeMap<String, String>) -> Result<(), AppError> {
    for (key, value) in map {
        if key.trim().is_empty() || key.contains('\0') {
            return Err(AppError::ErrValidation(format!(
                "{field} key must not be empty"
            )));
        }
        if value.trim().is_empty() || value.contains('\0') {
            return Err(AppError::ErrValidation(format!(
                "{field} value for '{key}' must not be empty"
            )));
        }
    }
    Ok(())
}

fn validate_optional_dir(field: &str, value: Option<&str>) -> Result<(), AppError> {
    if let Some(dir) = value {
        if dir.trim().is_empty() {
            return Err(AppError::ErrValidation(format!(
                "{field} must not be empty when specified (use null to clear)"
            )));
        }
        if dir.contains('\0') {
            return Err(AppError::ErrValidation(format!(
                "{field} contains an invalid null byte"
            )));
        }
    }
    Ok(())
}

fn validate_filename_suffix(suffix: &str) -> Result<(), AppError> {
    if suffix.len() > MAX_FILENAME_SUFFIX_LEN {
        return Err(AppError::ErrValidation(format!(
            "output.filename_suffix must be at most {MAX_FILENAME_SUFFIX_LEN} characters"
        )));
    }
    if suffix.chars().any(is_invalid_filename_char) {
        return Err(AppError::ErrValidation(
            "output.filename_suffix contains invalid filename or path characters".to_string(),
        ));
    }
    Ok(())
}

/// Distinguishes omitted JSON keys (`None`) from explicit `null` (`Some(None)`)
/// and explicit values (`Some(Some(T))`).
fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}
