use crate::features::thumbnail::dto::{LocalVideoSession, TimelineTake, YtMetadata};
use crate::features::thumbnail::face_pipeline::ThumbnailFaceOrtSession;
use crate::features::thumbnail::service::{
    ReqwestThumbnailDownloader, YtJobDeps, YtSessionStore, capture_timeline_take,
    discard_staged_session, download_official_thumbnail, fetch_metadata,
    generate_video_titles_for_session, is_safe_session_id, is_supported_local_video_extension,
    parse_manual_takes_option, prepare_local_video, prepare_youtube_video_preview,
    remove_timeline_take, run_yt_analyze_job, validate_youtube_url,
};
use crate::features::thumbnail::yunet::YuNetFaceSession;
use crate::model::error::AppError;
use crate::model::job::{JobHandle, JobKind, JobPayload};
use crate::services::config_store::ConfigStore;
use crate::services::file_ops::AppCacheDir;
use crate::services::job_queue::{JobQueue, ProgressEmitter};
use crate::services::model_manager::ModelManager;
use crate::services::model_manager::download::{DiskSpaceChecker, SystemDiskSpaceChecker};
use crate::services::ort_runtime::{OrtRuntime, OrtSessionFactory};
use crate::services::sd_runtime::{SdProcessRunner, SdRuntime};
use crate::services::sidecar_yt::{
    ReqwestYtdlpReleaseClient, TauriShellSidecarRunner, YtSidecarRunner, update_ytdlp_binary,
};
use crate::services::vlm_runtime::{VlmProcessRunner, VlmRuntime};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio_util::sync::CancellationToken;

/// Validates a `JobKind::YtAnalyze` payload (`analyze` or `ai_edit` mode) before enqueueing.
pub fn validate_yt_analyze_payload(payload: &JobPayload) -> Result<(), AppError> {
    let mode = payload
        .options
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("analyze");

    if mode == "ai_edit" {
        let instruction = payload
            .options
            .get("instruction")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if instruction.is_empty() {
            return Err(AppError::ErrValidation(
                "Edit With AI requires a non-empty instruction".to_string(),
            ));
        }
        if !payload
            .options
            .get("blueprint")
            .is_some_and(Value::is_object)
        {
            return Err(AppError::ErrValidation(
                "Edit With AI requires a 'blueprint' object".to_string(),
            ));
        }
        if let Some(session_id) = payload
            .options
            .get("session_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && !is_safe_session_id(session_id)
        {
            return Err(AppError::ErrValidation(
                "Edit With AI session_id contains invalid path characters".to_string(),
            ));
        }
        return Ok(());
    }

    let _ = parse_manual_takes_option(&payload.options)?;

    if let Some(session_id) = payload
        .options
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !is_safe_session_id(session_id)
    {
        return Err(AppError::ErrValidation(
            "session_id contains invalid path characters".to_string(),
        ));
    }

    let local_video_path = payload
        .options
        .get("local_video_path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(local_path) = local_video_path {
        if local_path.contains('\0') {
            return Err(AppError::ErrValidation(
                "local_video_path contains an invalid null byte".to_string(),
            ));
        }
        if !is_supported_local_video_extension(Path::new(local_path)) {
            return Err(AppError::ErrValidation(
                "Unsupported local video format. Use MP4, MKV, WebM, or MOV.".to_string(),
            ));
        }
        return Ok(());
    }

    let raw_url = payload
        .options
        .get("url")
        .and_then(Value::as_str)
        .or_else(|| payload.inputs.first().map(String::as_str))
        .unwrap_or("");
    let _ = validate_youtube_url(raw_url)?;
    Ok(())
}

/// Shared managed services borrowed when enqueueing a production `JobKind::YtAnalyze` job.
pub struct YtAnalyzeEnqueueContext<'a> {
    pub app: AppHandle,
    pub queue: &'a JobQueue,
    pub cache_dir: PathBuf,
    pub config: &'a ConfigStore,
    pub model_manager: &'a ModelManager,
    pub ort_runtime: &'a OrtRuntime,
    pub vlm_runtime: &'a VlmRuntime,
    pub sd_runtime: &'a SdRuntime,
    pub session_store: &'a YtSessionStore,
}

