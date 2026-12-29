use crate::model::error::AppError;
use crate::model::image::{ImageInfo, RgbColor};
use crate::services::file_ops::write_bytes_atomically;
use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{
    AnimationDecoder, ColorType, DynamicImage, ImageDecoder, ImageEncoder, ImageFormat,
    ImageReader, Limits, Rgb, RgbImage,
};
use ravif::{BitDepth, Encoder as AvifEncoder, Img, RGB8, RGBA8};
use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Maximum image dimension supported by `libwebp` (`16383x16383`).
pub const MAX_WEBP_DIMENSION: u32 = 16_383;

/// Maximum payload size of a single JPEG APP marker segment (`65535 - 2` length bytes).
const MAX_JPEG_MARKER_PAYLOAD: usize = 65_533;
/// JPEG APP2 ICC profile header (`"ICC_PROFILE\0"` + 1-byte seq + 1-byte count).
const JPEG_ICC_HEADER_PREFIX: &[u8] = b"ICC_PROFILE\0";
const JPEG_ICC_HEADER_LEN: usize = 14;
const MAX_JPEG_ICC_CHUNK_LEN: usize = MAX_JPEG_MARKER_PAYLOAD - JPEG_ICC_HEADER_LEN;
const JPEG_EXIF_PREFIX: &[u8] = b"Exif\0\0";

/// Optional raw metadata blocks extracted from the source decoder.
#[derive(Debug, Clone, Default)]
pub struct ExtractedMetadata {
    pub exif: Option<Vec<u8>>,
    pub icc_profile: Option<Vec<u8>>,
}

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

        let mut decoder = reader.into_decoder().map_err(|err| {
            AppError::ErrImageDecode(format!(
                "Failed to initialize {format} image decoder: {err}"
            ))
        })?;
        let (raw_w, raw_h) = decoder.dimensions();
        if raw_w == 0 || raw_h == 0 {
            return Err(AppError::ErrImageDecode(
                "Decoded image has zero width or height".to_string(),
            ));
        }
        validate_dimensions(raw_w, raw_h)?;
        let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);

        let mut decoded = DynamicImage::from_decoder(decoder).map_err(|err| {
            AppError::ErrImageDecode(format!("Failed to decode {format} image: {err}"))
        })?;
        if orientation != Orientation::NoTransforms {
            decoded.apply_orientation(orientation);
        }

        let width = decoded.width();
        let height = decoded.height();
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

fn orientation_swaps_axes(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

fn read_validated_dimensions(
    reader: ImageReader<std::io::BufReader<fs::File>>,
) -> Result<(u32, u32), AppError> {
    let mut decoder = reader.into_decoder().map_err(|err| {
        AppError::ErrImageDecode(format!("Failed to read image dimensions: {err}"))
    })?;
    let (raw_w, raw_h) = decoder.dimensions();
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let (width, height) = if orientation_swaps_axes(orientation) {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };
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
        &[
            b"exif-v1",
            path_str.as_bytes(),
            &size_buf,
            &mtime_buf,
            &dim_buf,
        ],
    );
    let h2 = fnv1a_64(
        0x8422_2325_cbf2_9ce4,
        &[
            &dim_buf,
            &mtime_buf,
            &size_buf,
            path_str.as_bytes(),
            b"exif-v1",
        ],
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

/// Normalizes any decoded [`DynamicImage`] (including 16-bit, 32-bit float, and grayscale inputs)
/// into canonical 8-bit sRGB (`ImageRgba8` when alpha is present, `ImageRgb8` otherwise).
pub fn normalize_to_srgb8(image: DynamicImage) -> DynamicImage {
    match image {
        DynamicImage::ImageRgb8(_) | DynamicImage::ImageRgba8(_) => image,
        other if other.color().has_alpha() => DynamicImage::ImageRgba8(other.to_rgba8()),
        other => DynamicImage::ImageRgb8(other.to_rgb8()),
    }
}

/// Converts a [`DynamicImage`] to 8-bit sRGB [`RgbImage`], compositing any alpha channel over
/// `fill` using standard Porter-Duff source-over blending so transparent areas never turn black.
pub fn flatten_to_rgb8(image: &DynamicImage, fill: RgbColor) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }

    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut rgb = RgbImage::new(width, height);

    for (dst, src) in rgb.pixels_mut().zip(rgba.pixels()) {
        let [r, g, b, a] = src.0;
        if a == 255 {
            *dst = Rgb([r, g, b]);
        } else if a == 0 {
            *dst = Rgb([fill.r, fill.g, fill.b]);
        } else {
            let alpha = u16::from(a);
            let inv = 255 - alpha;
            let out_r = ((u16::from(r) * alpha + u16::from(fill.r) * inv + 127) / 255) as u8;
            let out_g = ((u16::from(g) * alpha + u16::from(fill.g) * inv + 127) / 255) as u8;
            let out_b = ((u16::from(b) * alpha + u16::from(fill.b) * inv + 127) / 255) as u8;
            *dst = Rgb([out_r, out_g, out_b]);
        }
    }

    rgb
}

