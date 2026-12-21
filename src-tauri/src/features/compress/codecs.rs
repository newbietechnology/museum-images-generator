use crate::features::compress::dto::{CompressOptions, ResolvedCompressFormat, RgbColor};
use crate::model::error::AppError;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, ImageEncoder, Rgb, RgbImage};
use ravif::{Encoder as AvifEncoder, Img, RGB8, RGBA8};
use std::panic::AssertUnwindSafe;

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

/// Proportionally downscales `image` using `Lanczos3` so neither width nor height exceeds
/// `max_dimension`. Never upscales images that already fit within `max_dimension`.
pub fn resize_if_needed(image: &DynamicImage, max_dimension: Option<u32>) -> (DynamicImage, bool) {
    let Some(limit) = max_dimension else {
        return (image.clone(), false);
    };
    if limit == 0 || (image.width() <= limit && image.height() <= limit) {
        return (image.clone(), false);
    }
    (image.resize(limit, limit, FilterType::Lanczos3), true)
}

/// Converts a `DynamicImage` to 8-bit sRGB `RgbImage`, compositing any alpha channel over `fill`
/// using standard Porter-Duff source-over blending so transparent areas never turn black.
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

/// Encodes `image` into `format` using the dedicated production codec for `FR-CMP-01..03`.
pub fn encode_image(
    image: &DynamicImage,
    format: ResolvedCompressFormat,
    options: &CompressOptions,
    metadata: &ExtractedMetadata,
    source_png_bytes: Option<&[u8]>,
) -> Result<Vec<u8>, AppError> {
    let quality = options.effective_quality();
    let lossless = options.effective_lossless();

    match format {
        ResolvedCompressFormat::Jpeg => {
            let jpeg_quality = if lossless { 100 } else { quality };
            encode_jpeg_mozjpeg(
                image,
                jpeg_quality,
                options.alpha_fill_color,
                options.strip_metadata,
                metadata,
            )
        }
        ResolvedCompressFormat::Png => encode_png_oxipng(
            image,
            options.effective_png_level(),
            options.strip_metadata,
            metadata,
            source_png_bytes,
        ),
        ResolvedCompressFormat::Webp => encode_webp_libwebp(image, quality, lossless),
        ResolvedCompressFormat::Avif => {
            let avif_quality = if lossless { 100 } else { quality };
            encode_avif_ravif(image, avif_quality, options.effective_avif_speed())
        }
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
        .with_speed(speed);

    let encoded = if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        let pixels: Vec<RGBA8> = rgba
            .as_raw()
            .chunks_exact(4)
            .map(|c| RGBA8::new(c[0], c[1], c[2], c[3]))
            .collect();
        encoder
            .encode_rgba(Img::new(pixels.as_slice(), width, height))
            .map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to encode AVIF image: {err}"))
            })?
    } else {
        let rgb = image.to_rgb8();
        let pixels: Vec<RGB8> = rgb
            .as_raw()
            .chunks_exact(3)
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
