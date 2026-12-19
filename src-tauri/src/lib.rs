pub mod commands;
pub mod model;
pub mod services;

use crate::services::job_queue::JobQueue;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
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

#[cfg(test)]
mod tests {
    use super::greet;
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    #[test]
    fn greet_formats_standard_empty_and_unicode_names() {
        assert_eq!(
            greet("Museum"),
            "Hello, Museum! You've been greeted from Rust!"
        );
        assert_eq!(greet(""), "Hello, ! You've been greeted from Rust!");
        assert_eq!(
            greet("Galeri Foto"),
            "Hello, Galeri Foto! You've been greeted from Rust!"
        );
    }

    #[test]
    fn image_crate_png_roundtrip_preserves_dimensions_and_rgba() {
        let mut source = RgbaImage::new(2, 2);
        source.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        source.put_pixel(1, 0, Rgba([0, 255, 0, 128]));
        source.put_pixel(0, 1, Rgba([0, 0, 255, 64]));
        source.put_pixel(1, 1, Rgba([255, 255, 255, 0]));

        let mut encoded = Cursor::new(Vec::new());
        source
            .write_to(&mut encoded, ImageFormat::Png)
            .expect("in-memory PNG encoding should succeed");

        let decoded = image::load_from_memory(encoded.get_ref())
            .expect("in-memory PNG decoding should succeed")
            .to_rgba8();

        assert_eq!(decoded.dimensions(), (2, 2));
        assert_eq!(*decoded.get_pixel(0, 0), Rgba([255, 0, 0, 255]));
        assert_eq!(*decoded.get_pixel(1, 0), Rgba([0, 255, 0, 128]));
        assert_eq!(*decoded.get_pixel(0, 1), Rgba([0, 0, 255, 64]));
        assert_eq!(*decoded.get_pixel(1, 1), Rgba([255, 255, 255, 0]));
    }
}
