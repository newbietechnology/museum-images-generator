use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::{
    ColorType, DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Rgb, RgbImage, Rgba,
    RgbaImage,
};
use museum_image_generator_lib::features::compress::codecs::{ExtractedMetadata, encode_image};
use museum_image_generator_lib::features::compress::dto::{
    CompressBatchResult, CompressOptions, CompressPreset, CompressWarning, ResolvedCompressFormat,
};
use museum_image_generator_lib::features::compress::service::{
    compress_image, compress_to_memory, run_compress_job,
};
use museum_image_generator_lib::model::job::{JobKind, JobPayload, JobProgressEvent, JobStatus};
use museum_image_generator_lib::model::settings::{ConflictPolicy, OutputConfig};
use museum_image_generator_lib::services::job_queue::{JobQueue, ProgressEmitter};
use serde_json::{Map, Value};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-compress-{prefix}-{}", Uuid::new_v4()));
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

fn build_textured_rgb(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, y| {
        let r = ((x.wrapping_mul(37) ^ y.wrapping_mul(17)) & 0xff) as u8;
        let g = ((x.wrapping_mul(13).wrapping_add(y.wrapping_mul(29))) & 0xff) as u8;
        let b = (((x + y).wrapping_mul(7) ^ (x.wrapping_mul(y))) & 0xff) as u8;
        Rgb([r, g, b])
    })
}

fn build_textured_rgba(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        let r = ((x * 5 + y * 3) % 256) as u8;
        let g = ((x * 2 + y * 7) % 256) as u8;
        let b = ((x ^ y) % 256) as u8;
        let a = if (x + y) % 3 == 0 { 160 } else { 255 };
        Rgba([r, g, b, a])
    })
}

fn build_noisy_rgba(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        let mut h = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
        h ^= h >> 13;
        h = h.wrapping_mul(0xc2b2_ae3d);
        let r = (h & 0xff) as u8;
        let g = ((h >> 8) & 0xff) as u8;
        let b = ((h >> 16) & 0xff) as u8;
        let a = if (h >> 24) & 0x3 == 0 { 180 } else { 255 };
        Rgba([r, g, b, a])
    })
}

fn write_uncompressed_png(path: &Path, img: &RgbaImage) {
    let file = File::create(path).expect("create png");
    let encoder =
        PngEncoder::new_with_quality(file, CompressionType::Fast, PngFilterType::NoFilter);
    encoder
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            ColorType::Rgba8.into(),
        )
        .expect("write png");
}

/// Minimal valid little-endian TIFF EXIF block containing a recognizable GPS/camera payload.
fn sample_tiff_exif_payload() -> Vec<u8> {
    let mut tiff = Vec::new();
    // TIFF header: "II", magic 42, offset to IFD0 = 8
    tiff.extend_from_slice(b"II\x2a\x00\x08\x00\x00\x00");
    // IFD0: 1 entry -> ImageDescription (0x010E), ASCII (2), count 20, offset 26
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0x010Eu16.to_le_bytes());
    tiff.extend_from_slice(&2u16.to_le_bytes());
    tiff.extend_from_slice(&20u32.to_le_bytes());
    tiff.extend_from_slice(&26u32.to_le_bytes());
    // Next IFD offset = 0
    tiff.extend_from_slice(&0u32.to_le_bytes());
    // ASCII value (20 bytes including trailing NUL)
    tiff.extend_from_slice(b"GPS_SECRET_CAM_1234\0");
    tiff
}

fn write_jpeg_with_exif(path: &Path, rgb: &RgbImage, exif_tiff: &[u8]) {
    let mut comp = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    comp.set_size(rgb.width() as usize, rgb.height() as usize);
    comp.set_quality(90.0);
    let mut started = comp.start_compress(Vec::new()).expect("start mozjpeg");
    let mut app1 = Vec::with_capacity(6 + exif_tiff.len());
    app1.extend_from_slice(b"Exif\0\0");
    app1.extend_from_slice(exif_tiff);
    started.write_marker(mozjpeg::Marker::APP(1), &app1);
    started
        .write_scanlines(rgb.as_raw())
        .expect("write scanlines");
    let bytes = started.finish().expect("finish mozjpeg");
    fs::write(path, bytes).expect("write jpeg");
}

