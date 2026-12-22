pub mod commands;
pub mod features;
pub mod model;
pub mod services;
pub mod utils;

use crate::services::config_store::{ConfigStore, SETTINGS_FILENAME};
use crate::services::file_ops::AppCacheDir;
use crate::services::image_ops::{PREVIEW_CACHE_SUBDIR, PreviewCache};
use crate::services::job_queue::JobQueue;
use crate::services::logger::init_logger;
use tauri::Manager;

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
        .manage(JobQueue::default())
        .setup(|app| {
            let local_data_dir = app.path().app_local_data_dir()?;
            let _ = init_logger(local_data_dir);

            let config_dir = app.path().app_config_dir()?;
            let settings_path = config_dir.join(SETTINGS_FILENAME);
            let store = ConfigStore::load_or_default(settings_path.clone())
                .unwrap_or_else(|_| ConfigStore::with_defaults(settings_path));
            app.manage(store);

            let cache_dir = app.path().app_cache_dir()?;
            let preview_cache_dir = cache_dir.join(PREVIEW_CACHE_SUBDIR);
            app.manage(AppCacheDir::new(cache_dir));
            app.manage(PreviewCache::new(preview_cache_dir));
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            commands::image_ops::get_image_info,
            commands::image_ops::save_images,
            commands::jobs::enqueue_job,
            commands::jobs::cancel_job,
            commands::jobs::list_jobs,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::settings::clear_cache,
            commands::support::log_frontend_error,
            commands::support::submit_support_ticket
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
