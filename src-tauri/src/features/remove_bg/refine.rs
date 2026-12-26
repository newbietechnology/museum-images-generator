use crate::features::remove_bg::composite::apply_background_mode;
use crate::features::remove_bg::dto::{MAX_EDGE_FEATHER_PX, RemoveBgMask, RemoveBgOptions};
use crate::model::error::AppError;
use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};

/// Alpha threshold at or above which a foreground pixel's RGB is treated as uncontaminated.
const CONFIDENT_FG_ALPHA: u8 = 240;

/// Number of anchored separable diffusion passes used to propagate clean foreground RGB into
/// semi-transparent boundary pixels during color decontamination.
const DECONTAMINATE_PASSES: usize = 4;

/// Applies separable Gaussian feathering (`0..=20` px) to a segmentation alpha mask (`FR-RB-04`).
///
/// - `radius_px == 0` returns a clone of `mask` unchanged.
/// - Uniform masks (all background or all foreground) are returned unchanged with zero distortion.
pub fn feather_mask(mask: &RemoveBgMask, radius_px: u8) -> Result<RemoveBgMask, AppError> {
    if radius_px > MAX_EDGE_FEATHER_PX {
        return Err(AppError::ErrValidation(format!(
            "edge_feather_px must be between 0 and {MAX_EDGE_FEATHER_PX}, got {radius_px}"
        )));
    }

    if radius_px == 0 || mask.is_all_background() || mask.is_all_foreground() {
        return Ok(mask.clone());
    }

    let width = mask.width() as usize;
    let height = mask.height() as usize;
    let radius = usize::from(radius_px);
    let kernel = build_gaussian_kernel(radius);
    let src = mask.alpha();

    let mut horiz = vec![0.0_f32; width * height];
    for y in 0..height {
        let row_offset = y * width;
        for x in 0..width {
            let mut sum = 0.0_f32;
            for (k_idx, &weight) in kernel.iter().enumerate() {
                let offset = k_idx as isize - radius as isize;
                let sx = clamp_index(x as isize + offset, width);
                sum += f32::from(src[row_offset + sx]) * weight;
            }
            horiz[row_offset + x] = sum;
        }
    }

    let mut out = vec![0u8; width * height];
    for y in 0..height {
        let row_offset = y * width;
        for x in 0..width {
            let mut sum = 0.0_f32;
            for (k_idx, &weight) in kernel.iter().enumerate() {
                let offset = k_idx as isize - radius as isize;
                let sy = clamp_index(y as isize + offset, height);
                sum += horiz[sy * width + x] * weight;
            }
            out[row_offset + x] = sum.clamp(0.0, 255.0).round() as u8;
        }
    }

    RemoveBgMask::from_alpha(mask.width(), mask.height(), out)
}

