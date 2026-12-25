use crate::model::error::AppError;
use crate::model::provider::ExecutionProvider;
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
    /// Canonical base directory used for storing and loading downloaded AI models.
    pub model_storage_dir: Option<String>,
    /// Active default model ID overrides keyed by feature slot (`remove_bg`, `upscale`, etc.).
    pub default_models: BTreeMap<String, String>,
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
            model_storage_dir: None,
            default_models: BTreeMap::new(),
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
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub model_storage_dir: Option<Option<String>>,
    pub default_models: Option<BTreeMap<String, String>>,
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
        if let Some(model_storage_dir) = patch.model_storage_dir {
            next.model_storage_dir = model_storage_dir.map(|p| p.trim().to_string());
        }
        if let Some(default_models) = patch.default_models {
            next.default_models = default_models
                .into_iter()
                .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                .collect();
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
        validate_default_models(&self.default_models)?;
        validate_optional_dir(
            "output.default_output_dir",
            self.output.default_output_dir.as_deref(),
        )?;
        validate_filename_suffix(&self.output.filename_suffix)?;

        Ok(())
    }
}

fn validate_default_models(map: &BTreeMap<String, String>) -> Result<(), AppError> {
    for (feature, model_id) in map {
        if feature.trim().is_empty() || feature.contains('\0') {
            return Err(AppError::ErrValidation(
                "default_models feature key must not be empty".to_string(),
            ));
        }
        if model_id.trim().is_empty() || model_id.contains('\0') {
            return Err(AppError::ErrValidation(format!(
                "default_models value for '{feature}' must not be empty"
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
