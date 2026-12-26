use crate::features::remove_bg::composite::apply_background_mode;
use crate::features::remove_bg::dto::{MAX_EDGE_FEATHER_PX, RemoveBgMask, RemoveBgOptions};
use crate::model::error::AppError;
use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};

/// Alpha threshold at or above which a foreground pixel's RGB is treated as uncontaminated.
const CONFIDENT_FG_ALPHA: u8 = 245;

/// Number of anchored separable diffusion passes used to propagate clean foreground RGB into
/// wide semi-transparent boundary halos (12 passes of 5-tap diffusion reach ~24 px outward).
const DECONTAMINATE_PASSES: usize = 12;

/// Narrow inner border ring radius (in pixels inside `alpha >= CONFIDENT_FG_ALPHA`) eligible for
/// background-gated color despill. Everything deeper inside remains 100% untouched.
const INNER_DESPILL_RADIUS: usize = 4;

/// Number of anchored diffusion passes used to propagate exterior background RGB (`alpha == 0`)
/// inward across the narrow border ring for background-gated despill.
const BG_DIFFUSE_PASSES: usize = 6;

/// Minimum RGB Euclidean separation between interior foreground and exterior background required
/// before inner-rim despill activates (prevents touching e.g. red clothing against a red backdrop).
const MIN_FG_BG_SEPARATION: f32 = 45.0;

/// Maximum RGB distance from interior foreground below which an opaque rim pixel is already
/// considered clean foreground (protects skin tones and subtle shading).
const CLEAN_FG_DIST_THRESHOLD: f32 = 35.0;

/// Low-alpha tail gate thresholds: pixels at or below `ALPHA_TAIL_LOW` become fully transparent
/// (`0`), ramping smoothly up to `ALPHA_TAIL_HIGH` to remove faint outer background haze without
/// hardening fine hair strands.
const ALPHA_TAIL_LOW: u8 = 12;
const ALPHA_TAIL_HIGH: u8 = 28;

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
    let mut has_non_confident = false;
    for &a in alpha {
        if a >= CONFIDENT_FG_ALPHA {
            has_confident_fg = true;
        } else {
            has_non_confident = true;
        }
        if has_confident_fg && has_non_confident {
            break;
        }
    }

    if !has_confident_fg || !has_non_confident {
        return Ok(foreground.clone());
    }

    // Store premultiplied RGB + confidence weight per pixel: [r*w, g*w, b*w, w].
    let mut fg_field = vec![[0.0_f32; 4]; len];
    let mut bg_field = vec![[0.0_f32; 4]; len];
    let has_alpha = foreground.color().has_alpha();

    if has_alpha {
        let rgba = foreground.to_rgba8();
        let opaque_mask: Vec<bool> = rgba
            .pixels()
            .zip(alpha.iter())
            .map(|(px, &a)| a >= CONFIDENT_FG_ALPHA && px.0[3] > 0)
            .collect();
        let deep_interior = compute_deep_interior(&opaque_mask, width, height);

        for (idx, (pixel, &a)) in rgba.pixels().zip(alpha.iter()).enumerate() {
            if deep_interior[idx] {
                fg_field[idx] = [
                    f32::from(pixel.0[0]),
                    f32::from(pixel.0[1]),
                    f32::from(pixel.0[2]),
                    1.0,
                ];
            } else if a == 0 {
                bg_field[idx] = [
                    f32::from(pixel.0[0]),
                    f32::from(pixel.0[1]),
                    f32::from(pixel.0[2]),
                    1.0,
                ];
            }
        }
        diffuse_anchored_colors(
            &mut fg_field,
            &deep_interior,
            width,
            height,
            DECONTAMINATE_PASSES,
        );
        let bg_anchors: Vec<bool> = alpha.iter().map(|&a| a == 0).collect();
        diffuse_anchored_colors(&mut bg_field, &bg_anchors, width, height, BG_DIFFUSE_PASSES);

        let mut out = RgbaImage::new(foreground.width(), foreground.height());
        for (idx, ((dst, src_px), &a)) in out
            .pixels_mut()
            .zip(rgba.pixels())
            .zip(alpha.iter())
            .enumerate()
        {
            let rgb_px = [src_px.0[0], src_px.0[1], src_px.0[2]];
            if a > 0 && a < CONFIDENT_FG_ALPHA && fg_field[idx][3] > 1e-5 {
                let blended = blend_decontaminated_rgb(rgb_px, fg_field[idx], a);
                *dst = Rgba([blended[0], blended[1], blended[2], src_px.0[3]]);
            } else if opaque_mask[idx]
                && !deep_interior[idx]
                && fg_field[idx][3] > 1e-5
                && bg_field[idx][3] > 1e-5
            {
                let despilled = despill_inner_rim_rgb(rgb_px, fg_field[idx], bg_field[idx]);
                *dst = Rgba([despilled[0], despilled[1], despilled[2], src_px.0[3]]);
            } else {
                *dst = *src_px;
            }
        }
        Ok(DynamicImage::ImageRgba8(out))
    } else {
        let rgb = foreground.to_rgb8();
        let opaque_mask: Vec<bool> = alpha.iter().map(|&a| a >= CONFIDENT_FG_ALPHA).collect();
        let deep_interior = compute_deep_interior(&opaque_mask, width, height);

        for (idx, (pixel, &a)) in rgb.pixels().zip(alpha.iter()).enumerate() {
            if deep_interior[idx] {
                fg_field[idx] = [
                    f32::from(pixel.0[0]),
                    f32::from(pixel.0[1]),
                    f32::from(pixel.0[2]),
                    1.0,
                ];
            } else if a == 0 {
                bg_field[idx] = [
                    f32::from(pixel.0[0]),
                    f32::from(pixel.0[1]),
                    f32::from(pixel.0[2]),
                    1.0,
                ];
            }
        }
        diffuse_anchored_colors(
            &mut fg_field,
            &deep_interior,
            width,
            height,
            DECONTAMINATE_PASSES,
        );
        let bg_anchors: Vec<bool> = alpha.iter().map(|&a| a == 0).collect();
        diffuse_anchored_colors(&mut bg_field, &bg_anchors, width, height, BG_DIFFUSE_PASSES);

        let mut out = RgbImage::new(foreground.width(), foreground.height());
        for (idx, ((dst, src_px), &a)) in out
            .pixels_mut()
            .zip(rgb.pixels())
            .zip(alpha.iter())
            .enumerate()
        {
            if a > 0 && a < CONFIDENT_FG_ALPHA && fg_field[idx][3] > 1e-5 {
                *dst = Rgb(blend_decontaminated_rgb(src_px.0, fg_field[idx], a));
            } else if opaque_mask[idx]
                && !deep_interior[idx]
                && fg_field[idx][3] > 1e-5
                && bg_field[idx][3] > 1e-5
            {
                *dst = Rgb(despill_inner_rim_rgb(
                    src_px.0,
                    fg_field[idx],
                    bg_field[idx],
                ));
            } else {
                *dst = *src_px;
            }
        }
        Ok(DynamicImage::ImageRgb8(out))
    }
}

