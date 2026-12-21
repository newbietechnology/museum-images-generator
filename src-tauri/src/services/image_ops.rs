use crate::model::error::AppError;
use crate::model::image::ImageInfo;
use crate::services::file_ops::write_bytes_atomically;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, ImageEncoder, ImageFormat, ImageReader, Limits};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Subdirectory inside `$APPCACHE` where downscaled UI previews are cached.
pub const PREVIEW_CACHE_SUBDIR: &str = "previews";

/// Default maximum width/height (in pixels) for cached workspace previews.
pub const DEFAULT_PREVIEW_MAX_DIMENSION: u32 = 1600;

/// Safety cap on decoded image width/height before allocating full pixel buffers.
pub const MAX_DECODE_DIMENSION: u32 = 32_768;

/// Safety cap on decoded pixel buffer allocations (512 MB).
pub const MAX_DECODE_ALLOC_BYTES: u64 = 512 * 1024 * 1024;

/// JPEG quality used for opaque cached previews.
const PREVIEW_JPEG_QUALITY: u8 = 85;

/// The 8 v1.0 supported raster input formats (`FR-CORE-01`).
pub const SUPPORTED_IMAGE_FORMATS: &[&str] =
    &["png", "jpeg", "webp", "bmp", "tiff", "gif", "ico", "avif"];

/// Disk-backed cache for downscaled workspace image previews under `$APPCACHE/previews/`.
#[derive(Debug, Clone)]
pub struct PreviewCache {
    cache_dir: PathBuf,
    max_dimension: u32,
}

impl PreviewCache {
    /// Creates a preview cache rooted at `cache_dir` using [`DEFAULT_PREVIEW_MAX_DIMENSION`].
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            max_dimension: DEFAULT_PREVIEW_MAX_DIMENSION,
        }
    }

    /// Creates a preview cache with an explicit maximum preview edge length (clamped to `>= 1`).
    pub fn with_max_dimension(cache_dir: PathBuf, max_dimension: u32) -> Self {
        Self {
            cache_dir,
            max_dimension: max_dimension.max(1),
        }
    }

    /// Returns the filesystem directory storing cached preview files.
    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Returns the configured maximum edge length for generated previews.
    pub fn max_dimension(&self) -> u32 {
        self.max_dimension
    }

    /// Inspects an image file at `path`, validates that it belongs to the 8 supported v1.0
    /// formats (`FR-CORE-01`), and returns metadata alongside a cached downscaled preview path.
    ///
    /// Cache entries are keyed by canonical source path, byte length, modified timestamp, and
    /// `max_dimension` so unchanged files reuse cached previews without full pixel decoding.
    pub fn get_image_info(&self, path: &Path) -> Result<ImageInfo, AppError> {
        validate_input_path(path)?;

        let metadata = fs::metadata(path).map_err(|err| {
            AppError::ErrImageDecode(format!("Failed to read image file metadata: {err}"))
        })?;

        if !metadata.is_file() {
            return Err(AppError::ErrImageDecode(
                "Target path is not a regular image file".to_string(),
            ));
        }

        let size_bytes = metadata.len();
        if size_bytes == 0 {
            return Err(AppError::ErrImageDecode(
                "Image file is empty (0 bytes)".to_string(),
            ));
        }

        let mtime_nanos = metadata
            .modified()
            .ok()
            .and_then(|ts| ts.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);

        let reader = open_validated_reader(path)?;
        let format = reader
            .format()
            .and_then(supported_format_name)
            .ok_or_else(|| {
                AppError::ErrImageDecode("Unsupported or unrecognized image format".to_string())
            })?;

        let key_path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let cache_key = compute_preview_key(&key_path, size_bytes, mtime_nanos, self.max_dimension);
        let cached_png = self.cache_dir.join(format!("{cache_key}.png"));
        let cached_jpg = self.cache_dir.join(format!("{cache_key}.jpg"));

        if cached_png.is_file() {
            let (width, height) = read_validated_dimensions(reader)?;
            return Ok(ImageInfo {
                width,
                height,
                format: format.to_string(),
                size_bytes,
                has_alpha: true,
                preview_path: cached_png.to_string_lossy().into_owned(),
            });
        }

        if cached_jpg.is_file() {
            let (width, height) = read_validated_dimensions(reader)?;
            return Ok(ImageInfo {
                width,
                height,
                format: format.to_string(),
                size_bytes,
                has_alpha: false,
                preview_path: cached_jpg.to_string_lossy().into_owned(),
            });
        }

        let decoded = reader.decode().map_err(|err| {
            AppError::ErrImageDecode(format!("Failed to decode {format} image: {err}"))
        })?;

        let width = decoded.width();
        let height = decoded.height();
        if width == 0 || height == 0 {
            return Err(AppError::ErrImageDecode(
                "Decoded image has zero width or height".to_string(),
            ));
        }
        validate_dimensions(width, height)?;

        let has_alpha = decoded.color().has_alpha();
        let preview_image = downscale_if_needed(&decoded, self.max_dimension);
        let (preview_bytes, preview_path) = if has_alpha {
            (encode_preview_png(&preview_image)?, cached_png)
        } else {
            (encode_preview_jpeg(&preview_image)?, cached_jpg)
        };

        write_bytes_atomically(&preview_path, &preview_bytes)?;

        Ok(ImageInfo {
            width,
            height,
            format: format.to_string(),
            size_bytes,
            has_alpha,
            preview_path: preview_path.to_string_lossy().into_owned(),
        })
    }
}

