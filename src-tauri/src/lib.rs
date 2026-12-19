pub mod commands;
pub mod model;
pub mod services;

use crate::services::job_queue::JobQueue;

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
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            commands::jobs::enqueue_job,
            commands::jobs::cancel_job,
            commands::jobs::list_jobs
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
