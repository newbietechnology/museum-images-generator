use crate::features::remove_bg::dto::{RemoveBgBackgroundMode, RemoveBgMask, RgbColor};
use crate::model::error::AppError;
use crate::services::image_ops::flatten_to_rgb8;
use image::imageops::{FilterType, crop_imm, resize};
use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};

/// Applies `mask` to `foreground`, producing a straight-alpha [`RgbaImage`].
///
/// If `foreground` already contains an alpha channel, source alpha and mask alpha are multiplied
/// so pre-existing transparent areas remain transparent.
pub fn composite_transparent(
    foreground: &DynamicImage,
    mask: &RemoveBgMask,
) -> Result<RgbaImage, AppError> {
    validate_dimensions_match(foreground, mask)?;

    let width = foreground.width();
    let height = foreground.height();
    let mut output = RgbaImage::new(width, height);

    if foreground.color().has_alpha() {
        let src = foreground.to_rgba8();
        for ((dst, pixel), &mask_a) in output
            .pixels_mut()
            .zip(src.pixels())
            .zip(mask.alpha().iter())
        {
            let [r, g, b, src_a] = pixel.0;
            let eff_a = combine_alpha(src_a, mask_a);
            *dst = Rgba([r, g, b, eff_a]);
        }
    } else {
        let src = foreground.to_rgb8();
        for ((dst, pixel), &mask_a) in output
            .pixels_mut()
            .zip(src.pixels())
            .zip(mask.alpha().iter())
        {
            let [r, g, b] = pixel.0;
            *dst = Rgba([r, g, b, mask_a]);
        }
    }

    Ok(output)
}

/// Composites `foreground` over a solid RGB color using `mask` via Porter-Duff source-over
/// blending without dark or white edge halos (`FR-RB-02`).
pub fn composite_solid_color(
    foreground: &DynamicImage,
    mask: &RemoveBgMask,
    bg_color: RgbColor,
) -> Result<RgbImage, AppError> {
    validate_dimensions_match(foreground, mask)?;

    let width = foreground.width();
    let height = foreground.height();
    let mut output = RgbImage::new(width, height);

    if foreground.color().has_alpha() {
        let src = foreground.to_rgba8();
        for ((dst, pixel), &mask_a) in output
            .pixels_mut()
            .zip(src.pixels())
            .zip(mask.alpha().iter())
        {
            let [r, g, b, src_a] = pixel.0;
            let eff_a = combine_alpha(src_a, mask_a);
            *dst = blend_over_rgb([r, g, b], eff_a, [bg_color.r, bg_color.g, bg_color.b]);
        }
    } else {
        let src = foreground.to_rgb8();
        for ((dst, pixel), &mask_a) in output
            .pixels_mut()
            .zip(src.pixels())
            .zip(mask.alpha().iter())
        {
            *dst = blend_over_rgb(pixel.0, mask_a, [bg_color.r, bg_color.g, bg_color.b]);
        }
    }

    Ok(output)
}

/// Scales `background` to fill `(target_width, target_height)` using centered cover-fit scaling
/// (aspect-ratio preserving without distortion, cropping symmetric overflow).
pub fn scale_background_cover(
    background: &DynamicImage,
    target_width: u32,
    target_height: u32,
) -> Result<RgbImage, AppError> {
    if target_width == 0 || target_height == 0 {
        return Err(AppError::ErrValidation(
            "Target compositing dimensions must be non-zero".to_string(),
        ));
    }

    let bg_width = background.width();
    let bg_height = background.height();
    if bg_width == 0 || bg_height == 0 {
        return Err(AppError::ErrImageDecode(
            "Custom background image has zero width or height".to_string(),
        ));
    }

    let flattened = flatten_to_rgb8(background, RgbColor::default());
    if bg_width == target_width && bg_height == target_height {
        return Ok(flattened);
    }

    let scale_x = f64::from(target_width) / f64::from(bg_width);
    let scale_y = f64::from(target_height) / f64::from(bg_height);
    let scale = scale_x.max(scale_y);

    let scaled_w = ((f64::from(bg_width) * scale).ceil() as u32).max(target_width);
    let scaled_h = ((f64::from(bg_height) * scale).ceil() as u32).max(target_height);

    let resized = resize(&flattened, scaled_w, scaled_h, FilterType::CatmullRom);
    let crop_x = (scaled_w - target_width) / 2;
    let crop_y = (scaled_h - target_height) / 2;

    Ok(crop_imm(&resized, crop_x, crop_y, target_width, target_height).to_image())
}

