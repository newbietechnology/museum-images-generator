pub mod commands;
pub mod features;
pub mod model;
pub mod services;
pub mod utils;

use crate::features::thumbnail::service::YtSessionStore;
use crate::services::config_store::{ConfigStore, SETTINGS_FILENAME};
use crate::services::file_ops::AppCacheDir;
use crate::services::image_ops::{PREVIEW_CACHE_SUBDIR, PreviewCache};
use crate::services::job_queue::JobQueue;
use crate::services::logger::{LogLevel, init_logger, log_backend};
use crate::services::model_manager::download::TauriModelDownloadEmitter;
use crate::services::model_manager::{DEFAULT_MODELS_SUBDIR, ModelManager};
use crate::services::ort_runtime::{DEFAULT_IDLE_SWEEP_INTERVAL, OrtRuntime};
use crate::services::runtime_manager::{
    DEFAULT_RUNTIMES_SUBDIR, RuntimeManager, TauriRuntimeDownloadEmitter,
};
use crate::services::sd_runtime::SdRuntime;
use crate::services::sidecar_yt::sweep_stale_yt_sessions;
use crate::services::vlm_runtime::VlmRuntime;
use std::sync::Arc;
use tauri::Manager;
use tokio_util::sync::CancellationToken;

/// Formats the baseline greeting response returned by the `greet` command.
pub fn format_greeting(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format_greeting(name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let local_data_dir = app.path().app_local_data_dir()?;
            let _ = init_logger(local_data_dir);

            let config_dir = app.path().app_config_dir()?;
            let settings_path = config_dir.join(SETTINGS_FILENAME);
            let store = ConfigStore::load_or_default(settings_path.clone())
                .unwrap_or_else(|_| ConfigStore::with_defaults(settings_path));
            let initial_settings = store.get().unwrap_or_default();
            let effective_jobs = initial_settings
                .performance_profile
                .effective_concurrent_jobs(initial_settings.max_concurrent_jobs);
            app.manage(JobQueue::new(effective_jobs));
            app.manage(store.clone());

            let default_models_dir = app.path().app_data_dir()?.join(DEFAULT_MODELS_SUBDIR);
            let model_emitter = Arc::new(TauriModelDownloadEmitter::new(app.handle().clone()));
            let model_manager = ModelManager::new(store.clone(), default_models_dir, model_emitter);
            if let Err(err) = model_manager.ensure_canonical_storage_dir() {
                log_backend(
                    LogLevel::Warn,
                    "services::model_manager",
                    None,
                    &format!(
                        "Failed to persist canonical model_storage_dir ({}): {err}",
                        err.code()
                    ),
                );
            }
            app.manage(model_manager.clone());

            let default_runtimes_dir = app.path().app_data_dir()?.join(DEFAULT_RUNTIMES_SUBDIR);
            let runtime_emitter = Arc::new(TauriRuntimeDownloadEmitter::new(app.handle().clone()));
            let runtime_manager = RuntimeManager::new(default_runtimes_dir, runtime_emitter);
            app.manage(runtime_manager.clone());

            let vlm_runtime = VlmRuntime::new(
                store.clone(),
                model_manager.clone(),
                runtime_manager.clone(),
            );
            app.manage(vlm_runtime);
            let sd_runtime = SdRuntime::new(store.clone(), model_manager.clone(), runtime_manager);
            app.manage(sd_runtime);
            app.manage(YtSessionStore::default());

            let ort_runtime = OrtRuntime::new(store, model_manager.clone());
            app.manage(ort_runtime.clone());

            let reaper_runtime = ort_runtime;
            let reaper_cancel = CancellationToken::new();
            tauri::async_runtime::spawn(async move {
                reaper_runtime
                    .run_idle_reaper(DEFAULT_IDLE_SWEEP_INTERVAL, reaper_cancel)
                    .await;
            });

            tauri::async_runtime::spawn(async move {
                if let Err(err) = model_manager.sync_remote_manifest().await {
                    log_backend(
                        LogLevel::Warn,
                        "services::model_manager::manifest",
                        None,
                        &format!(
                            "Skipping background model manifest sync ({}): {err}",
                            err.code()
                        ),
                    );
                }
            });

            let cache_dir = app.path().app_cache_dir()?;
            if let Err(err) = sweep_stale_yt_sessions(&cache_dir) {
                log_backend(
                    LogLevel::Warn,
                    "services::sidecar_yt",
                    None,
                    &format!(
                        "Failed to sweep stale YouTube temp sessions ({}): {err}",
                        err.code()
                    ),
                );
            }
            let preview_cache_dir = cache_dir.join(PREVIEW_CACHE_SUBDIR);
            app.manage(AppCacheDir::new(cache_dir));
            app.manage(PreviewCache::new(preview_cache_dir));
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_shell::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            commands::image_ops::get_image_info,
            commands::image_ops::save_images,
            commands::jobs::enqueue_job,
            commands::jobs::cancel_job,
            commands::jobs::list_jobs,
            commands::models::list_models,
            commands::models::download_model,
            commands::models::cancel_model_download,
            commands::models::delete_model,
            commands::models::set_default_model,
            commands::models::import_model,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::settings::get_hardware_info,
            commands::settings::clear_cache,
            commands::runtimes::list_runtimes,
            commands::runtimes::install_runtime,
            commands::runtimes::set_active_runtime,
            commands::runtimes::check_runtime_updates,
            commands::support::log_frontend_error,
            commands::support::submit_support_ticket,
            commands::thumbnail::yt_fetch_metadata,
            commands::thumbnail::yt_download_official_thumbnail,
            commands::thumbnail::yt_generate_video_titles,
            commands::thumbnail::yt_prepare_local_video,
            commands::thumbnail::yt_prepare_youtube_video,
            commands::thumbnail::yt_cancel_preview_download,
            commands::thumbnail::yt_capture_timeline_take,
            commands::thumbnail::yt_remove_timeline_take,
            commands::thumbnail::yt_discard_staged_session,
            commands::thumbnail::update_ytdlp
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