/// Returns `true` when `path` is a GIF containing more than one frame.
pub fn is_animated_gif(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(decoder) = GifDecoder::new(BufReader::new(file)) else {
        return false;
    };
    decoder.into_frames().take(2).count() > 1
}

/// Returns `true` when `path` is a TIFF (classic or BigTIFF) whose first IFD chains to a second IFD.
pub fn is_multipage_tiff(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };

    let mut header = [0u8; 8];
    if file.read_exact(&mut header).is_err() {
        return false;
    }

    let little_endian = match &header[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return false,
    };

    let read_u16 = |buf: [u8; 2]| -> u16 {
        if little_endian {
            u16::from_le_bytes(buf)
        } else {
            u16::from_be_bytes(buf)
        }
    };
    let read_u32 = |buf: [u8; 4]| -> u32 {
        if little_endian {
            u32::from_le_bytes(buf)
        } else {
            u32::from_be_bytes(buf)
        }
    };
    let read_u64 = |buf: [u8; 8]| -> u64 {
        if little_endian {
            u64::from_le_bytes(buf)
        } else {
            u64::from_be_bytes(buf)
        }
    };

    let magic = read_u16([header[2], header[3]]);
    match magic {
        // Classic TIFF: 4-byte IFD0 offset at bytes 4..8, 2-byte count + 12-byte entries + 4-byte next IFD.
        42 => {
            let ifd0_offset = u64::from(read_u32([header[4], header[5], header[6], header[7]]));
            if ifd0_offset == 0 || file.seek(SeekFrom::Start(ifd0_offset)).is_err() {
                return false;
            }
            let mut count_buf = [0u8; 2];
            if file.read_exact(&mut count_buf).is_err() {
                return false;
            }
            let entry_count = u64::from(read_u16(count_buf));
            let Some(entries_bytes) = entry_count.checked_mul(12) else {
                return false;
            };
            let Some(next_ifd_pos) = ifd0_offset
                .checked_add(2)
                .and_then(|v| v.checked_add(entries_bytes))
            else {
                return false;
            };
            if file.seek(SeekFrom::Start(next_ifd_pos)).is_err() {
                return false;
            }
            let mut next_buf = [0u8; 4];
            if file.read_exact(&mut next_buf).is_err() {
                return false;
            }
            read_u32(next_buf) != 0
        }
        // BigTIFF: 8-byte IFD0 offset at bytes 8..16, 8-byte count + 20-byte entries + 8-byte next IFD.
        43 => {
            let mut big_offset_buf = [0u8; 8];
            if file.read_exact(&mut big_offset_buf).is_err() {
                return false;
            }
            let ifd0_offset = read_u64(big_offset_buf);
            if ifd0_offset == 0 || file.seek(SeekFrom::Start(ifd0_offset)).is_err() {
                return false;
            }
            let mut count_buf = [0u8; 8];
            if file.read_exact(&mut count_buf).is_err() {
                return false;
            }
            let entry_count = read_u64(count_buf);
            let Some(entries_bytes) = entry_count.checked_mul(20) else {
                return false;
            };
            let Some(next_ifd_pos) = ifd0_offset
                .checked_add(8)
                .and_then(|v| v.checked_add(entries_bytes))
            else {
                return false;
            };
            if file.seek(SeekFrom::Start(next_ifd_pos)).is_err() {
                return false;
            }
            let mut next_buf = [0u8; 8];
            if file.read_exact(&mut next_buf).is_err() {
                return false;
            }
            read_u64(next_buf) != 0
        }
        _ => false,
    }
}

