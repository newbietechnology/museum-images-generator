use crate::model::error::AppError;
use crate::model::image::ImageInfo;
use crate::services::image_ops::PreviewCache;
use std::path::PathBuf;
use tauri::State;

/// Inspects an image file on a blocking worker thread and returns its metadata
/// alongside a downscaled cached preview path under `$APPCACHE/previews/`.
#[tauri::command]
pub async fn get_image_info(
    cache: State<'_, PreviewCache>,
    path: String,
) -> Result<ImageInfo, AppError> {
    let preview_cache = cache.inner().clone();
    let path_buf = PathBuf::from(path);

    tokio::task::spawn_blocking(move || preview_cache.get_image_info(&path_buf))
        .await
        .map_err(|err| AppError::ErrImageDecode(format!("Image inspection task failed: {err}")))
        .and_then(|res| res)
        .map_err(|err| err.logged("commands::image_ops::get_image_info"))
}
