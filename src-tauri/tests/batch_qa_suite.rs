use image::{DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage, Rgba, RgbaImage};
use museum_image_generator_lib::features::compress::dto::CompressBatchResult;
use museum_image_generator_lib::features::compress::service::run_compress_job;
use museum_image_generator_lib::features::convert::dto::{ConvertBatchResult, ConvertFormat};
use museum_image_generator_lib::features::convert::service::run_convert_job;
use museum_image_generator_lib::model::job::{JobKind, JobPayload, JobProgressEvent, JobStatus};
use museum_image_generator_lib::model::settings::OutputConfig;
use museum_image_generator_lib::services::job_queue::{JobQueue, ProgressEmitter};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-m1-qa-02-{prefix}-{}", Uuid::new_v4()));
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

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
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

struct NotifyOnProgressEmitter {
    events: Mutex<Vec<JobProgressEvent>>,
    triggered: AtomicBool,
    min_item_index: usize,
    notify: Arc<Notify>,
}

impl NotifyOnProgressEmitter {
    fn new(min_item_index: usize, notify: Arc<Notify>) -> Self {
        Self {
            events: Mutex::new(Vec::new()),
            triggered: AtomicBool::new(false),
            min_item_index,
            notify,
        }
    }

    fn snapshot(&self) -> Vec<JobProgressEvent> {
        self.events.lock().expect("emitter lock").clone()
    }
}

impl ProgressEmitter for NotifyOnProgressEmitter {
    fn emit_progress(&self, event: JobProgressEvent) {
        let should_notify = event.status == JobStatus::Running
            && event.item_index >= self.min_item_index
            && !self.triggered.swap(true, Ordering::SeqCst);
        self.events.lock().expect("emitter lock").push(event);
        if should_notify {
            self.notify.notify_one();
        }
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
            "timed out waiting for job {job_id} to reach terminal status"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn collect_files_recursively(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !root.exists() {
        return out;
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                out.push(path);
            }
        }
    }
    out
}

fn assert_no_tmp_files(root: &Path) {
    let tmp_files: Vec<PathBuf> = collect_files_recursively(root)
        .into_iter()
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tmp"))
        })
        .collect();
    assert!(
        tmp_files.is_empty(),
        "found leftover .tmp files under {}: {tmp_files:?}",
        root.display()
    );
}

fn write_compressible_jpg(path: &Path, width: u32, height: u32, seed: u32) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    let img = RgbImage::from_fn(width, height, |x, y| {
        Rgb([
            (((x + seed * 7) * 3) % 256) as u8,
            (((y + seed * 11) * 5) % 256) as u8,
            (((x ^ y) + seed * 13) % 256) as u8,
        ])
    });
    // Write high-quality (unoptimized) JPEG so mozjpeg at q=75 produces measurable savings.
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 98);
    encoder
        .encode_image(&DynamicImage::ImageRgb8(img))
        .expect("encode source jpg");
    fs::write(path, out).expect("write source jpg");
}

fn write_sample_png(path: &Path, width: u32, height: u32, seed: u32) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    let img = RgbaImage::from_fn(width, height, |x, y| {
        Rgba([
            (((x * 3) + seed * 5) % 256) as u8,
            (((y * 5) + seed * 9) % 256) as u8,
            (((x + y) * 2 + seed) % 256) as u8,
            if (x + y) % 16 == 0 { 180 } else { 255 },
        ])
    });
    DynamicImage::ImageRgba8(img)
        .save(path)
        .expect("write source png");
}