fn write_png_with_exif(path: &Path, rgb: &RgbImage, exif_tiff: &[u8]) {
    let mut bytes = Vec::new();
    let encoder = PngEncoder::new(&mut bytes);
    encoder
        .write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ColorType::Rgb8.into(),
        )
        .expect("encode png");

    // Insert eXIf chunk immediately before the first IDAT chunk.
    let mut insert_at = 8usize;
    while insert_at + 12 <= bytes.len() {
        let len =
            u32::from_be_bytes(bytes[insert_at..insert_at + 4].try_into().expect("len")) as usize;
        if &bytes[insert_at + 4..insert_at + 8] == b"IDAT" {
            break;
        }
        insert_at += 12 + len;
    }
    let chunk_type = b"eXIf";
    let mut crc: u32 = 0xffff_ffff;
    for &byte in chunk_type.iter().chain(exif_tiff.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xedb8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    crc = !crc;

    let mut out = Vec::new();
    out.extend_from_slice(&bytes[..insert_at]);
    out.extend_from_slice(&(exif_tiff.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(exif_tiff);
    out.extend_from_slice(&crc.to_be_bytes());
    out.extend_from_slice(&bytes[insert_at..]);

    fs::write(path, out).expect("write png with exif");
}

#[test]
fn options_validation_and_presets_work() {
    let balanced = CompressOptions::from_preset(CompressPreset::Balanced);
    assert_eq!(balanced.effective_quality(), 80);
    assert!(!balanced.effective_lossless());
    assert!(balanced.validate().is_ok());

    let max_comp = CompressOptions::from_preset(CompressPreset::MaxCompression);
    assert_eq!(max_comp.effective_quality(), 60);
    assert!(!max_comp.effective_lossless());

    let lossless = CompressOptions::from_preset(CompressPreset::Lossless);
    assert_eq!(lossless.effective_quality(), 100);
    assert!(lossless.effective_lossless());

    let bad_quality = CompressOptions {
        quality: Some(0),
        ..Default::default()
    };
    assert_eq!(
        bad_quality.validate().expect_err("q=0 invalid").code(),
        "ErrValidation"
    );

    let bad_quality_high = CompressOptions {
        quality: Some(101),
        ..Default::default()
    };
    assert_eq!(
        bad_quality_high
            .validate()
            .expect_err("q=101 invalid")
            .code(),
        "ErrValidation"
    );

    let bad_dim = CompressOptions {
        max_dimension: Some(0),
        ..Default::default()
    };
    assert_eq!(
        bad_dim.validate().expect_err("dim=0 invalid").code(),
        "ErrValidation"
    );

    let bad_speed = CompressOptions {
        avif_speed: Some(11),
        ..Default::default()
    };
    assert_eq!(
        bad_speed.validate().expect_err("speed=11 invalid").code(),
        "ErrValidation"
    );

    let bad_png_level = CompressOptions {
        png_optimization_level: Some(7),
        ..Default::default()
    };
    assert_eq!(
        bad_png_level
            .validate()
            .expect_err("png level=7 invalid")
            .code(),
        "ErrValidation"
    );

    let bad_suffix = CompressOptions {
        suffix_pattern: Some("../escape".to_string()),
        ..Default::default()
    };
    assert_eq!(
        bad_suffix
            .validate()
            .expect_err("path traversal suffix invalid")
            .code(),
        "ErrValidation"
    );
}

#[test]
fn mozjpeg_encodes_valid_jpeg_and_quality_controls_size() {
    let dir = TempDirGuard::new("mozjpeg");
    let src = dir.path().join("photo.jpg");
    let rgb = build_textured_rgb(160, 120);
    // Write a high-quality JPEG source so same-format recompression at q92 and q40 shrinks it.
    let mut comp = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    comp.set_size(160, 120);
    comp.set_quality(99.0);
    let mut started = comp.start_compress(Vec::new()).expect("start");
    started.write_scanlines(rgb.as_raw()).expect("scanlines");
    let src_bytes = started.finish().expect("finish");
    fs::write(&src, &src_bytes).expect("save source jpg");

    let high_q = compress_to_memory(
        &src,
        &CompressOptions {
            quality: Some(92),
            ..Default::default()
        },
    )
    .expect("high quality jpeg");

    let low_q = compress_to_memory(
        &src,
        &CompressOptions {
            quality: Some(40),
            ..Default::default()
        },
    )
    .expect("low quality jpeg");

    assert_eq!(high_q.format, ResolvedCompressFormat::Jpeg);
    assert_eq!(low_q.format, ResolvedCompressFormat::Jpeg);
    assert!(
        low_q.compressed_size_bytes < high_q.compressed_size_bytes,
        "expected q40 ({}) < q92 ({})",
        low_q.compressed_size_bytes,
        high_q.compressed_size_bytes
    );

    let decoded = image::load_from_memory(&low_q.bytes).expect("decode mozjpeg output");
    assert_eq!(decoded.width(), 160);
    assert_eq!(decoded.height(), 120);
}

#[test]
fn oxipng_optimizes_png_losslessly() {
    let dir = TempDirGuard::new("oxipng");
    let src = dir.path().join("sprite.png");
    let rgba = build_textured_rgba(128, 128);
    write_uncompressed_png(&src, &rgba);

    let res = compress_to_memory(
        &src,
        &CompressOptions {
            preset: CompressPreset::Lossless,
            strip_metadata: true,
            ..Default::default()
        },
    )
    .expect("oxipng compress");

    assert_eq!(res.format, ResolvedCompressFormat::Png);
    assert!(
        res.compressed_size_bytes < res.original_size_bytes,
        "expected oxipng ({}) < fast png ({})",
        res.compressed_size_bytes,
        res.original_size_bytes
    );

    let decoded = image::load_from_memory(&res.bytes)
        .expect("decode oxipng output")
        .to_rgba8();
    assert_eq!(decoded.as_raw(), rgba.as_raw());
}

#[test]
fn webp_supports_lossy_and_lossless_modes() {
    let dir = TempDirGuard::new("webp");
    let src = dir.path().join("graphic.webp");
    let rgba = build_noisy_rgba(128, 96);
    let src_webp = webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height())
        .encode_lossless()
        .to_vec();
    fs::write(&src, &src_webp).expect("save lossless webp");

    let lossy = compress_to_memory(
        &src,
        &CompressOptions {
            quality: Some(55),
            lossless: Some(false),
            ..Default::default()
        },
    )
    .expect("lossy webp");

    let lossless = compress_to_memory(
        &src,
        &CompressOptions {
            preset: CompressPreset::Lossless,
            ..Default::default()
        },
    )
    .expect("lossless webp");

    assert_eq!(lossy.format, ResolvedCompressFormat::Webp);
    assert_eq!(lossless.format, ResolvedCompressFormat::Webp);
    assert!(
        lossy.compressed_size_bytes < lossless.compressed_size_bytes,
        "expected lossy ({}) < lossless ({})",
        lossy.compressed_size_bytes,
        lossless.compressed_size_bytes
    );

    let decoded_lossless = image::load_from_memory(&lossless.bytes)
        .expect("decode lossless webp")
        .to_rgba8();
    assert_eq!(decoded_lossless.as_raw(), rgba.as_raw());

    let decoded_lossy = image::load_from_memory(&lossy.bytes).expect("decode lossy webp");
    assert_eq!(decoded_lossy.width(), 128);
    assert_eq!(decoded_lossy.height(), 96);
}

#[test]
fn ravif_encodes_valid_avif_container_for_rgb_and_rgba() {
    let img_rgb = DynamicImage::ImageRgb8(build_textured_rgb(96, 64));

    let low = encode_image(
        &img_rgb,
        ResolvedCompressFormat::Avif,
        &CompressOptions {
            quality: Some(40),
            avif_speed: Some(9),
            ..Default::default()
        },
        &ExtractedMetadata::default(),
        None,
    )
    .expect("low quality avif");

    let high = encode_image(
        &img_rgb,
        ResolvedCompressFormat::Avif,
        &CompressOptions {
            quality: Some(92),
            avif_speed: Some(9),
            ..Default::default()
        },
        &ExtractedMetadata::default(),
        None,
    )
    .expect("high quality avif");

    assert!(low.len() > 32);
    assert_eq!(&low[4..8], b"ftyp");
    assert!(
        low[8..32].windows(4).any(|w| w == b"avif"),
        "AVIF ftyp box must declare avif brand"
    );
    assert!(low.len() < high.len());

    let img_rgba = DynamicImage::ImageRgba8(build_textured_rgba(64, 64));
    let alpha_avif = encode_image(
        &img_rgba,
        ResolvedCompressFormat::Avif,
        &CompressOptions {
            quality: Some(70),
            avif_speed: Some(9),
            ..Default::default()
        },
        &ExtractedMetadata::default(),
        None,
    )
    .expect("rgba avif");
    assert_eq!(&alpha_avif[4..8], b"ftyp");
}

#[test]
fn presets_and_quality_change_output_size_per_format() {
    let dir = TempDirGuard::new("presets-diff");

    // 1. JPEG: MaxCompression < Balanced and q30 < q90
    let jpg_path = dir.path().join("photo.jpg");
    let rgb = build_textured_rgb(160, 120);
    let mut comp = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    comp.set_size(160, 120);
    comp.set_quality(99.0);
    let mut started = comp.start_compress(Vec::new()).expect("start");
    started.write_scanlines(rgb.as_raw()).expect("scanlines");
    fs::write(&jpg_path, started.finish().expect("finish")).expect("write jpg");

    let jpg_max = compress_to_memory(
        &jpg_path,
        &CompressOptions::from_preset(CompressPreset::MaxCompression),
    )
    .expect("jpg max");
    let jpg_bal = compress_to_memory(
        &jpg_path,
        &CompressOptions::from_preset(CompressPreset::Balanced),
    )
    .expect("jpg bal");
    assert!(
        jpg_max.compressed_size_bytes < jpg_bal.compressed_size_bytes,
        "JPEG max ({}) must be smaller than balanced ({})",
        jpg_max.compressed_size_bytes,
        jpg_bal.compressed_size_bytes
    );

    // 2. PNG: lossy quantization (MaxCompression < Balanced) and Lossless pixel-exact
    let png_path = dir.path().join("noisy.png");
    let rgba = build_noisy_rgba(128, 96);
    write_uncompressed_png(&png_path, &rgba);

    let png_q30 = compress_to_memory(
        &png_path,
        &CompressOptions {
            preset: CompressPreset::Custom,
            quality: Some(30),
            lossless: Some(false),
            ..Default::default()
        },
    )
    .expect("png q30");
    let png_q90 = compress_to_memory(
        &png_path,
        &CompressOptions {
            preset: CompressPreset::Custom,
            quality: Some(90),
            lossless: Some(false),
            ..Default::default()
        },
    )
    .expect("png q90");
    let png_lossless = compress_to_memory(
        &png_path,
        &CompressOptions::from_preset(CompressPreset::Lossless),
    )
    .expect("png lossless");

    assert!(
        png_q30.compressed_size_bytes < png_q90.compressed_size_bytes,
        "PNG q30 ({}) must be smaller than q90 ({})",
        png_q30.compressed_size_bytes,
        png_q90.compressed_size_bytes
    );
    assert!(
        png_q90.compressed_size_bytes < png_lossless.compressed_size_bytes,
        "PNG lossy q90 ({}) must be smaller than lossless ({})",
        png_q90.compressed_size_bytes,
        png_lossless.compressed_size_bytes
    );
    let decoded_png_lossless = image::load_from_memory(&png_lossless.bytes)
        .expect("decode lossless png")
        .to_rgba8();
    assert_eq!(decoded_png_lossless.as_raw(), rgba.as_raw());

    // 3. WebP: MaxCompression < Balanced
    let webp_path = dir.path().join("noisy.webp");
    let webp_src = webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height())
        .encode_lossless()
        .to_vec();
    fs::write(&webp_path, &webp_src).expect("write webp");

    let webp_max = compress_to_memory(
        &webp_path,
        &CompressOptions::from_preset(CompressPreset::MaxCompression),
    )
    .expect("webp max");
    let webp_bal = compress_to_memory(
        &webp_path,
        &CompressOptions::from_preset(CompressPreset::Balanced),
    )
    .expect("webp bal");
    assert!(
        webp_max.compressed_size_bytes < webp_bal.compressed_size_bytes,
        "WebP max ({}) must be smaller than balanced ({})",
        webp_max.compressed_size_bytes,
        webp_bal.compressed_size_bytes
    );
}

