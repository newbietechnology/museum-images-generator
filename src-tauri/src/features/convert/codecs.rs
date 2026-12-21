use crate::features::convert::dto::{ConvertFormat, ConvertOptions};
use crate::model::error::AppError;
use crate::model::image::RgbColor;
use crate::services::image_ops::{
    ExtractedMetadata, encode_avif_ravif, encode_jpeg_mozjpeg, encode_png_oxipng,
    encode_webp_libwebp, flatten_to_rgb8,
};
use image::codecs::bmp::BmpEncoder;
use image::codecs::gif::GifEncoder;
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::tiff::TiffEncoder;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, ExtendedColorType, Frame, ImageEncoder, RgbaImage};
use std::io::Cursor;

/// Encodes an 8-bit sRGB [`DynamicImage`] into the requested [`ConvertFormat`] (`FR-CNV-01..02`).
pub fn encode_converted_image(
    image: &DynamicImage,
    options: &ConvertOptions,
    metadata: &ExtractedMetadata,
) -> Result<Vec<u8>, AppError> {
    match options.format {
        ConvertFormat::Png => encode_png_oxipng(
            image,
            options.effective_png_level(),
            options.strip_metadata,
            metadata,
            None,
        ),
        ConvertFormat::Jpeg => encode_jpeg_mozjpeg(
            image,
            options.quality,
            options.alpha_fill_color,
            options.strip_metadata,
            metadata,
        ),
        ConvertFormat::Webp => encode_webp_libwebp(image, options.quality, options.lossless),
        ConvertFormat::Avif => {
            encode_avif_ravif(image, options.quality, options.effective_avif_speed())
        }
        ConvertFormat::Bmp => encode_bmp(image, options.alpha_fill_color),
        ConvertFormat::Tiff => encode_tiff(image),
        ConvertFormat::Ico => encode_ico(image, &options.normalized_ico_sizes()),
        ConvertFormat::Gif => encode_gif(image),
    }
}

/// Encodes an 8-bit 24-bit RGB BMP, flattening any alpha channel over `alpha_fill`.
pub fn encode_bmp(image: &DynamicImage, alpha_fill: RgbColor) -> Result<Vec<u8>, AppError> {
    let rgb = flatten_to_rgb8(image, alpha_fill);
    if rgb.width() == 0 || rgb.height() == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot encode zero-sized BMP image".to_string(),
        ));
    }

    let mut bytes = Vec::new();
    let mut encoder = BmpEncoder::new(&mut bytes);
    encoder
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|err| AppError::ErrImageDecode(format!("Failed to encode BMP image: {err}")))?;

    Ok(bytes)
}

/// Encodes an 8-bit sRGB TIFF preserving alpha when present.
pub fn encode_tiff(image: &DynamicImage) -> Result<Vec<u8>, AppError> {
    if image.width() == 0 || image.height() == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot encode zero-sized TIFF image".to_string(),
        ));
    }

    let mut bytes = Vec::new();
    let encoder = TiffEncoder::new(Cursor::new(&mut bytes));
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
                AppError::ErrImageDecode(format!("Failed to encode RGBA TIFF image: {err}"))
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
                AppError::ErrImageDecode(format!("Failed to encode RGB TIFF image: {err}"))
            })?;
    }

    Ok(bytes)
}

/// Encodes a single-frame GIF preserving transparency where present.
pub fn encode_gif(image: &DynamicImage) -> Result<Vec<u8>, AppError> {
    if image.width() == 0 || image.height() == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot encode zero-sized GIF image".to_string(),
        ));
    }

    let rgba = image.to_rgba8();
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new_with_speed(&mut bytes, 10);
        encoder.encode_frame(Frame::new(rgba)).map_err(|err| {
            AppError::ErrImageDecode(format!("Failed to encode GIF image: {err}"))
        })?;
    }

    Ok(bytes)
}

/// Encodes a multi-resolution Windows `.ico` file containing one PNG-compressed RGBA frame for
/// each requested icon dimension in `sizes`.
///
/// Non-square inputs are proportionally resized with `Lanczos3` and centered onto a transparent
/// `size x size` canvas so aspect ratio is preserved without distortion.
pub fn encode_ico(image: &DynamicImage, sizes: &[u32]) -> Result<Vec<u8>, AppError> {
    if image.width() == 0 || image.height() == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot encode zero-sized ICO image".to_string(),
        ));
    }
    if sizes.is_empty() {
        return Err(AppError::ErrValidation(
            "ICO conversion requires at least one target size".to_string(),
        ));
    }

    let mut frames = Vec::with_capacity(sizes.len());
    for &size in sizes {
        let square = render_square_padded_rgba(image, size);
        let frame = IcoFrame::as_png(square.as_raw(), size, size, ExtendedColorType::Rgba8)
            .map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to encode {size}x{size} ICO frame: {err}"))
            })?;
        frames.push(frame);
    }

    let mut bytes = Vec::new();
    let encoder = IcoEncoder::new(&mut bytes);
    encoder.encode_images(&frames).map_err(|err| {
        AppError::ErrImageDecode(format!("Failed to encode ICO container: {err}"))
    })?;

    Ok(bytes)
}

/// Proportionally scales `image` to fit within `size x size` and centers it onto a transparent
/// square RGBA canvas.
pub fn render_square_padded_rgba(image: &DynamicImage, size: u32) -> RgbaImage {
    if image.width() == size && image.height() == size {
        return image.to_rgba8();
    }

    let fitted = image.resize(size, size, FilterType::Lanczos3).to_rgba8();
    if fitted.width() == size && fitted.height() == size {
        return fitted;
    }

    let mut canvas = RgbaImage::new(size, size);
    let offset_x = (size.saturating_sub(fitted.width())) / 2;
    let offset_y = (size.saturating_sub(fitted.height())) / 2;

    for (x, y, pixel) in fitted.enumerate_pixels() {
        let dst_x = offset_x + x;
        let dst_y = offset_y + y;
        if dst_x < size && dst_y < size {
            canvas.put_pixel(dst_x, dst_y, *pixel);
        }
    }

    canvas
}