#[tokio::test]
async fn batch_50_images_compress_succeeds_with_accurate_byte_savings() {
    let dir = TempDirGuard::new("batch50-compress");
    let src_dir = dir.path().join("src");
    let out_dir = dir.path().join("out");

    let mut inputs = Vec::with_capacity(50);
    for i in 0..50u32 {
        let path = if i % 2 == 0 {
            let p = src_dir.join(format!("photo_{i:02}.jpg"));
            write_compressible_jpg(&p, 160, 120, i);
            p
        } else {
            let p = src_dir.join(format!("graphic_{i:02}.png"));
            write_sample_png(&p, 96, 96, i);
            p
        };
        inputs.push(path.to_string_lossy().into_owned());
    }

    let queue = JobQueue::new(2);
    let recorder = Arc::new(RecordingEmitter::default());
    let emitter: Arc<dyn ProgressEmitter> = recorder.clone();

    let mut options = Map::new();
    options.insert("quality".to_string(), Value::from(72));
    options.insert("strip_metadata".to_string(), Value::Bool(true));
    options.insert(
        "suffix_pattern".to_string(),
        Value::String("_compressed".to_string()),
    );

    let handle = queue
        .enqueue_with_runner(
            JobKind::Compress,
            JobPayload {
                inputs,
                output_dir: Some(out_dir.to_string_lossy().into_owned()),
                options,
            },
            emitter,
            |ctx, payload| run_compress_job(ctx, payload, OutputConfig::default()),
        )
        .expect("enqueue 50-image compress batch");

    let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(30)).await;
    assert_eq!(status, JobStatus::Completed);

    let events = recorder.snapshot();
    let last = events.last().expect("terminal event");
    assert_eq!(last.status, JobStatus::Completed);
    assert_eq!(last.item_index, 50);
    assert_eq!(last.item_total, 50);
    assert!((last.progress - 1.0).abs() < f32::EPSILON);

    let batch: CompressBatchResult =
        serde_json::from_value(Value::Object(last.result.clone().expect("batch result")))
            .expect("deserialize CompressBatchResult");
    assert_eq!(batch.processed_count, 50);
    assert_eq!(batch.skipped_count, 0);
    assert_eq!(batch.items.len(), 50);

    let sum_orig: u64 = batch.items.iter().map(|i| i.original_size_bytes).sum();
    let sum_comp: u64 = batch.items.iter().map(|i| i.compressed_size_bytes).sum();
    assert_eq!(batch.total_original_bytes, sum_orig);
    assert_eq!(batch.total_compressed_bytes, sum_comp);
    let expected_total_saved = i64::try_from(sum_orig).expect("orig bytes i64")
        - i64::try_from(sum_comp).expect("comp bytes i64");
    assert_eq!(batch.total_bytes_saved, expected_total_saved);
    assert!(
        batch.total_bytes_saved > 0,
        "expected positive aggregate byte savings across 50 images"
    );
    assert!(batch.total_percent_saved > 0.0 && batch.total_percent_saved < 100.0);

    let mut distinct_outputs = HashSet::new();
    for item in &batch.items {
        let out_path = Path::new(&item.output_path);
        assert!(out_path.is_file(), "missing output {}", item.output_path);
        assert!(distinct_outputs.insert(item.output_path.clone()));

        let disk_len = fs::metadata(out_path).expect("output metadata").len();
        assert_eq!(disk_len, item.compressed_size_bytes);
        let expected_item_saved = i64::try_from(item.original_size_bytes).expect("item orig i64")
            - i64::try_from(item.compressed_size_bytes).expect("item comp i64");
        assert_eq!(item.bytes_saved, expected_item_saved);
        let decoded = image::open(out_path).expect("decode compressed output");
        assert_eq!(decoded.width(), item.width);
        assert_eq!(decoded.height(), item.height);
    }

    assert_no_tmp_files(&out_dir);
}