/// Maps an [`ImageFormat`] to its canonical v1.0 lowercase identifier if supported (`FR-CORE-01`).
pub fn supported_format_name(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Png => Some("png"),
        ImageFormat::Jpeg => Some("jpeg"),
        ImageFormat::WebP => Some("webp"),
        ImageFormat::Bmp => Some("bmp"),
        ImageFormat::Tiff => Some("tiff"),
        ImageFormat::Gif => Some("gif"),
        ImageFormat::Ico => Some("ico"),
        ImageFormat::Avif => Some("avif"),
        _ => None,
    }
}

/// Validates that an input image path is non-empty and free of NUL bytes.
pub fn validate_input_path(path: &Path) -> Result<(), AppError> {
    let raw = path.as_os_str().to_string_lossy();
    if raw.trim().is_empty() {
        return Err(AppError::ErrValidation(
            "Image path must not be empty".to_string(),
        ));
    }
    if raw.contains('\0') {
        return Err(AppError::ErrValidation(
            "Image path contains an invalid null byte".to_string(),
        ));
    }
    Ok(())
}

/// Opens an [`ImageReader`] with guessed format and safety decode limits applied.
pub fn open_validated_reader(
    path: &Path,
) -> Result<ImageReader<std::io::BufReader<fs::File>>, AppError> {
    let mut reader = ImageReader::open(path)
        .map_err(|err| AppError::ErrImageDecode(format!("Failed to open image file: {err}")))?
        .with_guessed_format()
        .map_err(|err| {
            AppError::ErrImageDecode(format!("Failed to inspect image header: {err}"))
        })?;

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIMENSION);
    limits.max_image_height = Some(MAX_DECODE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    reader.limits(limits);

    Ok(reader)
}

fn read_validated_dimensions(
    reader: ImageReader<std::io::BufReader<fs::File>>,
) -> Result<(u32, u32), AppError> {
    let (width, height) = reader.into_dimensions().map_err(|err| {
        AppError::ErrImageDecode(format!("Failed to read image dimensions: {err}"))
    })?;
    if width == 0 || height == 0 {
        return Err(AppError::ErrImageDecode(
            "Image has zero width or height".to_string(),
        ));
    }
    validate_dimensions(width, height)?;
    Ok((width, height))
}

/// Validates that image dimensions are within [`MAX_DECODE_DIMENSION`].
pub fn validate_dimensions(width: u32, height: u32) -> Result<(), AppError> {
    if width > MAX_DECODE_DIMENSION || height > MAX_DECODE_DIMENSION {
        return Err(AppError::ErrImageDecode(format!(
            "Image dimensions {width}x{height} exceed maximum supported size of {MAX_DECODE_DIMENSION}px"
        )));
    }
    Ok(())
}

fn downscale_if_needed(image: &DynamicImage, max_dimension: u32) -> DynamicImage {
    if image.width() <= max_dimension && image.height() <= max_dimension {
        image.clone()
    } else {
        image.resize(max_dimension, max_dimension, FilterType::Triangle)
    }
}

fn encode_preview_png(image: &DynamicImage) -> Result<Vec<u8>, AppError> {
    let rgba = image.to_rgba8();
    let mut bytes = Vec::new();
    let encoder = PngEncoder::new(&mut bytes);
    encoder
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            ColorType::Rgba8.into(),
        )
        .map_err(|err| {
            AppError::ErrImageDecode(format!("Failed to encode PNG preview image: {err}"))
        })?;
    Ok(bytes)
}

fn encode_preview_jpeg(image: &DynamicImage) -> Result<Vec<u8>, AppError> {
    let rgb = image.to_rgb8();
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, PREVIEW_JPEG_QUALITY);
    encoder
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ColorType::Rgb8.into(),
        )
        .map_err(|err| {
            AppError::ErrImageDecode(format!("Failed to encode JPEG preview image: {err}"))
        })?;
    Ok(bytes)
}

/// Computes a deterministic 128-bit hex cache key (paired FNV-1a hashes) from source identity.
fn compute_preview_key(
    path: &Path,
    size_bytes: u64,
    mtime_nanos: u128,
    max_dimension: u32,
) -> String {
    let path_str = path.to_string_lossy();
    let size_buf = size_bytes.to_le_bytes();
    let mtime_buf = mtime_nanos.to_le_bytes();
    let dim_buf = max_dimension.to_le_bytes();

    let h1 = fnv1a_64(
        0xcbf2_9ce4_8422_2325,
        &[path_str.as_bytes(), &size_buf, &mtime_buf, &dim_buf],
    );
    let h2 = fnv1a_64(
        0x8422_2325_cbf2_9ce4,
        &[&dim_buf, &mtime_buf, &size_buf, path_str.as_bytes()],
    );

    format!("{h1:016x}{h2:016x}")
}

fn fnv1a_64(seed: u64, chunks: &[&[u8]]) -> u64 {
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = seed;
    for chunk in chunks {
        for &byte in *chunk {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}
