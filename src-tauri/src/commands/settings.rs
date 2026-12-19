use crate::model::error::AppError;
use crate::model::settings::{AppSettings, PartialAppSettings};
use crate::services::config_store::ConfigStore;
use tauri::State;

/// Returns the current application settings from `$APPCONFIG/settings.json`.
#[tauri::command]
pub fn get_settings(store: State<'_, ConfigStore>) -> Result<AppSettings, AppError> {
    store.get()
}

/// Applies a partial settings patch, validates it, and persists it atomically.
#[tauri::command]
pub fn update_settings(
    store: State<'_, ConfigStore>,
    patch: PartialAppSettings,
) -> Result<AppSettings, AppError> {
    store.update(patch)
}