#[tokio::test]
async fn batch_50_images_convert_golden_fixtures_succeeds_without_tmp_leftovers() {
    let dir = TempDirGuard::new("batch50-convert");
    let src_dir = dir.path().join("src");
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&src_dir).expect("create src dir");

    let golden_sources = [
        ("sample_rgb.jpg", "jpg"),
        ("sample_alpha.png", "png"),
        ("sample_anim.gif", "gif"),
        ("sample_cmyk.jpg", "jpg"),
        ("sample_webp.webp", "webp"),
        ("sample.bmp", "bmp"),
        ("sample.tiff", "tiff"),
        ("sample.ico", "ico"),
    ];

    let mut inputs = Vec::with_capacity(50);
    for i in 0..50usize {
        let (fixture_name, ext) = golden_sources[i % golden_sources.len()];
        let dest = src_dir.join(format!("item_{i:02}.{ext}"));
        fs::copy(fixture_path(fixture_name), &dest).expect("copy golden fixture");
        inputs.push(dest.to_string_lossy().into_owned());
    }

    let queue = JobQueue::new(2);
    let recorder = Arc::new(RecordingEmitter::default());
    let emitter: Arc<dyn ProgressEmitter> = recorder.clone();

    let mut options = Map::new();
    options.insert("format".to_string(), Value::String("webp".to_string()));
    options.insert("quality".to_string(), Value::from(82));
    options.insert("strip_metadata".to_string(), Value::Bool(true));

    let handle = queue
        .enqueue_with_runner(
            JobKind::Convert,
            JobPayload {
                inputs,
                output_dir: Some(out_dir.to_string_lossy().into_owned()),
                options,
            },
            emitter,
            |ctx, payload| run_convert_job(ctx, payload, OutputConfig::default()),
        )
        .expect("enqueue 50-image convert batch");

    let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(30)).await;
    assert_eq!(status, JobStatus::Completed);

    let events = recorder.snapshot();
    let last = events.last().expect("terminal event");
    assert_eq!(last.status, JobStatus::Completed);
    assert_eq!(last.item_index, 50);
    assert_eq!(last.item_total, 50);

    let batch: ConvertBatchResult =
        serde_json::from_value(Value::Object(last.result.clone().expect("convert result")))
            .expect("deserialize ConvertBatchResult");
    assert_eq!(batch.processed_count, 50);
    assert_eq!(batch.skipped_count, 0);
    assert_eq!(batch.items.len(), 50);

    let sum_orig: u64 = batch.items.iter().map(|i| i.original_size_bytes).sum();
    let sum_out: u64 = batch.items.iter().map(|i| i.output_size_bytes).sum();
    assert_eq!(batch.total_original_bytes, sum_orig);
    assert_eq!(batch.total_output_bytes, sum_out);

    for item in &batch.items {
        assert_eq!(item.target_format, ConvertFormat::Webp);
        let out_path = Path::new(&item.output_path);
        assert!(
            out_path.is_file(),
            "missing converted output {}",
            item.output_path
        );
        assert_eq!(
            fs::metadata(out_path).expect("output metadata").len(),
            item.output_size_bytes
        );
        let reader = ImageReader::open(out_path)
            .expect("open converted output")
            .with_guessed_format()
            .expect("guess format");
        assert_eq!(reader.format(), Some(image::ImageFormat::WebP));
        let decoded = reader.decode().expect("decode converted webp");
        assert_eq!(decoded.width(), item.width);
        assert_eq!(decoded.height(), item.height);
    }

    assert_no_tmp_files(&out_dir);
}

#[tokio::test]
async fn mid_batch_cancel_compress_completes_within_1s_with_zero_tmp_and_preserves_completed() {
    let dir = TempDirGuard::new("cancel-compress");
    let src_dir = dir.path().join("src");
    let out_dir = dir.path().join("out");

    // 50 larger PNGs so at least 1 item completes before cancellation while plenty remain queued.
    let mut inputs = Vec::with_capacity(50);
    for i in 0..50u32 {
        let p = src_dir.join(format!("large_{i:02}.png"));
        write_sample_png(&p, 256, 256, i);
        inputs.push(p.to_string_lossy().into_owned());
    }

    let queue = JobQueue::new(1);
    let notify = Arc::new(Notify::new());
    let emitter_impl = Arc::new(NotifyOnProgressEmitter::new(1, Arc::clone(&notify)));
    let emitter: Arc<dyn ProgressEmitter> = emitter_impl.clone();

    let mut options = Map::new();
    options.insert("quality".to_string(), Value::from(80));
    options.insert(
        "suffix_pattern".to_string(),
        Value::String("_compressed".to_string()),
    );

    let handle = queue
        .enqueue_with_runner(
            JobKind::Compress,
            JobPayload {
                inputs,
                output_dir: Some(out_dir.to_string_lossy().into_owned()),
                options,
            },
            Arc::clone(&emitter),
            |ctx, payload| run_compress_job(ctx, payload, OutputConfig::default()),
        )
        .expect("enqueue cancellable compress batch");

    tokio::time::timeout(Duration::from_secs(10), notify.notified())
        .await
        .expect("expected at least 1 item progress event before cancel");

    let cancel_started = Instant::now();
    assert!(
        queue.cancel_job(&handle.job_id, &emitter),
        "cancel compress job should return true"
    );

    let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(5)).await;
    let cancel_elapsed = cancel_started.elapsed();

    assert_eq!(status, JobStatus::Cancelled);
    assert!(
        cancel_elapsed <= Duration::from_secs(1),
        "mid-batch compress cancel took {:?}, exceeding <= 1s SLA",
        cancel_elapsed
    );

    let events = emitter_impl.snapshot();
    let last = events.last().expect("terminal event");
    assert_eq!(last.status, JobStatus::Cancelled);
    assert_eq!(last.error_code.as_deref(), Some("ErrCancelled"));

    assert_no_tmp_files(&out_dir);

    let preserved_outputs = collect_files_recursively(&out_dir);
    assert!(
        !preserved_outputs.is_empty(),
        "expected >= 1 completed output preserved on disk after mid-batch cancel"
    );
    assert!(
        preserved_outputs.len() < 50,
        "expected cancellation to stop before all 50 items finished (got {})",
        preserved_outputs.len()
    );
    for file in &preserved_outputs {
        let decoded = image::open(file)
            .unwrap_or_else(|e| panic!("preserved output {} is corrupted: {e}", file.display()));
        assert_eq!(decoded.width(), 256);
        assert_eq!(decoded.height(), 256);
    }
}

