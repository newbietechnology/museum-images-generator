use crate::features::compress::dto::{
    CompressOptions, MAX_COMPRESS_QUALITY, ResolvedCompressFormat,
};
use crate::model::error::AppError;
use crate::model::image::RgbColor;
pub use crate::services::image_ops::{
    ExtractedMetadata, MAX_WEBP_DIMENSION, encode_avif_ravif, encode_jpeg_mozjpeg,
    encode_png_oxipng, encode_webp_libwebp, flatten_to_rgb8,
};
use color_quant::NeuQuant;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};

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

/// Quantizes `image` into a reduced RGBA palette using `NeuQuant` so `oxipng` can pack it into a
/// compact indexed PNG (`PLTE` + optional `tRNS`).
fn quantize_for_lossy_png(image: &DynamicImage, quality: u8) -> DynamicImage {
    let rgba = image.to_rgba8();
    let colors = ((f32::from(quality) * 2.56).round() as usize).clamp(16, 256);
    let nq = NeuQuant::new(10, colors, rgba.as_raw());
    let palette = nq.color_map_rgba();

    let mut out = Vec::with_capacity(rgba.as_raw().len());
    for px in rgba.as_raw().as_chunks::<4>().0 {
        let idx = nq.index_of(px);
        let base = idx * 4;
        out.extend_from_slice(&palette[base..base + 4]);
    }

    let quantized = RgbaImage::from_raw(rgba.width(), rgba.height(), out)
        .expect("quantized RGBA buffer matches source dimensions");
    DynamicImage::ImageRgba8(quantized)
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
                RgbColor::default(),
                options.strip_metadata,
                metadata,
            )
        }
        ResolvedCompressFormat::Png => {
            if !lossless && quality < MAX_COMPRESS_QUALITY {
                let quantized = quantize_for_lossy_png(image, quality);
                encode_png_oxipng(
                    &quantized,
                    options.effective_png_level(),
                    options.strip_metadata,
                    metadata,
                    None,
                )
            } else {
                encode_png_oxipng(
                    image,
                    options.effective_png_level(),
                    options.strip_metadata,
                    metadata,
                    source_png_bytes,
                )
            }
        }
        ResolvedCompressFormat::Webp => encode_webp_libwebp(image, quality, lossless),
        ResolvedCompressFormat::Avif => {
            let avif_quality = if lossless { 100 } else { quality };
            encode_avif_ravif(image, avif_quality, options.effective_avif_speed())
        }
    }
}
