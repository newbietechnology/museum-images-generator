use crate::model::error::AppError;
use crate::model::runtime::{
    RuntimeChannel, RuntimeCompatibility, RuntimeFormat, RuntimePackInfo, RuntimeUpdateInfo,
};
use crate::model::settings::{AppSettings, PartialAppSettings};
use crate::services::config_store::ConfigStore;
use crate::services::runtime_manager::{
    PUBLIC_RUNTIME_MANIFEST_URL, RuntimeManager, evaluate_runtime_compatibility,
};
use tauri::State;

/// Lists runtime extension packs for `channel` (defaulting to the persisted
/// `settings.runtime_update_channel`), enriched with hardware compatibility,
/// install state, and active-runtime flag.
#[tauri::command]
pub fn list_runtimes(
    manager: State<'_, RuntimeManager>,
    store: State<'_, ConfigStore>,
    channel: Option<RuntimeChannel>,
) -> Result<Vec<RuntimePackInfo>, AppError> {
    let settings = store
        .get()
        .map_err(|err| err.logged("commands::runtimes::list_runtimes"))?;
    let target_channel = channel.unwrap_or(settings.runtime_update_channel);
    let active_id = settings
        .active_runtimes
        .get(RuntimeFormat::Gguf.as_str())
        .map(String::as_str);

    manager
        .list_runtimes(Some(target_channel), active_id)
        .map_err(|err| err.logged("commands::runtimes::list_runtimes"))
}

/// Downloads, SHA-256 verifies, extracts, and installs a runtime extension pack,
/// emitting `runtime://download-progress` events throughout the lifecycle.
#[tauri::command]
pub async fn install_runtime(
    manager: State<'_, RuntimeManager>,
    store: State<'_, ConfigStore>,
    runtime_id: String,
    channel: Option<RuntimeChannel>,
) -> Result<RuntimePackInfo, AppError> {
    let settings = store
        .get()
        .map_err(|err| err.logged("commands::runtimes::install_runtime"))?;
    let target_channel = channel.unwrap_or(settings.runtime_update_channel);

    let mut pack = manager
        .install_runtime(&runtime_id, Some(target_channel))
        .await
        .map_err(|err| err.logged("commands::runtimes::install_runtime"))?;

    pack.is_active = settings
        .active_runtimes
        .get(pack.format.as_str())
        .is_some_and(|active| active == &pack.id);
    Ok(pack)
}

/// Sets the active installed runtime pack for `runtime_format` (e.g. `"gguf"`)
/// and persists it atomically in `$APPCONFIG/settings.json`.
#[tauri::command]
pub fn set_active_runtime(
    manager: State<'_, RuntimeManager>,
    store: State<'_, ConfigStore>,
    runtime_format: String,
    runtime_id: String,
) -> Result<AppSettings, AppError> {
    set_active_runtime_in_store(&manager, &store, &runtime_format, &runtime_id)
        .map_err(|err| err.logged("commands::runtimes::set_active_runtime"))
}

/// Checks available runtime pack updates for `channel` (`Stable` / `Beta`) against the
/// public runtime manifest and returns version/compatibility deltas.
#[tauri::command]
pub async fn check_runtime_updates(
    manager: State<'_, RuntimeManager>,
    channel: RuntimeChannel,
) -> Result<Vec<RuntimeUpdateInfo>, AppError> {
    manager
        .check_updates(channel, Some(PUBLIC_RUNTIME_MANIFEST_URL))
        .await
        .map_err(|err| err.logged("commands::runtimes::check_runtime_updates"))
}

/// Validates and persists the active runtime pack selection for `runtime_format` in `ConfigStore`.
pub fn set_active_runtime_in_store(
    manager: &RuntimeManager,
    store: &ConfigStore,
    runtime_format: &str,
    runtime_id: &str,
) -> Result<AppSettings, AppError> {
    let format = match runtime_format.trim().to_ascii_lowercase().as_str() {
        "gguf" => RuntimeFormat::Gguf,
        other => {
            return Err(AppError::ErrValidation(format!(
                "Unsupported runtime format '{other}'"
            )));
        }
    };

    let trimmed_id = runtime_id.trim();
    if trimmed_id.is_empty() {
        return Err(AppError::ErrValidation(
            "runtime_id must not be empty".to_string(),
        ));
    }

    let resolved = manager.load_effective_manifest()?;
    let matching_entries: Vec<_> = resolved
        .manifest
        .runtimes
        .iter()
        .filter(|entry| entry.id == trimmed_id && entry.format == format)
        .collect();
    if matching_entries.is_empty() {
        return Err(AppError::ErrValidation(format!(
            "Unknown runtime '{trimmed_id}' for format '{}'",
            format.as_str()
        )));
    }

    let installed = manager.get_installed_runtime(trimmed_id)?;
    let Some(record) = installed else {
        return Err(AppError::ErrModelMissing(trimmed_id.to_string()));
    };

    let entry = matching_entries
        .iter()
        .find(|candidate| candidate.channel == record.channel)
        .copied()
        .unwrap_or(matching_entries[0]);

    let survey = manager.hardware_survey();
    let (compatibility, reason) = evaluate_runtime_compatibility(entry, &survey);
    if compatibility != RuntimeCompatibility::Compatible {
        return Err(AppError::ErrValidation(reason.unwrap_or_else(|| {
            format!("Runtime '{trimmed_id}' is not compatible with this host")
        })));
    }

    let mut active_runtimes = store.get()?.active_runtimes;
    active_runtimes.insert(format.as_str().to_string(), trimmed_id.to_string());

    store.update(PartialAppSettings {
        active_runtimes: Some(active_runtimes),
        ..Default::default()
    })
}