#[tokio::test]
async fn mid_batch_cancel_convert_completes_within_1s_with_zero_tmp_and_preserves_completed() {
    let dir = TempDirGuard::new("cancel-convert");
    let src_dir = dir.path().join("src");
    let out_dir = dir.path().join("out");

    let mut inputs = Vec::with_capacity(50);
    for i in 0..50u32 {
        let p = src_dir.join(format!("img_{i:02}.png"));
        write_sample_png(&p, 256, 256, i);
        inputs.push(p.to_string_lossy().into_owned());
    }

    let queue = JobQueue::new(1);
    let notify = Arc::new(Notify::new());
    let emitter_impl = Arc::new(NotifyOnProgressEmitter::new(1, Arc::clone(&notify)));
    let emitter: Arc<dyn ProgressEmitter> = emitter_impl.clone();

    let mut options = Map::new();
    options.insert("format".to_string(), Value::String("webp".to_string()));
    options.insert("quality".to_string(), Value::from(80));

    let handle = queue
        .enqueue_with_runner(
            JobKind::Convert,
            JobPayload {
                inputs,
                output_dir: Some(out_dir.to_string_lossy().into_owned()),
                options,
            },
            Arc::clone(&emitter),
            |ctx, payload| run_convert_job(ctx, payload, OutputConfig::default()),
        )
        .expect("enqueue cancellable convert batch");

    tokio::time::timeout(Duration::from_secs(10), notify.notified())
        .await
        .expect("expected at least 1 item progress event before cancel");

    let cancel_started = Instant::now();
    assert!(
        queue.cancel_job(&handle.job_id, &emitter),
        "cancel convert job should return true"
    );

    let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(5)).await;
    let cancel_elapsed = cancel_started.elapsed();

    assert_eq!(status, JobStatus::Cancelled);
    assert!(
        cancel_elapsed <= Duration::from_secs(1),
        "mid-batch convert cancel took {:?}, exceeding <= 1s SLA",
        cancel_elapsed
    );

    let events = emitter_impl.snapshot();
    let last = events.last().expect("terminal event");
    assert_eq!(last.status, JobStatus::Cancelled);
    assert_eq!(last.error_code.as_deref(), Some("ErrCancelled"));

    assert_no_tmp_files(&out_dir);

    let preserved_outputs = collect_files_recursively(&out_dir);
    assert!(
        !preserved_outputs.is_empty(),
        "expected >= 1 completed convert output preserved on disk after mid-batch cancel"
    );
    assert!(
        preserved_outputs.len() < 50,
        "expected cancellation to stop before all 50 items finished (got {})",
        preserved_outputs.len()
    );
    for file in &preserved_outputs {
        let decoded = image::open(file)
            .unwrap_or_else(|e| panic!("preserved output {} is corrupted: {e}", file.display()));
        assert_eq!(decoded.width(), 256);
        assert_eq!(decoded.height(), 256);
    }
}