/// Gently suppresses faint outer background alpha spillover (`<= ALPHA_TAIL_LOW` -> `0`, smooth
/// linear ramp through `ALPHA_TAIL_HIGH`) while leaving `>= ALPHA_TAIL_HIGH` untouched.
pub fn suppress_low_alpha_tail(mask: &RemoveBgMask) -> Result<RemoveBgMask, AppError> {
    if mask.is_all_background() || mask.is_all_foreground() {
        return Ok(mask.clone());
    }

    let low = f32::from(ALPHA_TAIL_LOW);
    let high = f32::from(ALPHA_TAIL_HIGH);
    let span = high - low;

    let out: Vec<u8> = mask
        .alpha()
        .iter()
        .map(|&a| {
            if a <= ALPHA_TAIL_LOW {
                0
            } else if a < ALPHA_TAIL_HIGH {
                (((f32::from(a) - low) / span) * high)
                    .clamp(0.0, high)
                    .round() as u8
            } else {
                a
            }
        })
        .collect();

    RemoveBgMask::from_alpha(mask.width(), mask.height(), out)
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
    let feathered_mask = if options.edge_feather_px > 0 {
        feather_mask(mask, options.edge_feather_px)?
    } else {
        mask.clone()
    };

    if options.edge_decontaminate {
        let refined_mask = suppress_low_alpha_tail(&feathered_mask)?;
        let decontaminated = decontaminate_foreground(foreground, &refined_mask)?;
        let composited = apply_background_mode(
            &decontaminated,
            &refined_mask,
            &options.background,
            custom_background,
        )?;
        Ok((refined_mask, composited))
    } else {
        let composited = apply_background_mode(
            foreground,
            &feathered_mask,
            &options.background,
            custom_background,
        )?;
        Ok((feathered_mask, composited))
    }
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

/// Erodes `opaque_mask` by a small radius (up to `INNER_DESPILL_RADIUS`) to separate the
/// untouched deep interior from the narrow outer rim. Out-of-bounds frame edges are treated as
/// opaque so subjects touching the canvas edge are not eroded there. Falls back to `opaque_mask`
/// if erosion would leave no interior anchors.
fn compute_deep_interior(opaque_mask: &[bool], width: usize, height: usize) -> Vec<bool> {
    let radius = INNER_DESPILL_RADIUS.min(width.min(height) / 8);
    if radius == 0 {
        return opaque_mask.to_vec();
    }

    let mut horiz = vec![false; opaque_mask.len()];
    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let mut all_opaque = true;
            let start = x.saturating_sub(radius);
            let end = (x + radius).min(width - 1);
            for sx in start..=end {
                if !opaque_mask[row + sx] {
                    all_opaque = false;
                    break;
                }
            }
            horiz[row + x] = all_opaque;
        }
    }

    let mut eroded = vec![false; opaque_mask.len()];
    let mut any_interior = false;
    for y in 0..height {
        let start = y.saturating_sub(radius);
        let end = (y + radius).min(height - 1);
        for x in 0..width {
            let mut all_opaque = true;
            for sy in start..=end {
                if !horiz[sy * width + x] {
                    all_opaque = false;
                    break;
                }
            }
            eroded[y * width + x] = all_opaque;
            if all_opaque {
                any_interior = true;
            }
        }
    }

    if any_interior {
        eroded
    } else {
        opaque_mask.to_vec()
    }
}

