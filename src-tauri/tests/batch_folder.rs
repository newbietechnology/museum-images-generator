use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};
use museum_image_generator_lib::features::compress::dto::{
    CompressBatchResult, ResolvedCompressFormat,
};
use museum_image_generator_lib::features::compress::service::run_compress_job;
use museum_image_generator_lib::features::convert::dto::{ConvertBatchResult, ConvertFormat};
use museum_image_generator_lib::features::convert::service::run_convert_job;
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::job::{JobKind, JobPayload, JobProgressEvent, JobStatus};
use museum_image_generator_lib::model::settings::OutputConfig;
use museum_image_generator_lib::services::file_ops::{
    expand_batch_inputs, is_supported_image_extension, resolve_mirrored_output_dir,
};
use museum_image_generator_lib::services::job_queue::{JobQueue, ProgressEmitter};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-batch-{prefix}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Default)]
struct RecordingEmitter {
    events: Mutex<Vec<JobProgressEvent>>,
}

impl RecordingEmitter {
    fn snapshot(&self) -> Vec<JobProgressEvent> {
        self.events.lock().expect("emitter lock").clone()
    }
}

impl ProgressEmitter for RecordingEmitter {
    fn emit_progress(&self, event: JobProgressEvent) {
        self.events.lock().expect("emitter lock").push(event);
    }
}

