use crate::model::error::AppError;
use crate::model::settings::{AppSettings, PartialAppSettings};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use uuid::Uuid;

/// Default filename used inside Tauri's `app_config_dir`.
pub const SETTINGS_FILENAME: &str = "settings.json";

/// Thread-safe, atomically persisted configuration store for `$APPCONFIG/settings.json`.
pub struct ConfigStore {
    path: PathBuf,
    settings: Mutex<AppSettings>,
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
                    path,
                    settings: Mutex::new(parsed),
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
            path,
            settings: Mutex::new(AppSettings::default()),
        }
    }

    /// Returns the filesystem path of the persisted `settings.json` file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns a snapshot of the current application settings.
    pub fn get(&self) -> Result<AppSettings, AppError> {
        let guard = self.settings.lock().map_err(|_| {
            AppError::ErrOutputNotWritable("Settings store lock was poisoned".to_string())
        })?;
        Ok(guard.clone())
    }

    /// Applies `patch`, validates the resulting settings, persists them atomically to disk,
    /// and updates the in-memory snapshot only after the atomic rename succeeds.
    pub fn update(&self, patch: PartialAppSettings) -> Result<AppSettings, AppError> {
        let mut guard = self.settings.lock().map_err(|_| {
            AppError::ErrOutputNotWritable("Settings store lock was poisoned".to_string())
        })?;

        let next = guard.apply_patch(patch)?;
        write_json_atomically(&self.path, &next)?;
        *guard = next.clone();
        Ok(next)
    }
}

/// Serializes `settings` as pretty JSON and writes it atomically using a sibling `.tmp` file
/// followed by `sync_all` and `fs::rename`.
fn write_json_atomically(target: &Path, settings: &AppSettings) -> Result<(), AppError> {
    let parent = target.parent().ok_or_else(|| {
        AppError::ErrOutputNotWritable("Settings path has no parent directory".to_string())
    })?;

    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).map_err(|err| {
            AppError::ErrOutputNotWritable(format!("Failed to create settings directory: {err}"))
        })?;
    }

    let bytes = serde_json::to_vec_pretty(settings).map_err(|err| {
        AppError::ErrValidation(format!("Failed to serialize settings JSON: {err}"))
    })?;

    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(SETTINGS_FILENAME);
    let tmp_path = parent.join(format!("{file_name}.{}.tmp", Uuid::new_v4()));

    let write_result = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(&bytes)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::ErrOutputNotWritable(format!(
            "Failed to write temporary settings file: {err}"
        )));
    }

    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::ErrOutputNotWritable(format!(
            "Failed to atomically commit settings file: {err}"
        )));
    }

    Ok(())
}
