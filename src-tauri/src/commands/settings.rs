use crate::model::error::AppError;
use crate::model::settings::{AppSettings, PartialAppSettings};
use crate::services::config_store::ConfigStore;
use crate::services::file_ops::AppCacheDir;
use tauri::State;

/// Returns the current application settings from `$APPCONFIG/settings.json`.
#[tauri::command]
pub fn get_settings(store: State<'_, ConfigStore>) -> Result<AppSettings, AppError> {
    store
        .get()
        .map_err(|err| err.logged("commands::settings::get_settings"))
}

/// Applies a partial settings patch, validates it, and persists it atomically.
#[tauri::command]
pub fn update_settings(
    store: State<'_, ConfigStore>,
    patch: PartialAppSettings,
) -> Result<AppSettings, AppError> {
    store
        .update(patch)
        .map_err(|err| err.logged("commands::settings::update_settings"))
}

/// Clears all temporary/cached files under `$APPCACHE` on a blocking worker thread
/// and returns the total number of bytes freed.
#[tauri::command]
pub async fn clear_cache(cache_dir: State<'_, AppCacheDir>) -> Result<u64, AppError> {
    let cache = cache_dir.inner().clone();

    tokio::task::spawn_blocking(move || cache.clear())
        .await
        .map_err(|err| AppError::ErrOutputNotWritable(format!("Cache cleanup task failed: {err}")))
        .and_then(|res| res)
        .map_err(|err| err.logged("commands::settings::clear_cache"))
}
