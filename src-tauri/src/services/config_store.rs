use crate::model::error::AppError;
use crate::model::settings::{AppSettings, PartialAppSettings};
use crate::services::file_ops::write_bytes_atomically;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Default filename used inside Tauri's `app_config_dir`.
pub const SETTINGS_FILENAME: &str = "settings.json";

struct ConfigStoreInner {
    path: PathBuf,
    settings: Mutex<AppSettings>,
}

/// Thread-safe, atomically persisted configuration store for `$APPCONFIG/settings.json`.
#[derive(Clone)]
pub struct ConfigStore {
    inner: Arc<ConfigStoreInner>,
}

impl ConfigStore {
    /// Loads settings from `path`, or initializes defaults if the file does not exist yet.
    ///
    /// Returns a typed `AppError` if the file exists but cannot be read, parsed, or validated.
    pub fn load_or_default(path: PathBuf) -> Result<Self, AppError> {
        match fs::read_to_string(&path) {
            Ok(raw) => {
                let parsed: AppSettings = serde_json::from_str(&raw).map_err(|err| {
                    AppError::ErrValidation(format!("Invalid settings JSON: {err}"))
                })?;
                parsed.validate()?;
                Ok(Self {
                    inner: Arc::new(ConfigStoreInner {
                        path,
                        settings: Mutex::new(parsed),
                    }),
                })
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(Self::with_defaults(path)),
            Err(err) => Err(AppError::ErrOutputNotWritable(format!(
                "Failed to read settings file: {err}"
            ))),
        }
    }

    /// Creates a store initialized with default settings bound to `path` without touching disk.
    pub fn with_defaults(path: PathBuf) -> Self {
        Self {
            inner: Arc::new(ConfigStoreInner {
                path,
                settings: Mutex::new(AppSettings::default()),
            }),
        }
    }

    /// Returns the filesystem path of the persisted `settings.json` file.
    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    /// Returns a snapshot of the current application settings.
    pub fn get(&self) -> Result<AppSettings, AppError> {
        let guard = self.inner.settings.lock().map_err(|_| {
            AppError::ErrOutputNotWritable("Settings store lock was poisoned".to_string())
        })?;
        Ok(guard.clone())
    }

    /// Applies `patch`, validates the resulting settings, persists them atomically to disk,
    /// and updates the in-memory snapshot only after the atomic rename succeeds.
    pub fn update(&self, patch: PartialAppSettings) -> Result<AppSettings, AppError> {
        let mut guard = self.inner.settings.lock().map_err(|_| {
            AppError::ErrOutputNotWritable("Settings store lock was poisoned".to_string())
        })?;

        let next = guard.apply_patch(patch)?;
        write_json_atomically(&self.inner.path, &next)?;
        *guard = next.clone();
        Ok(next)
    }
}

/// Serializes `settings` as pretty JSON and writes it atomically via `file_ops::write_bytes_atomically`.
fn write_json_atomically(target: &Path, settings: &AppSettings) -> Result<(), AppError> {
    let mut bytes = serde_json::to_vec_pretty(settings).map_err(|err| {
        AppError::ErrValidation(format!("Failed to serialize settings JSON: {err}"))
    })?;
    bytes.push(b'\n');
    write_bytes_atomically(target, &bytes)
}