#[test]
fn rejects_non_native_formats() {
    let dir = TempDirGuard::new("reject-bmp");
    let bmp_path = dir.path().join("legacy.bmp");
    build_textured_rgb(32, 32)
        .save(&bmp_path)
        .expect("save bmp");

    let err = compress_to_memory(&bmp_path, &CompressOptions::default())
        .expect_err("BMP must be rejected by same-format compress");
    assert_eq!(err.code(), "ErrValidation");
}

#[test]
fn strip_metadata_removes_or_preserves_exif_on_jpeg_and_png() {
    let dir = TempDirGuard::new("exif");
    let rgb = build_textured_rgb(80, 60);
    let exif_tiff = sample_tiff_exif_payload();

    // JPEG EXIF strip vs preserve
    let src_jpg = dir.path().join("camera.jpg");
    write_jpeg_with_exif(&src_jpg, &rgb, &exif_tiff);

    let stripped_jpg = compress_to_memory(
        &src_jpg,
        &CompressOptions {
            quality: Some(80),
            strip_metadata: true,
            ..Default::default()
        },
    )
    .expect("strip jpeg exif");
    assert!(
        !stripped_jpg
            .bytes
            .windows(b"GPS_SECRET_CAM_1234".len())
            .any(|w| w == b"GPS_SECRET_CAM_1234"),
        "stripped JPEG must not contain source EXIF payload"
    );
    let stripped_jpg_path = dir.path().join("stripped.jpg");
    fs::write(&stripped_jpg_path, &stripped_jpg.bytes).expect("write stripped jpg");
    let mut dec = ImageReader::open(&stripped_jpg_path)
        .expect("open stripped jpg")
        .with_guessed_format()
        .expect("guess format")
        .into_decoder()
        .expect("decoder");
    assert!(dec.exif_metadata().expect("read exif").is_none());

    let preserved_jpg = compress_to_memory(
        &src_jpg,
        &CompressOptions {
            quality: Some(80),
            strip_metadata: false,
            ..Default::default()
        },
    )
    .expect("preserve jpeg exif");
    let preserved_jpg_path = dir.path().join("preserved.jpg");
    fs::write(&preserved_jpg_path, &preserved_jpg.bytes).expect("write preserved jpg");
    let mut dec = ImageReader::open(&preserved_jpg_path)
        .expect("open preserved jpg")
        .with_guessed_format()
        .expect("guess format")
        .into_decoder()
        .expect("decoder");
    let kept_exif = dec
        .exif_metadata()
        .expect("read preserved exif")
        .expect("EXIF should be preserved when strip_metadata is false");
    assert!(
        kept_exif
            .windows(b"GPS_SECRET_CAM_1234".len())
            .any(|w| w == b"GPS_SECRET_CAM_1234")
    );

    // PNG EXIF strip vs preserve
    let src_png = dir.path().join("camera.png");
    write_png_with_exif(&src_png, &rgb, &exif_tiff);

    let stripped_png = compress_to_memory(
        &src_png,
        &CompressOptions {
            strip_metadata: true,
            ..Default::default()
        },
    )
    .expect("strip png exif");
    assert!(
        !stripped_png
            .bytes
            .windows(b"GPS_SECRET_CAM_1234".len())
            .any(|w| w == b"GPS_SECRET_CAM_1234"),
        "stripped PNG must not contain source EXIF payload"
    );
    let stripped_png_path = dir.path().join("stripped.png");
    fs::write(&stripped_png_path, &stripped_png.bytes).expect("write stripped png");
    let mut dec = ImageReader::open(&stripped_png_path)
        .expect("open stripped png")
        .with_guessed_format()
        .expect("guess format")
        .into_decoder()
        .expect("decoder");
    assert!(dec.exif_metadata().expect("read png exif").is_none());

    let preserved_png = compress_to_memory(
        &src_png,
        &CompressOptions {
            strip_metadata: false,
            ..Default::default()
        },
    )
    .expect("preserve png exif");
    let preserved_png_path = dir.path().join("preserved.png");
    fs::write(&preserved_png_path, &preserved_png.bytes).expect("write preserved png");
    let mut dec = ImageReader::open(&preserved_png_path)
        .expect("open preserved png")
        .with_guessed_format()
        .expect("guess format")
        .into_decoder()
        .expect("decoder");
    let kept_png_exif = dec
        .exif_metadata()
        .expect("read kept png exif")
        .expect("PNG EXIF should be preserved when strip_metadata is false");
    assert!(
        kept_png_exif
            .windows(b"GPS_SECRET_CAM_1234".len())
            .any(|w| w == b"GPS_SECRET_CAM_1234")
    );
}

