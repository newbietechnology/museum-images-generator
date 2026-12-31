use crate::features::thumbnail::dto::YtMetadata;
use crate::features::thumbnail::service::{
    ReqwestThumbnailDownloader, download_official_thumbnail, fetch_metadata,
};
use crate::model::error::AppError;
use crate::services::model_manager::download::SystemDiskSpaceChecker;
use crate::services::sidecar_yt::{
    ReqwestYtdlpReleaseClient, TauriShellSidecarRunner, update_ytdlp_binary,
};
use std::path::Path;
use tauri::{AppHandle, Manager};

/// Validates a YouTube URL and fetches video metadata (title, description, duration,
/// chapters, captions availability, and official thumbnail URLs) via the `yt-dlp` sidecar.
#[tauri::command]
pub async fn yt_fetch_metadata(app: AppHandle, url: String) -> Result<YtMetadata, AppError> {
    let app_data_dir = app.path().app_data_dir().ok();
    let runner = TauriShellSidecarRunner::new(app, app_data_dir);

    fetch_metadata(&runner, &url)
        .await
        .map_err(|err| err.logged_at("commands::thumbnail::yt_fetch_metadata", "/thumbnail"))
}

/// Downloads an official YouTube thumbnail (`maxres`, `sd`, `hq`, `mq`) without downloading
/// the video and writes it atomically into `output_dir` using `AutoRename`.
#[tauri::command]
pub async fn yt_download_official_thumbnail(
    url: String,
    quality: String,
    output_dir: String,
) -> Result<String, AppError> {
    let trimmed_dir = output_dir.trim();
    if trimmed_dir.is_empty() || trimmed_dir.contains('\0') {
        return Err(
            AppError::ErrValidation("Output directory path must not be empty".to_string())
                .logged_at(
                    "commands::thumbnail::yt_download_official_thumbnail",
                    "/thumbnail",
                ),
        );
    }

    let downloader = ReqwestThumbnailDownloader::new().map_err(|err| {
        err.logged_at(
            "commands::thumbnail::yt_download_official_thumbnail",
            "/thumbnail",
        )
    })?;

    let saved_path =
        download_official_thumbnail(&downloader, &url, &quality, Path::new(trimmed_dir))
            .await
            .map_err(|err| {
                err.logged_at(
                    "commands::thumbnail::yt_download_official_thumbnail",
                    "/thumbnail",
                )
            })?;

    Ok(saved_path.to_string_lossy().into_owned())
}

/// Downloads and verifies the latest official `yt-dlp` binary into `$APPDATA/bin/`
/// (requiring no admin elevation) and returns the verified version string (`FR-YT-08`).
#[tauri::command]
pub async fn update_ytdlp(app: AppHandle) -> Result<String, AppError> {
    let app_data_dir = app.path().app_data_dir().map_err(|err| {
        AppError::ErrOutputNotWritable(format!("Failed to resolve app data directory: {err}"))
            .logged_at("commands::thumbnail::update_ytdlp", "/settings")
    })?;
    let client = ReqwestYtdlpReleaseClient::new()
        .map_err(|err| err.logged_at("commands::thumbnail::update_ytdlp", "/settings"))?;
    let runner = TauriShellSidecarRunner::new(app, Some(app_data_dir.clone()));
    let disk_checker = SystemDiskSpaceChecker;

    update_ytdlp_binary(&app_data_dir, &client, &runner, &disk_checker)
        .await
        .map_err(|err| err.logged_at("commands::thumbnail::update_ytdlp", "/settings"))
}