/// Composites `foreground` over `background` (scaled cover-fit centered to match foreground
/// dimensions) using `mask` (`FR-RB-02`).
pub fn composite_custom_image(
    foreground: &DynamicImage,
    mask: &RemoveBgMask,
    background: &DynamicImage,
) -> Result<RgbImage, AppError> {
    validate_dimensions_match(foreground, mask)?;

    let width = foreground.width();
    let height = foreground.height();
    let fitted_bg = scale_background_cover(background, width, height)?;
    let mut output = RgbImage::new(width, height);

    if foreground.color().has_alpha() {
        let src = foreground.to_rgba8();
        for (((dst, fg_px), bg_px), &mask_a) in output
            .pixels_mut()
            .zip(src.pixels())
            .zip(fitted_bg.pixels())
            .zip(mask.alpha().iter())
        {
            let [r, g, b, src_a] = fg_px.0;
            let eff_a = combine_alpha(src_a, mask_a);
            *dst = blend_over_rgb([r, g, b], eff_a, bg_px.0);
        }
    } else {
        let src = foreground.to_rgb8();
        for (((dst, fg_px), bg_px), &mask_a) in output
            .pixels_mut()
            .zip(src.pixels())
            .zip(fitted_bg.pixels())
            .zip(mask.alpha().iter())
        {
            *dst = blend_over_rgb(fg_px.0, mask_a, bg_px.0);
        }
    }

    Ok(output)
}

/// Applies the selected [`RemoveBgBackgroundMode`] to `foreground` and `mask`.
pub fn apply_background_mode(
    foreground: &DynamicImage,
    mask: &RemoveBgMask,
    mode: &RemoveBgBackgroundMode,
    custom_background: Option<&DynamicImage>,
) -> Result<DynamicImage, AppError> {
    match mode {
        RemoveBgBackgroundMode::Transparent => Ok(DynamicImage::ImageRgba8(composite_transparent(
            foreground, mask,
        )?)),
        RemoveBgBackgroundMode::SolidColor { color } => Ok(DynamicImage::ImageRgb8(
            composite_solid_color(foreground, mask, *color)?,
        )),
        RemoveBgBackgroundMode::CustomImage { .. } => {
            let bg = custom_background.ok_or_else(|| {
                AppError::ErrValidation(
                    "Custom background image must be loaded before compositing".to_string(),
                )
            })?;
            Ok(DynamicImage::ImageRgb8(composite_custom_image(
                foreground, mask, bg,
            )?))
        }
    }
}

fn validate_dimensions_match(
    foreground: &DynamicImage,
    mask: &RemoveBgMask,
) -> Result<(), AppError> {
    if foreground.width() == 0 || foreground.height() == 0 {
        return Err(AppError::ErrImageDecode(
            "Foreground image has zero width or height".to_string(),
        ));
    }
    if foreground.width() != mask.width() || foreground.height() != mask.height() {
        return Err(AppError::ErrValidation(format!(
            "Foreground dimensions {}x{} do not match segmentation mask dimensions {}x{}",
            foreground.width(),
            foreground.height(),
            mask.width(),
            mask.height()
        )));
    }
    Ok(())
}

#[inline]
fn combine_alpha(src_a: u8, mask_a: u8) -> u8 {
    if src_a == 255 {
        mask_a
    } else if src_a == 0 || mask_a == 0 {
        0
    } else {
        ((u16::from(src_a) * u16::from(mask_a) + 127) / 255) as u8
    }
}

#[inline]
fn blend_over_rgb(fg: [u8; 3], alpha: u8, bg: [u8; 3]) -> Rgb<u8> {
    if alpha == 255 {
        return Rgb(fg);
    }
    if alpha == 0 {
        return Rgb(bg);
    }

    let a = u16::from(alpha);
    let inv = 255 - a;
    let out_r = ((u16::from(fg[0]) * a + u16::from(bg[0]) * inv + 127) / 255) as u8;
    let out_g = ((u16::from(fg[1]) * a + u16::from(bg[1]) * inv + 127) / 255) as u8;
    let out_b = ((u16::from(fg[2]) * a + u16::from(bg[2]) * inv + 127) / 255) as u8;
    Rgb([out_r, out_g, out_b])
}
