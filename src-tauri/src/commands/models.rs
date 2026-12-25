use crate::model::catalog::ModelInfo;
use crate::model::error::AppError;
use crate::services::model_manager::ModelManager;
use tauri::State;

/// Lists curated local AI models merged with installation status and active defaults.
#[tauri::command]
pub fn list_models(manager: State<'_, ModelManager>) -> Result<Vec<ModelInfo>, AppError> {
    manager
        .list_models()
        .map_err(|err| err.logged("commands::models::list_models"))
}

/// Downloads and SHA-256 verifies a model from the curated catalog into `model_storage_dir`.
#[tauri::command]
pub async fn download_model(
    manager: State<'_, ModelManager>,
    model_id: String,
) -> Result<(), AppError> {
    manager
        .download_model(&model_id)
        .await
        .map(|_| ())
        .map_err(|err| err.logged("commands::models::download_model"))
}

/// Cancels an active model download, preserving partial bytes for resume.
#[tauri::command]
pub fn cancel_model_download(
    manager: State<'_, ModelManager>,
    model_id: String,
) -> Result<bool, AppError> {
    manager
        .cancel_model_download(&model_id)
        .map_err(|err| err.logged("commands::models::cancel_model_download"))
}

/// Deletes an installed model from `model_storage_dir` unless locked by an active job or download.
#[tauri::command]
pub fn delete_model(manager: State<'_, ModelManager>, model_id: String) -> Result<(), AppError> {
    manager
        .delete_model(&model_id)
        .map_err(|err| err.logged("commands::models::delete_model"))
}

/// Persists `model_id` as the active default model for `feature` in `$APPCONFIG/settings.json`.
#[tauri::command]
pub fn set_default_model(
    manager: State<'_, ModelManager>,
    feature: String,
    model_id: String,
) -> Result<(), AppError> {
    manager
        .set_default_model(&feature, &model_id)
        .map_err(|err| err.logged("commands::models::set_default_model"))
}