#[tokio::test]
async fn backend_recursive_folder_mirroring_with_golden_fixtures() {
    let dir = TempDirGuard::new("folder-mirror-golden");
    let src_root = dir.path().join("archive");
    let out_compress = dir.path().join("out_compress");
    let out_convert = dir.path().join("out_convert");

    // 3-level nested tree populated with golden fixtures + non-image files to ignore.
    let layout = [
        ("root_rgb.jpg", "sample_rgb.jpg"),
        ("level1/alpha.png", "sample_alpha.png"),
        ("level1/level2/photo.webp", "sample_webp.webp"),
        ("level1/level2/level3/gps.jpg", "sample_exif_gps.jpg"),
    ];
    for (rel, fixture) in layout {
        let dest = src_root.join(rel);
        fs::create_dir_all(dest.parent().expect("parent")).expect("create nested dir");
        fs::copy(fixture_path(fixture), &dest).expect("copy golden fixture");
    }
    fs::write(src_root.join("notes.txt"), b"not an image").expect("write txt");
    fs::write(
        src_root.join("level1").join("manifest.json"),
        b"{\"ignore\":true}",
    )
    .expect("write json");

    let queue = JobQueue::new(2);

    // 1. Compress with preserve_folder_structure: true
    let compress_rec = Arc::new(RecordingEmitter::default());
    let mut compress_opts = Map::new();
    compress_opts.insert("quality".to_string(), Value::from(80));
    compress_opts.insert("strip_metadata".to_string(), Value::Bool(true));
    compress_opts.insert(
        "suffix_pattern".to_string(),
        Value::String("_min".to_string()),
    );
    compress_opts.insert("preserve_folder_structure".to_string(), Value::Bool(true));

    let h1 = queue
        .enqueue_with_runner(
            JobKind::Compress,
            JobPayload {
                inputs: vec![src_root.to_string_lossy().into_owned()],
                output_dir: Some(out_compress.to_string_lossy().into_owned()),
                options: compress_opts,
            },
            compress_rec.clone(),
            |ctx, payload| run_compress_job(ctx, payload, OutputConfig::default()),
        )
        .expect("enqueue mirrored compress");

    assert_eq!(
        wait_for_terminal(&queue, &h1.job_id, Duration::from_secs(15)).await,
        JobStatus::Completed
    );

    let expected_compress = [
        out_compress.join("root_rgb_min.jpg"),
        out_compress.join("level1").join("alpha_min.png"),
        out_compress
            .join("level1")
            .join("level2")
            .join("photo_min.webp"),
        out_compress
            .join("level1")
            .join("level2")
            .join("level3")
            .join("gps_min.jpg"),
    ];
    for path in &expected_compress {
        assert!(
            path.is_file(),
            "expected mirrored compress output {}",
            path.display()
        );
        assert!(
            image::open(path).is_ok(),
            "decode mirrored {}",
            path.display()
        );
    }
    assert_eq!(collect_files_recursively(&out_compress).len(), 4);
    assert_no_tmp_files(&out_compress);

    // 2. Convert with preserve_folder_structure: true (add BMP & TIFF too)
    let extra_bmp = src_root.join("level1").join("bmp_art.bmp");
    let extra_tiff = src_root.join("level1").join("level2").join("scan.tiff");
    fs::copy(fixture_path("sample.bmp"), &extra_bmp).expect("copy bmp");
    fs::copy(fixture_path("sample.tiff"), &extra_tiff).expect("copy tiff");

    let convert_rec = Arc::new(RecordingEmitter::default());
    let mut convert_opts = Map::new();
    convert_opts.insert("format".to_string(), Value::String("png".to_string()));
    convert_opts.insert("suffix_pattern".to_string(), Value::String(String::new()));
    convert_opts.insert("preserve_folder_structure".to_string(), Value::Bool(true));

    let h2 = queue
        .enqueue_with_runner(
            JobKind::Convert,
            JobPayload {
                inputs: vec![src_root.to_string_lossy().into_owned()],
                output_dir: Some(out_convert.to_string_lossy().into_owned()),
                options: convert_opts,
            },
            convert_rec.clone(),
            |ctx, payload| run_convert_job(ctx, payload, OutputConfig::default()),
        )
        .expect("enqueue mirrored convert");

    assert_eq!(
        wait_for_terminal(&queue, &h2.job_id, Duration::from_secs(15)).await,
        JobStatus::Completed
    );

    let expected_convert = [
        out_convert.join("root_rgb.png"),
        out_convert.join("level1").join("alpha.png"),
        out_convert.join("level1").join("bmp_art.png"),
        out_convert.join("level1").join("level2").join("photo.png"),
        out_convert.join("level1").join("level2").join("scan.png"),
        out_convert
            .join("level1")
            .join("level2")
            .join("level3")
            .join("gps.png"),
    ];
    for path in &expected_convert {
        assert!(
            path.is_file(),
            "expected mirrored convert output {}",
            path.display()
        );
        assert!(
            image::open(path).is_ok(),
            "decode mirrored {}",
            path.display()
        );
    }
    assert_eq!(collect_files_recursively(&out_convert).len(), 6);
    assert_no_tmp_files(&out_convert);
}