/// Enqueues a production `JobKind::YtAnalyze` job onto the shared `JobQueue`.
pub fn enqueue_yt_analyze_job(
    ctx: YtAnalyzeEnqueueContext<'_>,
    payload: JobPayload,
    emitter: Arc<dyn ProgressEmitter>,
) -> Result<JobHandle, AppError> {
    let app_data_dir = ctx.app.path().app_data_dir().ok();
    let sidecar_runner = Arc::new(TauriShellSidecarRunner::new(ctx.app, app_data_dir));
    enqueue_yt_analyze_job_with_deps(
        ctx.queue,
        payload,
        emitter,
        YtJobDeps {
            cache_dir: ctx.cache_dir,
            sidecar_runner,
            disk_checker: Arc::new(SystemDiskSpaceChecker),
            config_store: ctx.config.clone(),
            model_manager: ctx.model_manager.clone(),
            ort_runtime: ctx.ort_runtime.clone(),
            vlm_runtime: ctx.vlm_runtime.clone(),
            sd_runtime: Some(ctx.sd_runtime.clone()),
            session_store: ctx.session_store.clone(),
        },
    )
}

/// Generic `JobKind::YtAnalyze` enqueue helper decoupled from `AppHandle` for offline integration tests.
pub fn enqueue_yt_analyze_job_with_deps<S, F, R, D, G>(
    queue: &JobQueue,
    payload: JobPayload,
    emitter: Arc<dyn ProgressEmitter>,
    deps: YtJobDeps<S, F, R, D, G>,
) -> Result<JobHandle, AppError>
where
    S: YtSidecarRunner + 'static,
    F: OrtSessionFactory + 'static,
    F::Session: YuNetFaceSession + ThumbnailFaceOrtSession,
    R: VlmProcessRunner + 'static,
    D: DiskSpaceChecker + 'static,
    G: SdProcessRunner + 'static,
{
    validate_yt_analyze_payload(&payload)?;
    queue.enqueue_with_runner(
        JobKind::YtAnalyze,
        payload,
        emitter,
        move |ctx, job_payload| run_yt_analyze_job(ctx, job_payload, deps),
    )
}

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

/// Generates 3–5 YouTube video title suggestions for an active `/thumbnail` session using the
/// local `llama.cpp` VLM runtime and immediately unloads the VLM context (`FR-YT-07`).
#[tauri::command]
pub async fn yt_generate_video_titles(
    session_store: State<'_, YtSessionStore>,
    vlm_runtime: State<'_, VlmRuntime>,
    session_id: String,
    thumbnail_headline: String,
    language: String,
) -> Result<Vec<String>, AppError> {
    let cancel = CancellationToken::new();
    generate_video_titles_for_session(
        session_store.inner(),
        vlm_runtime.inner(),
        &session_id,
        &thumbnail_headline,
        &language,
        &cancel,
    )
    .await
    .map_err(|err| {
        err.logged_at(
            "commands::thumbnail::yt_generate_video_titles",
            "/thumbnail",
        )
    })
}

/// Validates a local video file (`.mp4`, `.mkv`, `.webm`, `.mov`), copies it into an isolated
/// `$APPCACHE/yt_sessions/<uuid>/` session (never modifying/deleting the original), probes it
/// via bundled LGPL `ffmpeg`, and returns session metadata (`FR-YT-01`, `FR-YT-02`).
#[tauri::command]
pub async fn yt_prepare_local_video(
    app: AppHandle,
    cache_dir: State<'_, AppCacheDir>,
    session_store: State<'_, YtSessionStore>,
    source_path: String,
) -> Result<LocalVideoSession, AppError> {
    let app_data_dir = app.path().app_data_dir().ok();
    let runner = TauriShellSidecarRunner::new(app, app_data_dir);
    let disk_checker = SystemDiskSpaceChecker;
    let cancel = CancellationToken::new();

    prepare_local_video(
        &runner,
        &disk_checker,
        cache_dir.path(),
        session_store.inner(),
        Path::new(source_path.trim()),
        &cancel,
    )
    .await
    .map_err(|err| err.logged_at("commands::thumbnail::yt_prepare_local_video", "/thumbnail"))
}