#[test]
fn max_dimension_downscales_proportionally_and_never_upscales() {
    let dir = TempDirGuard::new("resize");
    let wide = dir.path().join("wide.png");
    build_textured_rgb(200, 100).save(&wide).expect("save wide");

    let resized = compress_to_memory(
        &wide,
        &CompressOptions {
            max_dimension: Some(100),
            ..Default::default()
        },
    )
    .expect("downscale");
    assert_eq!(resized.width, 100);
    assert_eq!(resized.height, 50);

    let small = dir.path().join("small.png");
    build_textured_rgb(64, 48).save(&small).expect("save small");

    let untouched = compress_to_memory(
        &small,
        &CompressOptions {
            max_dimension: Some(200),
            ..Default::default()
        },
    )
    .expect("no upscale");
    assert_eq!(untouched.width, 64);
    assert_eq!(untouched.height, 48);
}

#[test]
fn keeps_original_automatically_when_not_smaller() {
    let dir = TempDirGuard::new("keep-original");
    let src = dir.path().join("already-small.jpg");
    let rgb = build_textured_rgb(96, 96);

    // Encode a low-quality JPEG so re-encoding at q=100 is guaranteed to be larger.
    let mut comp = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    comp.set_size(96, 96);
    comp.set_quality(30.0);
    let mut started = comp.start_compress(Vec::new()).expect("start");
    started.write_scanlines(rgb.as_raw()).expect("scanlines");
    let original_bytes = started.finish().expect("finish");
    fs::write(&src, &original_bytes).expect("write small jpg");

    let kept = compress_image(
        &src,
        None,
        &CompressOptions {
            quality: Some(100),
            suffix_pattern: Some("_min".to_string()),
            conflict_policy: Some(ConflictPolicy::AutoRename),
            ..Default::default()
        },
        &OutputConfig::default(),
    )
    .expect("compress with always-on keep_original");

    assert!(kept.kept_original);
    assert!(
        kept.warnings
            .contains(&CompressWarning::OutputLargerThanOriginal)
    );
    assert_eq!(kept.compressed_size_bytes, original_bytes.len() as u64);
    assert_ne!(PathBuf::from(&kept.output_path), src);
    assert_eq!(
        fs::read(&kept.output_path).expect("read output"),
        original_bytes
    );
    assert_eq!(fs::read(&src).expect("source intact"), original_bytes);

    // Running again with AutoRename creates a numbered sibling instead of overwriting,
    // and still keeps the original bytes automatically.
    let second = compress_image(
        &src,
        None,
        &CompressOptions {
            quality: Some(100),
            suffix_pattern: Some("_min".to_string()),
            conflict_policy: Some(ConflictPolicy::AutoRename),
            ..Default::default()
        },
        &OutputConfig::default(),
    )
    .expect("second compress");
    assert!(second.kept_original);
    assert!(
        second
            .warnings
            .contains(&CompressWarning::OutputLargerThanOriginal)
    );
    assert!(second.output_path.ends_with("already-small_min (1).jpg"));
    assert_eq!(second.compressed_size_bytes, original_bytes.len() as u64);
}

