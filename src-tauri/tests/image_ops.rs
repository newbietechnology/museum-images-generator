use image::{ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::services::image_ops::{
    PreviewCache, SUPPORTED_IMAGE_FORMATS, supported_format_name,
};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("mig-image-ops-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_rgba_fixture(path: &Path, width: u32, height: u32, format: ImageFormat) {
    let mut img = RgbaImage::new(width, height);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = Rgba([(x % 255) as u8, (y % 255) as u8, 120, 180]);
    }
    img.save_with_format(path, format)
        .expect("save rgba fixture");
}

fn write_rgb_fixture(path: &Path, width: u32, height: u32, format: ImageFormat) {
    let mut img = RgbImage::new(width, height);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = Rgb([(x % 255) as u8, (y % 255) as u8, 200]);
    }
    img.save_with_format(path, format)
        .expect("save rgb fixture");
}

#[test]
fn supported_format_mapping_covers_all_eight_v1_formats() {
    assert_eq!(SUPPORTED_IMAGE_FORMATS.len(), 8);
    assert_eq!(supported_format_name(ImageFormat::Png), Some("png"));
    assert_eq!(supported_format_name(ImageFormat::Jpeg), Some("jpeg"));
    assert_eq!(supported_format_name(ImageFormat::WebP), Some("webp"));
    assert_eq!(supported_format_name(ImageFormat::Bmp), Some("bmp"));
    assert_eq!(supported_format_name(ImageFormat::Tiff), Some("tiff"));
    assert_eq!(supported_format_name(ImageFormat::Gif), Some("gif"));
    assert_eq!(supported_format_name(ImageFormat::Ico), Some("ico"));
    assert_eq!(supported_format_name(ImageFormat::Avif), Some("avif"));
    assert_eq!(supported_format_name(ImageFormat::Qoi), None);
}

#[test]
fn get_image_info_inspects_formats_downscales_and_preserves_alpha() {
    let dir = TempTestDir::new();
    let cache = PreviewCache::with_max_dimension(dir.path().join("previews"), 128);

    // Oversized RGBA PNG -> downscaled PNG preview preserving alpha.
    let png_path = dir.path().join("hero.png");
    write_rgba_fixture(&png_path, 400, 200, ImageFormat::Png);

    let png_info = cache.get_image_info(&png_path).expect("inspect png");
    assert_eq!(png_info.width, 400);
    assert_eq!(png_info.height, 200);
    assert_eq!(png_info.format, "png");
    assert_eq!(
        png_info.size_bytes,
        fs::metadata(&png_path).expect("png metadata").len()
    );
    assert!(png_info.has_alpha);
    assert!(png_info.preview_path.ends_with(".png"));

    let preview_img = image::open(&png_info.preview_path).expect("open png preview");
    assert_eq!(preview_img.width(), 128);
    assert_eq!(preview_img.height(), 64);
    assert!(preview_img.color().has_alpha());

    // Opaque JPEG -> JPEG preview with matching JSON contract keys.
    let jpg_path = dir.path().join("photo.jpg");
    write_rgb_fixture(&jpg_path, 96, 64, ImageFormat::Jpeg);

    let jpg_info = cache.get_image_info(&jpg_path).expect("inspect jpeg");
    assert_eq!(jpg_info.width, 96);
    assert_eq!(jpg_info.height, 64);
    assert_eq!(jpg_info.format, "jpeg");
    assert!(!jpg_info.has_alpha);
    assert!(jpg_info.preview_path.ends_with(".jpg"));

    let serialized = serde_json::to_value(&jpg_info).expect("serialize ImageInfo");
    assert_eq!(serialized["width"], 96);
    assert_eq!(serialized["height"], 64);
    assert_eq!(serialized["format"], "jpeg");
    assert_eq!(serialized["has_alpha"], false);
    assert!(serialized["size_bytes"].as_u64().expect("size_bytes") > 0);
    assert_eq!(serialized["preview_path"], jpg_info.preview_path);

    // Additional v1.0 formats decode cleanly without crashing.
    let cases = [
        ("sample.webp", ImageFormat::WebP, "webp", 32, 24),
        ("sample.bmp", ImageFormat::Bmp, "bmp", 32, 24),
        ("sample.tiff", ImageFormat::Tiff, "tiff", 32, 24),
        ("sample.gif", ImageFormat::Gif, "gif", 32, 24),
        ("sample.ico", ImageFormat::Ico, "ico", 32, 32),
    ];
    for (name, format, expected_name, w, h) in cases {
        let p = dir.path().join(name);
        write_rgba_fixture(&p, w, h, format);
        let info = cache.get_image_info(&p).expect("inspect format");
        assert_eq!(info.format, expected_name);
        assert_eq!((info.width, info.height), (w, h));
        assert!(Path::new(&info.preview_path).is_file());
    }
}