/// Reduces background color fringe/halos on semi-transparent boundary pixels (`0 < alpha < 240`)
/// by propagating nearby confident foreground RGB (`alpha >= 240`) outward into edge pixels
/// (`FR-RB-04`).
///
/// - Fully opaque interior pixels (`alpha >= 240`) are preserved at 100% original RGB fidelity.
/// - Uniform masks or masks without any confident foreground pixels return `foreground` unchanged.
pub fn decontaminate_foreground(
    foreground: &DynamicImage,
    mask: &RemoveBgMask,
) -> Result<DynamicImage, AppError> {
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

    if mask.is_all_background() || mask.is_all_foreground() {
        return Ok(foreground.clone());
    }

    let width = foreground.width() as usize;
    let height = foreground.height() as usize;
    let len = width * height;
    let alpha = mask.alpha();

    let mut has_confident_fg = false;
    let mut has_edge_pixels = false;
    for &a in alpha {
        if a >= CONFIDENT_FG_ALPHA {
            has_confident_fg = true;
        } else if a > 0 {
            has_edge_pixels = true;
        }
        if has_confident_fg && has_edge_pixels {
            break;
        }
    }

    if !has_confident_fg || !has_edge_pixels {
        return Ok(foreground.clone());
    }

    // Store premultiplied RGB + confidence weight per pixel: [r*w, g*w, b*w, w].
    let mut field = vec![[0.0_f32; 4]; len];
    let has_alpha = foreground.color().has_alpha();

    if has_alpha {
        let rgba = foreground.to_rgba8();
        for (idx, (pixel, &a)) in rgba.pixels().zip(alpha.iter()).enumerate() {
            if a >= CONFIDENT_FG_ALPHA && pixel.0[3] > 0 {
                field[idx] = [
                    f32::from(pixel.0[0]),
                    f32::from(pixel.0[1]),
                    f32::from(pixel.0[2]),
                    1.0,
                ];
            }
        }
        diffuse_confident_colors(&mut field, alpha, width, height);

        let mut out = RgbaImage::new(foreground.width(), foreground.height());
        for (idx, ((dst, src_px), &a)) in out
            .pixels_mut()
            .zip(rgba.pixels())
            .zip(alpha.iter())
            .enumerate()
        {
            if a > 0 && a < CONFIDENT_FG_ALPHA && field[idx][3] > 1e-5 {
                let blended = blend_decontaminated_rgb(
                    [src_px.0[0], src_px.0[1], src_px.0[2]],
                    field[idx],
                    a,
                );
                *dst = Rgba([blended[0], blended[1], blended[2], src_px.0[3]]);
            } else {
                *dst = *src_px;
            }
        }
        Ok(DynamicImage::ImageRgba8(out))
    } else {
        let rgb = foreground.to_rgb8();
        for (idx, (pixel, &a)) in rgb.pixels().zip(alpha.iter()).enumerate() {
            if a >= CONFIDENT_FG_ALPHA {
                field[idx] = [
                    f32::from(pixel.0[0]),
                    f32::from(pixel.0[1]),
                    f32::from(pixel.0[2]),
                    1.0,
                ];
            }
        }
        diffuse_confident_colors(&mut field, alpha, width, height);

        let mut out = RgbImage::new(foreground.width(), foreground.height());
        for (idx, ((dst, src_px), &a)) in out
            .pixels_mut()
            .zip(rgb.pixels())
            .zip(alpha.iter())
            .enumerate()
        {
            if a > 0 && a < CONFIDENT_FG_ALPHA && field[idx][3] > 1e-5 {
                *dst = Rgb(blend_decontaminated_rgb(src_px.0, field[idx], a));
            } else {
                *dst = *src_px;
            }
        }
        Ok(DynamicImage::ImageRgb8(out))
    }
}

/// Applies optional edge feathering & foreground color decontamination to an existing
/// [`RemoveBgMask`] and composites the result according to `options.background` (`FR-RB-04`).
///
/// This post-processing entry point operates purely on the decoded foreground image and cached
/// segmentation mask, allowing live preview updates without re-running ONNX neural network
/// inference.
pub fn refine_and_composite(
    foreground: &DynamicImage,
    mask: &RemoveBgMask,
    options: &RemoveBgOptions,
    custom_background: Option<&DynamicImage>,
) -> Result<(RemoveBgMask, DynamicImage), AppError> {
    let refined_mask = if options.edge_feather_px > 0 {
        feather_mask(mask, options.edge_feather_px)?
    } else {
        mask.clone()
    };

    let composited = if options.edge_decontaminate {
        let decontaminated = decontaminate_foreground(foreground, &refined_mask)?;
        apply_background_mode(
            &decontaminated,
            &refined_mask,
            &options.background,
            custom_background,
        )?
    } else {
        apply_background_mode(
            foreground,
            &refined_mask,
            &options.background,
            custom_background,
        )?
    };

    Ok((refined_mask, composited))
}