/// Downloads a controlled `<= 720p` YouTube video-only stream into `$APPCACHE/yt_sessions/<uuid>/`
/// for Step 1 `Video Edit` timeline preview (captions remain decoupled), emitting
/// `yt://preview-download-progress` events and cancelling any prior in-flight preview download.
#[tauri::command]
pub async fn yt_prepare_youtube_video(
    app: AppHandle,
    cache_dir: State<'_, AppCacheDir>,
    session_store: State<'_, YtSessionStore>,
    url: String,
) -> Result<LocalVideoSession, AppError> {
    let validated = validate_youtube_url(&url).map_err(|err| {
        err.logged_at(
            "commands::thumbnail::yt_prepare_youtube_video",
            "/thumbnail",
        )
    })?;
    let app_data_dir = app.path().app_data_dir().ok();
    let runner = TauriShellSidecarRunner::new(app.clone(), app_data_dir);
    let disk_checker = SystemDiskSpaceChecker;
    let (seq, cancel) = session_store.begin_preview_download();

    let app_for_emit = app.clone();
    let emit_url = validated.normalized_url.clone();
    let on_progress: Arc<dyn Fn(f32) + Send + Sync> = Arc::new(move |progress: f32| {
        let _ = app_for_emit.emit(
            "yt://preview-download-progress",
            serde_json::json!({
                "url": emit_url,
                "progress": progress.clamp(0.0, 1.0),
            }),
        );
    });

    let result = prepare_youtube_video_preview(
        &runner,
        &disk_checker,
        cache_dir.path(),
        session_store.inner(),
        &validated.normalized_url,
        &cancel,
        Some(on_progress),
    )
    .await;

    session_store.finish_preview_download(seq);
    result.map_err(|err| {
        err.logged_at(
            "commands::thumbnail::yt_prepare_youtube_video",
            "/thumbnail",
        )
    })
}

/// Cancels any active Step 1 YouTube preview download immediately.
#[tauri::command]
pub fn yt_cancel_preview_download(
    session_store: State<'_, YtSessionStore>,
) -> Result<bool, AppError> {
    Ok(session_store.cancel_preview_download())
}

/// Captures a timeline frame preview ("take", max `6` per session) via bundled LGPL `ffmpeg`.
#[tauri::command]
pub async fn yt_capture_timeline_take(
    app: AppHandle,
    session_store: State<'_, YtSessionStore>,
    session_id: String,
    timestamp_sec: f64,
) -> Result<TimelineTake, AppError> {
    let app_data_dir = app.path().app_data_dir().ok();
    let runner = TauriShellSidecarRunner::new(app, app_data_dir);
    let cancel = CancellationToken::new();

    capture_timeline_take(
        &runner,
        session_store.inner(),
        &session_id,
        timestamp_sec,
        &cancel,
    )
    .await
    .map_err(|err| {
        err.logged_at(
            "commands::thumbnail::yt_capture_timeline_take",
            "/thumbnail",
        )
    })
}

/// Removes a previously captured timeline take from an active staged session.
#[tauri::command]
pub fn yt_remove_timeline_take(
    session_store: State<'_, YtSessionStore>,
    session_id: String,
    take_id: String,
) -> Result<bool, AppError> {
    remove_timeline_take(session_store.inner(), &session_id, &take_id)
        .map_err(|err| err.logged_at("commands::thumbnail::yt_remove_timeline_take", "/thumbnail"))
}

/// Discards an active staged Step 1 video session and deletes `$APPCACHE/yt_sessions/<uuid>/`.
#[tauri::command]
pub fn yt_discard_staged_session(
    session_store: State<'_, YtSessionStore>,
    session_id: String,
) -> Result<u64, AppError> {
    discard_staged_session(session_store.inner(), &session_id).map_err(|err| {
        err.logged_at(
            "commands::thumbnail::yt_discard_staged_session",
            "/thumbnail",
        )
    })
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