/// Encodes an 8-bit RGB image via `mozjpeg` (progressive, trellis quantization, 4:2:0 default).
pub fn encode_jpeg_mozjpeg(
    image: &DynamicImage,
    quality: u8,
    alpha_fill: RgbColor,
    strip_metadata: bool,
    metadata: &ExtractedMetadata,
) -> Result<Vec<u8>, AppError> {
    let rgb = flatten_to_rgb8(image, alpha_fill);
    let width = rgb.width() as usize;
    let height = rgb.height() as usize;
    if width == 0 || height == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot encode zero-sized JPEG image".to_string(),
        ));
    }

    let raw_pixels = rgb.as_raw();
    let exif = if strip_metadata {
        None
    } else {
        metadata.exif.as_deref()
    };
    let icc = if strip_metadata {
        None
    } else {
        metadata.icc_profile.as_deref()
    };

    let result =
        std::panic::catch_unwind(AssertUnwindSafe(move || -> Result<Vec<u8>, AppError> {
            let mut comp = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
            comp.set_size(width, height);
            comp.set_quality(f32::from(quality));
            comp.set_progressive_mode();
            comp.set_optimize_scans(true);

            let mut started = comp.start_compress(Vec::new()).map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to initialize MozJPEG encoder: {err}"))
            })?;

            if let Some(exif_data) = exif {
                write_jpeg_exif_marker(&mut started, exif_data);
            }
            if let Some(icc_data) = icc {
                write_jpeg_icc_markers(&mut started, icc_data);
            }

            started.write_scanlines(raw_pixels).map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to write MozJPEG scanlines: {err}"))
            })?;

            started.finish().map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to finalize MozJPEG stream: {err}"))
            })
        }));

    match result {
        Ok(encoded) => encoded,
        Err(_) => Err(AppError::ErrImageDecode(
            "MozJPEG encoder aborted with an internal codec error".to_string(),
        )),
    }
}

/// Encodes a valid lossless PNG quickly using fast DEFLATE compression without heavy `oxipng`
/// re-optimization (used by `/enhance` when no explicit `png_optimization_level` is requested).
pub fn encode_png_fast(image: &DynamicImage) -> Result<Vec<u8>, AppError> {
    let mut bytes = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, PngFilterType::Sub);
    if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        encoder
            .write_image(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                ColorType::Rgba8.into(),
            )
            .map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to encode fast PNG buffer: {err}"))
            })?;
    } else {
        let rgb = image.to_rgb8();
        encoder
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                ColorType::Rgb8.into(),
            )
            .map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to encode fast PNG buffer: {err}"))
            })?;
    }
    Ok(bytes)
}

/// Encodes and optimizes a lossless PNG buffer via `oxipng`.
pub fn encode_png_oxipng(
    image: &DynamicImage,
    optimization_level: u8,
    strip_metadata: bool,
    metadata: &ExtractedMetadata,
    source_png_bytes: Option<&[u8]>,
) -> Result<Vec<u8>, AppError> {
    let base_png = if let Some(original_png) = source_png_bytes {
        original_png.to_vec()
    } else {
        encode_unoptimized_png(image, strip_metadata, metadata)?
    };

    let mut opts = oxipng::Options::from_preset(optimization_level);
    opts.strip = if strip_metadata {
        oxipng::StripChunks::All
    } else {
        oxipng::StripChunks::None
    };

    oxipng::optimize_from_memory(&base_png, &opts).map_err(|err| {
        AppError::ErrImageDecode(format!("Failed to optimize PNG with oxipng: {err}"))
    })
}