fn build_gaussian_kernel(radius: usize) -> Vec<f32> {
    let sigma = ((radius as f32) * 0.5).max(0.5);
    let two_sigma_sq = 2.0 * sigma * sigma;
    let len = radius * 2 + 1;
    let mut kernel = Vec::with_capacity(len);
    let mut sum = 0.0_f32;

    for i in 0..len {
        let d = (i as isize - radius as isize) as f32;
        let w = (-(d * d) / two_sigma_sq).exp();
        kernel.push(w);
        sum += w;
    }

    if sum > 0.0 {
        for w in &mut kernel {
            *w /= sum;
        }
    }
    kernel
}

/// Runs anchored separable `[1, 4, 6, 4, 1] / 16` diffusion passes so confident foreground colors
/// propagate smoothly into nearby semi-transparent edge pixels without blurring confident interior
/// pixels.
fn diffuse_confident_colors(field: &mut [[f32; 4]], alpha: &[u8], width: usize, height: usize) {
    const WEIGHTS: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
    let anchors: Vec<Option<[f32; 4]>> = field
        .iter()
        .zip(alpha.iter())
        .map(|(&cell, &a)| {
            if a >= CONFIDENT_FG_ALPHA && cell[3] > 0.0 {
                Some(cell)
            } else {
                None
            }
        })
        .collect();

    let mut scratch = vec![[0.0_f32; 4]; field.len()];

    for _ in 0..DECONTAMINATE_PASSES {
        // Horizontal pass
        for y in 0..height {
            let row = y * width;
            for x in 0..width {
                let mut acc = [0.0_f32; 4];
                for (k, &w) in WEIGHTS.iter().enumerate() {
                    let sx = clamp_index(x as isize + (k as isize - 2), width);
                    let cell = field[row + sx];
                    acc[0] += cell[0] * w;
                    acc[1] += cell[1] * w;
                    acc[2] += cell[2] * w;
                    acc[3] += cell[3] * w;
                }
                scratch[row + x] = acc;
            }
        }

        // Vertical pass
        for y in 0..height {
            let row = y * width;
            for x in 0..width {
                if let Some(anchor) = anchors[row + x] {
                    field[row + x] = anchor;
                    continue;
                }
                let mut acc = [0.0_f32; 4];
                for (k, &w) in WEIGHTS.iter().enumerate() {
                    let sy = clamp_index(y as isize + (k as isize - 2), height);
                    let cell = scratch[sy * width + x];
                    acc[0] += cell[0] * w;
                    acc[1] += cell[1] * w;
                    acc[2] += cell[2] * w;
                    acc[3] += cell[3] * w;
                }
                field[row + x] = acc;
            }
        }
    }
}

#[inline]
fn blend_decontaminated_rgb(orig: [u8; 3], field_cell: [f32; 4], alpha: u8) -> [u8; 3] {
    let inv_w = 1.0 / field_cell[3];
    let est_r = (field_cell[0] * inv_w).clamp(0.0, 255.0);
    let est_g = (field_cell[1] * inv_w).clamp(0.0, 255.0);
    let est_b = (field_cell[2] * inv_w).clamp(0.0, 255.0);

    // Quadratic falloff gives stronger color decontamination on heavily mixed edge pixels while
    // smoothly converging to original RGB as alpha approaches CONFIDENT_FG_ALPHA.
    let norm_a = (f32::from(alpha) / f32::from(CONFIDENT_FG_ALPHA)).clamp(0.0, 1.0);
    let t = (1.0 - norm_a * norm_a).clamp(0.0, 1.0);
    let keep = 1.0 - t;

    [
        (f32::from(orig[0]) * keep + est_r * t)
            .clamp(0.0, 255.0)
            .round() as u8,
        (f32::from(orig[1]) * keep + est_g * t)
            .clamp(0.0, 255.0)
            .round() as u8,
        (f32::from(orig[2]) * keep + est_b * t)
            .clamp(0.0, 255.0)
            .round() as u8,
    ]
}

#[inline]
fn clamp_index(idx: isize, len: usize) -> usize {
    if idx < 0 {
        0
    } else if (idx as usize) >= len {
        len - 1
    } else {
        idx as usize
    }
}
