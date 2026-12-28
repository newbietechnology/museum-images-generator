use crate::model::error::AppError;
use crate::model::provider::HardwareInfo;
use crate::model::settings::{AppSettings, PartialAppSettings};
use crate::services::config_store::ConfigStore;
use crate::services::file_ops::AppCacheDir;
use crate::services::hardware::detect_hardware_info_with_provider;
use crate::services::model_manager::ModelManager;
use crate::services::ort_runtime::OrtRuntime;
use tauri::State;

/// Returns the current application settings from `$APPCONFIG/settings.json`.
#[tauri::command]
pub fn get_settings(store: State<'_, ConfigStore>) -> Result<AppSettings, AppError> {
    store
        .get()
        .map_err(|err| err.logged("commands::settings::get_settings"))
}

/// Applies a partial settings patch, validates it, migrates managed AI models if
/// `model_storage_dir` changed, and persists `$APPCONFIG/settings.json` atomically.
#[tauri::command]
pub async fn update_settings(
    manager: State<'_, ModelManager>,
    ort_runtime: State<'_, OrtRuntime>,
    patch: PartialAppSettings,
) -> Result<AppSettings, AppError> {
    let model_manager = manager.inner().clone();
    let should_reset_provider_health =
        patch.execution_provider.is_some() || patch.performance_profile.is_some();
    let should_unload_sessions = patch.model_storage_dir.is_some() || should_reset_provider_health;
    let runtime = ort_runtime.inner().clone();

    tokio::task::spawn_blocking(move || {
        if should_unload_sessions {
            runtime.unload_all();
        }
        if should_reset_provider_health {
            runtime.reset_provider_health();
        }
        model_manager.update_settings_with_migration(patch)
    })
    .await
    .map_err(|err| AppError::ErrOutputNotWritable(format!("Settings update task failed: {err}")))
    .and_then(|res| res)
    .map_err(|err| err.logged("commands::settings::update_settings"))
}

/// Probes host hardware capabilities offline (CPU SIMD, RAM/VRAM, GPU adapters,
/// DirectML readiness, and active execution provider).
#[tauri::command]
pub fn get_hardware_info(store: State<'_, ConfigStore>) -> Result<HardwareInfo, AppError> {
    let settings = store
        .get()
        .map_err(|err| err.logged("commands::settings::get_hardware_info"))?;
    Ok(detect_hardware_info_with_provider(
        settings.execution_provider,
    ))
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
