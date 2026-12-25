use crate::model::catalog::ModelInfo;
use crate::model::error::AppError;
use crate::services::model_manager::ModelManager;
use crate::services::ort_runtime::OrtRuntime;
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
pub fn delete_model(
    manager: State<'_, ModelManager>,
    ort_runtime: State<'_, OrtRuntime>,
    model_id: String,
) -> Result<(), AppError> {
    ort_runtime.unload_model(&model_id);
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

/// Validates and imports a local `.onnx` or `.gguf` model file into canonical `model_storage_dir`
/// on a blocking worker thread so large weight files never block the async runtime.
#[tauri::command]
pub async fn import_model(
    manager: State<'_, ModelManager>,
    feature: String,
    source_path: String,
) -> Result<ModelInfo, AppError> {
    let model_manager = manager.inner().clone();

    tokio::task::spawn_blocking(move || model_manager.import_model(&feature, &source_path))
        .await
        .map_err(|err| AppError::ErrOutputNotWritable(format!("Model import task failed: {err}")))
        .and_then(|res| res)
        .map_err(|err| err.logged("commands::models::import_model"))
}