/// Encodes an image to lossy or lossless WebP via `webp` (`libwebp`).
pub fn encode_webp_libwebp(
    image: &DynamicImage,
    quality: u8,
    lossless: bool,
) -> Result<Vec<u8>, AppError> {
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot encode zero-sized WebP image".to_string(),
        ));
    }
    if width > MAX_WEBP_DIMENSION || height > MAX_WEBP_DIMENSION {
        return Err(AppError::ErrValidation(format!(
            "WebP supports dimensions up to {MAX_WEBP_DIMENSION}x{MAX_WEBP_DIMENSION}, got {width}x{height}"
        )));
    }

    let has_alpha = image.color().has_alpha();
    let encoded = if has_alpha {
        let rgba = image.to_rgba8();
        let encoder = webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height());
        if lossless {
            encoder.encode_lossless().to_vec()
        } else {
            encoder.encode(f32::from(quality)).to_vec()
        }
    } else {
        let rgb = image.to_rgb8();
        let encoder = webp::Encoder::from_rgb(rgb.as_raw(), rgb.width(), rgb.height());
        if lossless {
            encoder.encode_lossless().to_vec()
        } else {
            encoder.encode(f32::from(quality)).to_vec()
        }
    };

    if encoded.is_empty() {
        return Err(AppError::ErrImageDecode(
            "WebP encoder produced an empty output buffer".to_string(),
        ));
    }

    Ok(encoded)
}

/// Encodes an image to AVIF via `ravif` (`rav1e`).
pub fn encode_avif_ravif(
    image: &DynamicImage,
    quality: u8,
    speed: u8,
) -> Result<Vec<u8>, AppError> {
    let width = image.width() as usize;
    let height = image.height() as usize;
    if width == 0 || height == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot encode zero-sized AVIF image".to_string(),
        ));
    }

    let encoder = AvifEncoder::new()
        .with_quality(f32::from(quality))
        .with_alpha_quality(f32::from(quality))
        .with_speed(speed)
        .with_num_threads(None)
        .with_bit_depth(BitDepth::Eight);

    let encoded = if image.color().has_alpha() {
        let rgba = match image.as_rgba8() {
            Some(buf) => Cow::Borrowed(buf),
            None => Cow::Owned(image.to_rgba8()),
        };
        let pixels: Vec<RGBA8> = rgba
            .as_raw()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| RGBA8::new(c[0], c[1], c[2], c[3]))
            .collect();
        encoder
            .encode_rgba(Img::new(pixels.as_slice(), width, height))
            .map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to encode AVIF image: {err}"))
            })?
    } else {
        let rgb = match image.as_rgb8() {
            Some(buf) => Cow::Borrowed(buf),
            None => Cow::Owned(image.to_rgb8()),
        };
        let pixels: Vec<RGB8> = rgb
            .as_raw()
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| RGB8::new(c[0], c[1], c[2]))
            .collect();
        encoder
            .encode_rgb(Img::new(pixels.as_slice(), width, height))
            .map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to encode AVIF image: {err}"))
            })?
    };

    Ok(encoded.avif_file)
}

fn encode_unoptimized_png(
    image: &DynamicImage,
    strip_metadata: bool,
    metadata: &ExtractedMetadata,
) -> Result<Vec<u8>, AppError> {
    let mut bytes = Vec::new();
    let mut encoder = PngEncoder::new(&mut bytes);
    if !strip_metadata && let Some(icc) = metadata.icc_profile.as_deref() {
        let _ = encoder.set_icc_profile(icc.to_vec());
    }

    if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        encoder
            .write_image(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                ColorType::Rgba8.into(),
            )
            .map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to encode PNG buffer: {err}"))
            })?;
    } else {
        let rgb = image.to_rgb8();
        encoder
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                ColorType::Rgb8.into(),
            )
            .map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to encode PNG buffer: {err}"))
            })?;
    }

    if !strip_metadata
        && let Some(exif_data) = metadata.exif.as_deref()
        && !exif_data.is_empty()
    {
        bytes = inject_png_exif_chunk(bytes, exif_data);
    }

    Ok(bytes)
}