async fn wait_for_terminal(queue: &JobQueue, job_id: &str, timeout: Duration) -> JobStatus {
    let start = Instant::now();
    loop {
        if let Some(summary) = queue.list_jobs().into_iter().find(|j| j.job_id == job_id)
            && summary.status.is_terminal()
        {
            return summary.status;
        }
        assert!(
            start.elapsed() < timeout,
            "timed out waiting for job {job_id} to finish"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn save_sample_png(path: &Path, seed: u8) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    let img = RgbaImage::from_fn(48, 48, |x, y| {
        Rgba([
            ((x * 5 + u32::from(seed)) % 256) as u8,
            ((y * 7 + u32::from(seed)) % 256) as u8,
            (((x ^ y) * 3) % 256) as u8,
            255,
        ])
    });
    DynamicImage::ImageRgba8(img)
        .save(path)
        .expect("save sample png");
}

fn save_sample_jpg(path: &Path, seed: u8) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    let img = RgbImage::from_fn(48, 48, |x, y| {
        Rgb([
            ((x * 3 + u32::from(seed)) % 256) as u8,
            ((y * 9) % 256) as u8,
            (((x + y) * 4) % 256) as u8,
        ])
    });
    DynamicImage::ImageRgb8(img)
        .save(path)
        .expect("save sample jpg");
}

#[test]
fn supported_image_extension_check_is_case_insensitive() {
    assert!(is_supported_image_extension(Path::new("photo.PNG")));
    assert!(is_supported_image_extension(Path::new("pic.Jpeg")));
    assert!(is_supported_image_extension(Path::new("icon.ico")));
    assert!(is_supported_image_extension(Path::new("scan.TIF")));
    assert!(!is_supported_image_extension(Path::new("notes.txt")));
    assert!(!is_supported_image_extension(Path::new("archive.zip")));
    assert!(!is_supported_image_extension(Path::new("no_extension")));
}

#[test]
fn expand_batch_inputs_traverses_recursively_deduplicates_and_tracks_relative_dirs() {
    let dir = TempDirGuard::new("expand");
    let root = dir.path().join("gallery");
    let root_img = root.join("cover.png");
    let nested_img = root.join("2026").join("holiday").join("beach.jpg");
    let ignored_txt = root.join("2026").join("readme.txt");

    save_sample_png(&root_img, 1);
    save_sample_jpg(&nested_img, 2);
    fs::write(&ignored_txt, b"ignore me").expect("write txt");

    // Passing both the root directory AND a file already inside it should deduplicate cleanly.
    let inputs = vec![
        root.to_string_lossy().into_owned(),
        nested_img.to_string_lossy().into_owned(),
    ];

    let mirrored = expand_batch_inputs(&inputs, true).expect("expand mirrored");
    assert_eq!(mirrored.len(), 2);

    let cover_item = mirrored
        .iter()
        .find(|i| i.source_path.ends_with("cover.png"))
        .expect("cover.png present");
    assert_eq!(cover_item.relative_dir, None);

    let beach_item = mirrored
        .iter()
        .find(|i| i.source_path.ends_with("beach.jpg"))
        .expect("beach.jpg present");
    assert_eq!(
        beach_item.relative_dir,
        Some(PathBuf::from("2026").join("holiday"))
    );

    // Flattened mode omits relative_dir for all items.
    let flat = expand_batch_inputs(&inputs, false).expect("expand flat");
    assert_eq!(flat.len(), 2);
    assert!(flat.iter().all(|i| i.relative_dir.is_none()));
}

#[test]
fn expand_batch_inputs_rejects_empty_folder_without_images() {
    let dir = TempDirGuard::new("empty");
    fs::write(dir.path().join("notes.md"), b"# hello").expect("write md");

    let err = expand_batch_inputs(&[dir.path().to_string_lossy().into_owned()], true)
        .expect_err("folder with no images should fail validation");
    assert!(matches!(err, AppError::ErrValidation(_)));
}

#[test]
fn resolve_mirrored_output_dir_sanitizes_relative_components() {
    let base = Path::new("C:/out");
    let mirrored = resolve_mirrored_output_dir(Some(base), Some(Path::new("../sub/nested")));
    assert_eq!(
        mirrored,
        Some(PathBuf::from("C:/out").join("sub").join("nested"))
    );
    assert_eq!(
        resolve_mirrored_output_dir(None, Some(Path::new("sub"))),
        None
    );
}

#[tokio::test]
async fn run_compress_job_mirrors_nested_folders_when_enabled() {
    let dir = TempDirGuard::new("compress-mirror");
    let src_root = dir.path().join("src");
    let out_root = dir.path().join("out");

    save_sample_png(&src_root.join("root.png"), 10);
    save_sample_png(&src_root.join("album_a").join("photo.png"), 20);
    save_sample_jpg(&src_root.join("album_b").join("deep").join("photo.jpg"), 30);

    let queue = JobQueue::new(2);
    let recorder = Arc::new(RecordingEmitter::default());
    let emitter: Arc<dyn ProgressEmitter> = recorder.clone();

    let mut options = Map::new();
    options.insert("quality".to_string(), Value::from(80));
    options.insert(
        "suffix_pattern".to_string(),
        Value::String("_compressed".to_string()),
    );
    options.insert("preserve_folder_structure".to_string(), Value::Bool(true));

    let payload = JobPayload {
        inputs: vec![src_root.to_string_lossy().into_owned()],
        output_dir: Some(out_root.to_string_lossy().into_owned()),
        options,
    };

    let handle = queue
        .enqueue_with_runner(JobKind::Compress, payload, emitter, |ctx, job_payload| {
            run_compress_job(ctx, job_payload, OutputConfig::default())
        })
        .expect("enqueue compress folder job");

    let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(10)).await;
    assert_eq!(status, JobStatus::Completed);

    let events = recorder.snapshot();
    let last = events.last().expect("terminal event");
    assert_eq!(last.item_index, 3);
    assert_eq!(last.item_total, 3);

    let batch: CompressBatchResult =
        serde_json::from_value(Value::Object(last.result.clone().expect("result")))
            .expect("deserialize compress batch");
    assert_eq!(batch.processed_count, 3);
    assert!(batch.items.iter().all(|i| {
        if i.input_path.ends_with(".jpg") {
            i.format == ResolvedCompressFormat::Jpeg
        } else {
            i.format == ResolvedCompressFormat::Png
        }
    }));

    assert!(out_root.join("root_compressed.png").is_file());
    assert!(
        out_root
            .join("album_a")
            .join("photo_compressed.png")
            .is_file()
    );
    assert!(
        out_root
            .join("album_b")
            .join("deep")
            .join("photo_compressed.jpg")
            .is_file()
    );
}