#[tokio::test]
async fn run_compress_job_processes_batch_and_emits_telemetry() {
    let dir = TempDirGuard::new("batch-job");
    let out_dir = dir.path().join("out");

    let mut inputs = Vec::new();
    for idx in 0..3 {
        let p = dir.path().join(format!("item_{idx}.png"));
        let img = DynamicImage::ImageRgba8(build_textured_rgba(96, 96));
        img.save(&p).expect("save batch input");
        inputs.push(p.to_string_lossy().into_owned());
    }

    let queue = JobQueue::new(2);
    let recorder = Arc::new(RecordingEmitter::default());
    let emitter: Arc<dyn ProgressEmitter> = recorder.clone();

    let mut options = Map::new();
    options.insert("quality".to_string(), Value::from(75));
    options.insert("strip_metadata".to_string(), Value::Bool(true));

    let payload = JobPayload {
        inputs,
        output_dir: Some(out_dir.to_string_lossy().into_owned()),
        options,
    };

    let handle = queue
        .enqueue_with_runner(JobKind::Compress, payload, emitter, |ctx, job_payload| {
            run_compress_job(ctx, job_payload, OutputConfig::default())
        })
        .expect("enqueue compress job");

    let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(10)).await;
    assert_eq!(status, JobStatus::Completed);

    let events = recorder.snapshot();
    let last = events.last().expect("terminal event");
    assert_eq!(last.status, JobStatus::Completed);
    assert_eq!(last.item_index, 3);
    assert_eq!(last.item_total, 3);

    let result_map = last.result.clone().expect("result payload");
    let batch: CompressBatchResult =
        serde_json::from_value(Value::Object(result_map)).expect("deserialize batch result");

    assert_eq!(batch.processed_count, 3);
    assert_eq!(batch.skipped_count, 0);
    assert_eq!(batch.items.len(), 3);
    assert!(batch.total_compressed_bytes > 0);
    for item in &batch.items {
        assert_eq!(item.format, ResolvedCompressFormat::Png);
        assert!(Path::new(&item.output_path).is_file());
    }
}