fn write_jpeg_exif_marker(
    started: &mut mozjpeg::compress::CompressStarted<Vec<u8>>,
    exif_data: &[u8],
) {
    if exif_data.is_empty() {
        return;
    }

    let payload = if exif_data.starts_with(JPEG_EXIF_PREFIX) {
        exif_data.to_vec()
    } else {
        let mut buf = Vec::with_capacity(JPEG_EXIF_PREFIX.len() + exif_data.len());
        buf.extend_from_slice(JPEG_EXIF_PREFIX);
        buf.extend_from_slice(exif_data);
        buf
    };

    if payload.len() <= MAX_JPEG_MARKER_PAYLOAD {
        started.write_marker(mozjpeg::Marker::APP(1), &payload);
    }
}

fn write_jpeg_icc_markers(
    started: &mut mozjpeg::compress::CompressStarted<Vec<u8>>,
    icc_data: &[u8],
) {
    if icc_data.is_empty() {
        return;
    }

    let chunks: Vec<&[u8]> = icc_data.chunks(MAX_JPEG_ICC_CHUNK_LEN).collect();
    if chunks.len() > u8::MAX as usize {
        return;
    }
    let total = chunks.len() as u8;

    for (idx, chunk) in chunks.into_iter().enumerate() {
        let mut payload = Vec::with_capacity(JPEG_ICC_HEADER_LEN + chunk.len());
        payload.extend_from_slice(JPEG_ICC_HEADER_PREFIX);
        payload.push((idx + 1) as u8);
        payload.push(total);
        payload.extend_from_slice(chunk);
        started.write_marker(mozjpeg::Marker::APP(2), &payload);
    }
}

/// Inserts a valid PNG `eXIf` chunk immediately before the first `IDAT` chunk so decoders
/// reading header metadata inspect it before pixel decompression.
fn inject_png_exif_chunk(png_bytes: Vec<u8>, exif_data: &[u8]) -> Vec<u8> {
    const PNG_SIGNATURE_LEN: usize = 8;

    if png_bytes.len() < PNG_SIGNATURE_LEN + 12 {
        return png_bytes;
    }
    let Ok(chunk_len) = u32::try_from(exif_data.len()) else {
        return png_bytes;
    };

    let Some(insert_at) = find_png_chunk_offset(&png_bytes, b"IDAT") else {
        return png_bytes;
    };

    let chunk_type = b"eXIf";
    let crc = png_crc32(chunk_type, exif_data);

    let mut out = Vec::with_capacity(png_bytes.len() + 12 + exif_data.len());
    out.extend_from_slice(&png_bytes[..insert_at]);
    out.extend_from_slice(&chunk_len.to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(exif_data);
    out.extend_from_slice(&crc.to_be_bytes());
    out.extend_from_slice(&png_bytes[insert_at..]);
    out
}

fn find_png_chunk_offset(png_bytes: &[u8], target_type: &[u8; 4]) -> Option<usize> {
    let mut offset = 8usize;
    while offset + 12 <= png_bytes.len() {
        let len_bytes: [u8; 4] = png_bytes[offset..offset + 4].try_into().ok()?;
        let data_len = u32::from_be_bytes(len_bytes) as usize;
        let chunk_type = &png_bytes[offset + 4..offset + 8];
        if chunk_type == target_type {
            return Some(offset);
        }
        offset = offset.checked_add(12)?.checked_add(data_len)?;
    }
    None
}

fn png_crc32(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &byte in chunk_type.iter().chain(data.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xedb8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}