#[test]
fn preview_cache_reuses_entry_on_hit_and_invalidates_when_source_changes() {
    let dir = TempTestDir::new();
    let cache = PreviewCache::with_max_dimension(dir.path().join("previews"), 100);
    let src = dir.path().join("cached.png");
    write_rgba_fixture(&src, 160, 80, ImageFormat::Png);

    let first = cache.get_image_info(&src).expect("first inspect");
    let second = cache
        .get_image_info(&src)
        .expect("second inspect (cache hit)");
    assert_eq!(first, second);

    // Overwrite source with different dimensions/bytes to trigger cache invalidation.
    write_rgba_fixture(&src, 240, 120, ImageFormat::Png);
    let updated = cache.get_image_info(&src).expect("inspect modified source");
    assert_eq!((updated.width, updated.height), (240, 120));
    assert_ne!(updated.preview_path, first.preview_path);
    assert!(Path::new(&updated.preview_path).is_file());
}

#[test]
fn get_image_info_rejects_empty_corrupt_missing_and_unsupported_inputs() {
    let dir = TempTestDir::new();
    let cache = PreviewCache::new(dir.path().join("previews"));

    assert!(matches!(
        cache.get_image_info(Path::new("")),
        Err(AppError::ErrValidation(_))
    ));
    assert!(matches!(
        cache.get_image_info(Path::new("bad\0path.png")),
        Err(AppError::ErrValidation(_))
    ));
    assert!(matches!(
        cache.get_image_info(&dir.path().join("missing.png")),
        Err(AppError::ErrImageDecode(_))
    ));
    assert!(matches!(
        cache.get_image_info(dir.path()),
        Err(AppError::ErrImageDecode(_))
    ));

    let empty_file = dir.path().join("empty.png");
    fs::write(&empty_file, b"").expect("write zero-byte file");
    assert!(matches!(
        cache.get_image_info(&empty_file),
        Err(AppError::ErrImageDecode(_))
    ));

    let corrupt_file = dir.path().join("corrupt.png");
    fs::write(&corrupt_file, b"\x89PNG\r\n\x1a\nnot-a-valid-chunk").expect("write corrupt png");
    assert!(matches!(
        cache.get_image_info(&corrupt_file),
        Err(AppError::ErrImageDecode(_))
    ));

    let unsupported_qoi = dir.path().join("unsupported.qoi");
    write_rgba_fixture(&unsupported_qoi, 16, 16, ImageFormat::Qoi);
    assert!(matches!(
        cache.get_image_info(&unsupported_qoi),
        Err(AppError::ErrImageDecode(_))
    ));
}

#[test]
fn get_image_info_applies_exif_orientation_on_miss_and_cache_hit() {
    use museum_image_generator_lib::services::image_ops::{ExtractedMetadata, encode_jpeg_mozjpeg};

    let dir = TempTestDir::new();
    let cache = PreviewCache::with_max_dimension(dir.path().join("previews"), 128);

    // Minimal little-endian TIFF EXIF block with Orientation tag (0x0112) = 6 (Rotate 90 CW).
    let exif_rotate_90: Vec<u8> = vec![
        b'I', b'I', 0x2A, 0x00, // Little-endian TIFF header
        0x08, 0x00, 0x00, 0x00, // Offset to IFD0 = 8
        0x01, 0x00, // 1 IFD entry
        0x12, 0x01, // Tag 0x0112 (Orientation)
        0x03, 0x00, // Type SHORT (3)
        0x01, 0x00, 0x00, 0x00, // Count = 1
        0x06, 0x00, 0x00, 0x00, // Value = 6 (Rotate90)
        0x00, 0x00, 0x00, 0x00, // Next IFD offset = 0
    ];

    // Raw 40x20 JPEG rotated 90 deg CW -> displayed/decoded dimensions must be 20x40.
    let raw_img = image::DynamicImage::ImageRgb8(RgbImage::from_pixel(40, 20, Rgb([120, 80, 40])));
    let metadata = ExtractedMetadata {
        exif: Some(exif_rotate_90),
        icc_profile: None,
    };
    let jpg_bytes = encode_jpeg_mozjpeg(&raw_img, 90, Default::default(), false, &metadata)
        .expect("encode exif jpeg");
    let jpg_path = dir.path().join("exif-rotated.jpg");
    fs::write(&jpg_path, jpg_bytes).expect("write exif jpeg");

    let miss_info = cache
        .get_image_info(&jpg_path)
        .expect("inspect exif jpeg (cache miss)");
    assert_eq!((miss_info.width, miss_info.height), (20, 40));

    let preview = image::open(&miss_info.preview_path).expect("open oriented preview");
    assert_eq!((preview.width(), preview.height()), (20, 40));

    let hit_info = cache
        .get_image_info(&jpg_path)
        .expect("inspect exif jpeg (cache hit)");
    assert_eq!((hit_info.width, hit_info.height), (20, 40));
    assert_eq!(hit_info.preview_path, miss_info.preview_path);
}