#[test]
fn target_size_kb_validation_rejects_zero() {
    let options = CompressOptions {
        target_size_kb: Some(0),
        ..CompressOptions::default()
    };
    let err = options.validate().expect_err("0 KB target must fail");
    assert_eq!(err.code(), "ErrValidation");
}

#[test]
fn target_size_binary_search_meets_budget_within_five_iterations() {
    use museum_image_generator_lib::features::compress::target_size::{
        MAX_TARGET_SIZE_ITERATIONS, encode_to_target_size,
    };

    let dir = TempDirGuard::new("target-kb-hit");
    let src_path = dir.path().join("textured.jpg");
    let rgb = build_textured_rgb(384, 384);
    let dyn_img = DynamicImage::ImageRgb8(rgb.clone());
    let mut comp = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    comp.set_size(384, 384);
    comp.set_quality(98.0);
    let mut started = comp.start_compress(Vec::new()).expect("start");
    started.write_scanlines(rgb.as_raw()).expect("scanlines");
    fs::write(&src_path, started.finish().expect("finish")).expect("save textured jpg");

    // Pick a realistic JPEG target budget (25 KB) well below q=100 and above q=1.
    let target_kb = 25u32;
    let target_bytes = u64::from(target_kb) * 1024;
    let options = CompressOptions {
        target_size_kb: Some(target_kb),
        ..CompressOptions::default()
    };

    let direct = encode_to_target_size(
        &dyn_img,
        ResolvedCompressFormat::Jpeg,
        &options,
        &ExtractedMetadata::default(),
        None,
        target_bytes,
    )
    .expect("target size encode");
    assert!(direct.iterations >= 1 && direct.iterations <= MAX_TARGET_SIZE_ITERATIONS);
    assert!(direct.target_met, "25 KB target should be reachable");
    assert!(direct.bytes.len() as u64 <= target_bytes);
    assert!(direct.quality_used.is_some());

    // End-to-end via `compress_to_memory`
    let mem = compress_to_memory(&src_path, &options).expect("compress_to_memory target kb");
    assert!(mem.compressed_size_bytes <= target_bytes);
    assert!(mem.target_quality_used.is_some());
    assert!(
        !mem.warnings
            .contains(&CompressWarning::TargetSizeUnreachable)
    );
}

#[test]
fn target_size_binary_search_reports_unreachable_when_budget_too_small() {
    let dir = TempDirGuard::new("target-kb-unreachable");
    let src_path = dir.path().join("noisy.jpg");
    let noisy = DynamicImage::ImageRgba8(build_noisy_rgba(512, 512)).to_rgb8();
    let mut comp = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    comp.set_size(512, 512);
    comp.set_quality(95.0);
    let mut started = comp.start_compress(Vec::new()).expect("start");
    started.write_scanlines(noisy.as_raw()).expect("scanlines");
    fs::write(&src_path, started.finish().expect("finish")).expect("save noisy jpg");

    // 1 KB is unattainable for a 512x512 high-entropy image without resizing.
    let options = CompressOptions {
        target_size_kb: Some(1),
        ..CompressOptions::default()
    };

    let mem = compress_to_memory(&src_path, &options).expect("compress unreachable target");
    assert!(
        mem.warnings
            .contains(&CompressWarning::TargetSizeUnreachable)
    );
    assert_eq!(mem.target_quality_used, Some(1));
    assert!(mem.compressed_size_bytes > 1024);
}