fn assert_file_exif_state(path: &Path, expect_present: bool, label: &str) {
    let raw_bytes = fs::read(path).expect("read output file");
    let has_gps_marker = raw_bytes
        .windows(b"GPS_SECRET_CAM_1234".len())
        .any(|w| w == b"GPS_SECRET_CAM_1234");

    let mut decoder = ImageReader::open(path)
        .expect("open output for exif check")
        .with_guessed_format()
        .expect("guess format")
        .into_decoder()
        .expect("into decoder");
    let exif = decoder.exif_metadata().expect("read exif metadata");

    if expect_present {
        let exif_bytes = exif.unwrap_or_else(|| panic!("{label}: expected EXIF to be preserved"));
        assert!(
            exif_bytes
                .windows(b"GPS_SECRET_CAM_1234".len())
                .any(|w| w == b"GPS_SECRET_CAM_1234"),
            "{label}: expected GPS marker in preserved EXIF"
        );
    } else {
        assert!(
            exif.is_none(),
            "{label}: expected EXIF metadata to be stripped"
        );
        assert!(
            !has_gps_marker,
            "{label}: expected GPS_SECRET_CAM_1234 bytes to be completely removed"
        );
    }
}

#[tokio::test]
async fn golden_exif_gps_stripping_in_compress_and_convert_batch_jobs() {
    let dir = TempDirGuard::new("exif-gps-batch");
    let exif_fixture = fixture_path("sample_exif_gps.jpg");

    // Sanity check source fixture carries EXIF + GPS marker.
    assert_file_exif_state(&exif_fixture, true, "source sample_exif_gps.jpg");

    let queue = JobQueue::new(2);

    // 1. Compress batch job with strip_metadata: true (must strip even if encoded >= original)
    let out_comp_strip = dir.path().join("compress_strip");
    let rec1 = Arc::new(RecordingEmitter::default());
    let mut opts1 = Map::new();
    opts1.insert("quality".to_string(), Value::from(80));
    opts1.insert("strip_metadata".to_string(), Value::Bool(true));

    let h1 = queue
        .enqueue_with_runner(
            JobKind::Compress,
            JobPayload {
                inputs: vec![exif_fixture.to_string_lossy().into_owned()],
                output_dir: Some(out_comp_strip.to_string_lossy().into_owned()),
                options: opts1,
            },
            rec1.clone(),
            |ctx, payload| run_compress_job(ctx, payload, OutputConfig::default()),
        )
        .expect("enqueue compress strip");
    assert_eq!(
        wait_for_terminal(&queue, &h1.job_id, Duration::from_secs(10)).await,
        JobStatus::Completed
    );
    let comp_strip_batch: CompressBatchResult = serde_json::from_value(Value::Object(
        rec1.snapshot()
            .last()
            .and_then(|e| e.result.clone())
            .expect("compress strip result"),
    ))
    .expect("deserialize compress strip");
    assert!(!comp_strip_batch.items[0].kept_original);
    assert_file_exif_state(
        Path::new(&comp_strip_batch.items[0].output_path),
        false,
        "compress strip_metadata=true",
    );

    // 2. Compress batch job with strip_metadata: false (must preserve EXIF + GPS)
    let out_comp_keep = dir.path().join("compress_keep");
    let rec2 = Arc::new(RecordingEmitter::default());
    let mut opts2 = Map::new();
    opts2.insert("quality".to_string(), Value::from(80));
    opts2.insert("strip_metadata".to_string(), Value::Bool(false));

    let h2 = queue
        .enqueue_with_runner(
            JobKind::Compress,
            JobPayload {
                inputs: vec![exif_fixture.to_string_lossy().into_owned()],
                output_dir: Some(out_comp_keep.to_string_lossy().into_owned()),
                options: opts2,
            },
            rec2.clone(),
            |ctx, payload| run_compress_job(ctx, payload, OutputConfig::default()),
        )
        .expect("enqueue compress keep");
    assert_eq!(
        wait_for_terminal(&queue, &h2.job_id, Duration::from_secs(10)).await,
        JobStatus::Completed
    );
    let comp_keep_batch: CompressBatchResult = serde_json::from_value(Value::Object(
        rec2.snapshot()
            .last()
            .and_then(|e| e.result.clone())
            .expect("compress keep result"),
    ))
    .expect("deserialize compress keep");
    assert_file_exif_state(
        Path::new(&comp_keep_batch.items[0].output_path),
        true,
        "compress strip_metadata=false",
    );

    // 3. Convert batch jobs (JPEG, PNG, WebP) with strip_metadata: true vs false
    for (fmt_str, can_preserve_exif) in [("jpeg", true), ("png", true), ("webp", false)] {
        let out_strip = dir.path().join(format!("convert_{fmt_str}_strip"));
        let rec_s = Arc::new(RecordingEmitter::default());
        let mut opts_s = Map::new();
        opts_s.insert("format".to_string(), Value::String(fmt_str.to_string()));
        opts_s.insert("strip_metadata".to_string(), Value::Bool(true));

        let hs = queue
            .enqueue_with_runner(
                JobKind::Convert,
                JobPayload {
                    inputs: vec![exif_fixture.to_string_lossy().into_owned()],
                    output_dir: Some(out_strip.to_string_lossy().into_owned()),
                    options: opts_s,
                },
                rec_s.clone(),
                |ctx, payload| run_convert_job(ctx, payload, OutputConfig::default()),
            )
            .expect("enqueue convert strip");
        assert_eq!(
            wait_for_terminal(&queue, &hs.job_id, Duration::from_secs(10)).await,
            JobStatus::Completed
        );
        let batch_s: ConvertBatchResult = serde_json::from_value(Value::Object(
            rec_s
                .snapshot()
                .last()
                .and_then(|e| e.result.clone())
                .expect("convert strip result"),
        ))
        .expect("deserialize convert strip");
        assert_file_exif_state(
            Path::new(&batch_s.items[0].output_path),
            false,
            &format!("convert {fmt_str} strip_metadata=true"),
        );

        if can_preserve_exif {
            let out_keep = dir.path().join(format!("convert_{fmt_str}_keep"));
            let rec_k = Arc::new(RecordingEmitter::default());
            let mut opts_k = Map::new();
            opts_k.insert("format".to_string(), Value::String(fmt_str.to_string()));
            opts_k.insert("strip_metadata".to_string(), Value::Bool(false));

            let hk = queue
                .enqueue_with_runner(
                    JobKind::Convert,
                    JobPayload {
                        inputs: vec![exif_fixture.to_string_lossy().into_owned()],
                        output_dir: Some(out_keep.to_string_lossy().into_owned()),
                        options: opts_k,
                    },
                    rec_k.clone(),
                    |ctx, payload| run_convert_job(ctx, payload, OutputConfig::default()),
                )
                .expect("enqueue convert keep");
            assert_eq!(
                wait_for_terminal(&queue, &hk.job_id, Duration::from_secs(10)).await,
                JobStatus::Completed
            );
            let batch_k: ConvertBatchResult = serde_json::from_value(Value::Object(
                rec_k
                    .snapshot()
                    .last()
                    .and_then(|e| e.result.clone())
                    .expect("convert keep result"),
            ))
            .expect("deserialize convert keep");
            assert_file_exif_state(
                Path::new(&batch_k.items[0].output_path),
                true,
                &format!("convert {fmt_str} strip_metadata=false"),
            );
        }
    }

    assert_no_tmp_files(dir.path());
}