/// Runs anchored separable `[1, 4, 6, 4, 1] / 16` diffusion passes so anchored pixel colors
/// propagate smoothly into neighboring pixels without blurring the anchor region.
fn diffuse_anchored_colors(
    field: &mut [[f32; 4]],
    anchor_mask: &[bool],
    width: usize,
    height: usize,
    passes: usize,
) {
    const WEIGHTS: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
    let anchors: Vec<Option<[f32; 4]>> = field
        .iter()
        .zip(anchor_mask.iter())
        .map(|(&cell, &is_anchor)| {
            if is_anchor && cell[3] > 0.0 {
                Some(cell)
            } else {
                None
            }
        })
        .collect();

    let mut scratch = vec![[0.0_f32; 4]; field.len()];

    for _ in 0..passes {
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
fn rgb_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    (dr * dr + dg * dg + db * db).sqrt()
}

/// Background-gated despill for opaque pixels inside the narrow outer rim: replaces backdrop color
/// bounce only when the rim pixel is much closer to the exterior background than to the deep
/// interior foreground, leaving skin tones and same-color clothing untouched.
#[inline]
fn despill_inner_rim_rgb(orig: [u8; 3], fg_cell: [f32; 4], bg_cell: [f32; 4]) -> [u8; 3] {
    let fg = [
        (fg_cell[0] / fg_cell[3]).clamp(0.0, 255.0),
        (fg_cell[1] / fg_cell[3]).clamp(0.0, 255.0),
        (fg_cell[2] / fg_cell[3]).clamp(0.0, 255.0),
    ];
    let bg = [
        (bg_cell[0] / bg_cell[3]).clamp(0.0, 255.0),
        (bg_cell[1] / bg_cell[3]).clamp(0.0, 255.0),
        (bg_cell[2] / bg_cell[3]).clamp(0.0, 255.0),
    ];

    if rgb_distance(fg, bg) < MIN_FG_BG_SEPARATION {
        return orig;
    }

    let px = [f32::from(orig[0]), f32::from(orig[1]), f32::from(orig[2])];
    let d_fg = rgb_distance(px, fg);
    if d_fg <= CLEAN_FG_DIST_THRESHOLD {
        return orig;
    }

    let d_bg = rgb_distance(px, bg);
    let denom = d_fg + d_bg;
    if denom <= 1e-5 {
        return orig;
    }

    let bg_closeness = d_fg / denom;
    let t = ((bg_closeness - 0.35) / 0.25).clamp(0.0, 1.0);
    if t <= 0.0 {
        return orig;
    }
    let keep = 1.0 - t;

    [
        (px[0] * keep + fg[0] * t).clamp(0.0, 255.0).round() as u8,
        (px[1] * keep + fg[1] * t).clamp(0.0, 255.0).round() as u8,
        (px[2] * keep + fg[2] * t).clamp(0.0, 255.0).round() as u8,
    ]
}

#[inline]
fn blend_decontaminated_rgb(orig: [u8; 3], field_cell: [f32; 4], alpha: u8) -> [u8; 3] {
    let inv_w = 1.0 / field_cell[3];
    let est_r = (field_cell[0] * inv_w).clamp(0.0, 255.0);
    let est_g = (field_cell[1] * inv_w).clamp(0.0, 255.0);
    let est_b = (field_cell[2] * inv_w).clamp(0.0, 255.0);

    // Quartic falloff aggressively replaces background color spill across semi-transparent edge
    // pixels while smoothly converging to original RGB as alpha approaches CONFIDENT_FG_ALPHA.
    let norm_a = (f32::from(alpha) / f32::from(CONFIDENT_FG_ALPHA)).clamp(0.0, 1.0);
    let keep = norm_a.powi(4);
    let t = (1.0 - keep).clamp(0.0, 1.0);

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