#[tokio::test]
async fn run_convert_job_mirrors_and_flattens_nested_folders_safely() {
    let dir = TempDirGuard::new("convert-mirror");
    let src_root = dir.path().join("src");
    let out_mirrored = dir.path().join("out_mirrored");
    let out_flat = dir.path().join("out_flat");

    save_sample_png(&src_root.join("dir1").join("same.png"), 1);
    save_sample_png(&src_root.join("dir2").join("same.png"), 2);

    let queue = JobQueue::new(1);

    // 1. Mirrored folder structure keeps both `dir1/same.jpg` and `dir2/same.jpg`.
    let recorder_mirrored = Arc::new(RecordingEmitter::default());
    let mut opts_mirrored = Map::new();
    opts_mirrored.insert("format".to_string(), Value::String("jpeg".to_string()));
    opts_mirrored.insert("suffix_pattern".to_string(), Value::String(String::new()));
    opts_mirrored.insert("preserve_folder_structure".to_string(), Value::Bool(true));

    let handle1 = queue
        .enqueue_with_runner(
            JobKind::Convert,
            JobPayload {
                inputs: vec![src_root.to_string_lossy().into_owned()],
                output_dir: Some(out_mirrored.to_string_lossy().into_owned()),
                options: opts_mirrored,
            },
            recorder_mirrored.clone(),
            |ctx, job_payload| run_convert_job(ctx, job_payload, OutputConfig::default()),
        )
        .expect("enqueue mirrored convert");

    assert_eq!(
        wait_for_terminal(&queue, &handle1.job_id, Duration::from_secs(10)).await,
        JobStatus::Completed
    );

    let last1 = recorder_mirrored
        .snapshot()
        .last()
        .cloned()
        .expect("terminal event");
    let batch1: ConvertBatchResult =
        serde_json::from_value(Value::Object(last1.result.expect("result")))
            .expect("deserialize convert batch");
    assert_eq!(batch1.processed_count, 2);
    assert!(
        batch1
            .items
            .iter()
            .all(|i| i.target_format == ConvertFormat::Jpeg)
    );
    assert!(out_mirrored.join("dir1").join("same.jpg").is_file());
    assert!(out_mirrored.join("dir2").join("same.jpg").is_file());

    // 2. Flattened folder structure writes both into `out_flat` without overwriting (auto-rename).
    let recorder_flat = Arc::new(RecordingEmitter::default());
    let mut opts_flat = Map::new();
    opts_flat.insert("format".to_string(), Value::String("jpeg".to_string()));
    opts_flat.insert("suffix_pattern".to_string(), Value::String(String::new()));
    opts_flat.insert("preserve_folder_structure".to_string(), Value::Bool(false));

    let handle2 = queue
        .enqueue_with_runner(
            JobKind::Convert,
            JobPayload {
                inputs: vec![src_root.to_string_lossy().into_owned()],
                output_dir: Some(out_flat.to_string_lossy().into_owned()),
                options: opts_flat,
            },
            recorder_flat.clone(),
            |ctx, job_payload| run_convert_job(ctx, job_payload, OutputConfig::default()),
        )
        .expect("enqueue flat convert");

    assert_eq!(
        wait_for_terminal(&queue, &handle2.job_id, Duration::from_secs(10)).await,
        JobStatus::Completed
    );

    let last2 = recorder_flat
        .snapshot()
        .last()
        .cloned()
        .expect("terminal event");
    let batch2: ConvertBatchResult =
        serde_json::from_value(Value::Object(last2.result.expect("result")))
            .expect("deserialize flat convert batch");
    assert_eq!(batch2.processed_count, 2);
    let distinct_outputs: std::collections::HashSet<&str> = batch2
        .items
        .iter()
        .map(|i| i.output_path.as_str())
        .collect();
    assert_eq!(distinct_outputs.len(), 2);
    for path in distinct_outputs {
        assert!(Path::new(path).is_file());
        assert_eq!(Path::new(path).parent(), Some(out_flat.as_path()));
    }
}
