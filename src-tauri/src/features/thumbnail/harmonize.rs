use crate::features::thumbnail::dto::{
    HARMONIZATION_MAX_STRENGTH, HARMONIZATION_MIN_STRENGTH, YtCanvasAspect, YtFaceBlendRect,
    YtFaceHarmonizationConfig, YtFacePlacement,
};
use crate::model::error::AppError;
use image::imageops::{FilterType, crop_imm, resize};
use image::{DynamicImage, Rgb, RgbImage, RgbaImage};
use rayon::prelude::*;

/// D65 reference white point for CIE XYZ <-> CIE L*a*b* conversion.
const D65_XN: f32 = 0.950_47;
const D65_YN: f32 = 1.000_00;
const D65_ZN: f32 = 1.088_83;
const LAB_DELTA: f32 = 6.0 / 29.0;
const LAB_DELTA_SQ_3: f32 = 3.0 * LAB_DELTA * LAB_DELTA;
const LAB_DELTA_CU: f32 = LAB_DELTA * LAB_DELTA * LAB_DELTA;

/// Summary CIE L*a*b* distribution statistics for a sampled image region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LabStats {
    pub mean: [f32; 3],
    pub std: [f32; 3],
    pub l_p10: f32,
    pub l_p90: f32,
}

/// Ambient color/exposure and directional key-light profile extracted from the background frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackgroundLightingProfile {
    pub ambient_lab: LabStats,
    pub key_light_from_left: bool,
    pub rim_tint_rgb: [f32; 3],
}

/// Converts an 8-bit sRGB triplet into CIE L*a*b* (D65 illuminant).
#[inline]
pub fn srgb_to_lab(r: u8, g: u8, b: u8) -> [f32; 3] {
    let rl = srgb_channel_to_linear(f32::from(r) / 255.0);
    let gl = srgb_channel_to_linear(f32::from(g) / 255.0);
    let bl = srgb_channel_to_linear(f32::from(b) / 255.0);

    let x = (0.412_456_4 * rl + 0.357_576_1 * gl + 0.180_437_5 * bl) / D65_XN;
    let y = (0.212_672_9 * rl + 0.715_152_2 * gl + 0.072_175_0 * bl) / D65_YN;
    let z = (0.019_333_9 * rl + 0.119_192 * gl + 0.950_304_1 * bl) / D65_ZN;

    let fx = lab_f(x);
    let fy = lab_f(y);
    let fz = lab_f(z);

    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Converts a CIE L*a*b* (D65) triplet back into clamped 8-bit sRGB.
#[inline]
pub fn lab_to_srgb(lab: [f32; 3]) -> [u8; 3] {
    let l = if lab[0].is_finite() {
        lab[0].clamp(0.0, 100.0)
    } else {
        50.0
    };
    let a = if lab[1].is_finite() {
        lab[1].clamp(-128.0, 127.0)
    } else {
        0.0
    };
    let b = if lab[2].is_finite() {
        lab[2].clamp(-128.0, 127.0)
    } else {
        0.0
    };

    let fy = (l + 16.0) / 116.0;
    let fx = fy + (a / 500.0);
    let fz = fy - (b / 200.0);

    let x = D65_XN * lab_f_inv(fx);
    let y = D65_YN * lab_f_inv(fy);
    let z = D65_ZN * lab_f_inv(fz);

    let rl = 3.240_454_2 * x - 1.537_138_5 * y - 0.498_531_4 * z;
    let gl = -0.969_266 * x + 1.876_010_8 * y + 0.041_556 * z;
    let bl = 0.055_643_4 * x - 0.204_025_9 * y + 1.057_225_2 * z;

    [
        (linear_to_srgb_channel(rl).clamp(0.0, 1.0) * 255.0).round() as u8,
        (linear_to_srgb_channel(gl).clamp(0.0, 1.0) * 255.0).round() as u8,
        (linear_to_srgb_channel(bl).clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

#[inline]
fn srgb_channel_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb_channel(c: f32) -> f32 {
    let clamped = c.max(0.0);
    if clamped <= 0.003_130_8 {
        clamped * 12.92
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn lab_f(t: f32) -> f32 {
    let safe = t.max(0.0);
    if safe > LAB_DELTA_CU {
        safe.cbrt()
    } else {
        safe / LAB_DELTA_SQ_3 + (4.0 / 29.0)
    }
}

#[inline]
fn lab_f_inv(t: f32) -> f32 {
    if t > LAB_DELTA {
        t * t * t
    } else {
        LAB_DELTA_SQ_3 * (t - 4.0 / 29.0)
    }
}

/// Samples ambient color temperature, luminance percentiles, and horizontal key-light direction
/// from `background` around the chosen `placement` region.
pub fn sample_background_lighting(
    background: &RgbImage,
    placement: YtFacePlacement,
) -> BackgroundLightingProfile {
    let (w, h) = background.dimensions();
    if w == 0 || h == 0 {
        return BackgroundLightingProfile {
            ambient_lab: LabStats {
                mean: [55.0, 0.0, 0.0],
                std: [15.0, 10.0, 10.0],
                l_p10: 35.0,
                l_p90: 75.0,
            },
            key_light_from_left: true,
            rim_tint_rgb: [255.0, 245.0, 230.0],
        };
    }

    let (x_start, x_end) = match placement {
        YtFacePlacement::Left => (0, (w / 2).max(1)),
        YtFacePlacement::Right => (w / 2, w),
        YtFacePlacement::Center => (w / 5, (w - w / 5).max(1)),
    };

    let step_x = (w / 128).max(1);
    let step_y = (h / 128).max(1);

    let mut sum = [0.0_f64; 3];
    let mut sum_sq = [0.0_f64; 3];
    let mut l_values: Vec<f32> = Vec::new();
    let mut region_count = 0_usize;

    let mut left_l_sum = 0.0_f64;
    let mut left_count = 0_usize;
    let mut right_l_sum = 0.0_f64;
    let mut right_count = 0_usize;
    let mut bright_samples: Vec<(f32, [f32; 3])> = Vec::new();

    let mid_x = w / 2;
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let px = background.get_pixel(x, y).0;
            let lab = srgb_to_lab(px[0], px[1], px[2]);

            if x < mid_x {
                left_l_sum += f64::from(lab[0]);
                left_count += 1;
            } else {
                right_l_sum += f64::from(lab[0]);
                right_count += 1;
            }

            if x >= x_start && x < x_end {
                for c in 0..3 {
                    let v = f64::from(lab[c]);
                    sum[c] += v;
                    sum_sq[c] += v * v;
                }
                l_values.push(lab[0]);
                region_count += 1;
            }

            bright_samples.push((
                lab[0],
                [f32::from(px[0]), f32::from(px[1]), f32::from(px[2])],
            ));
            x += step_x;
        }
        y += step_y;
    }

    let ambient_lab = finalize_lab_stats(sum, sum_sq, region_count, &mut l_values);
    let left_mean = if left_count > 0 {
        left_l_sum / (left_count as f64)
    } else {
        50.0
    };
    let right_mean = if right_count > 0 {
        right_l_sum / (right_count as f64)
    } else {
        50.0
    };
    let key_light_from_left = left_mean >= right_mean;

    // Sample top 15% brightest background pixels for a natural, desaturated rim-light tint.
    bright_samples.sort_by(|a, b| b.0.total_cmp(&a.0));
    let top_n = (bright_samples.len() / 7).max(1);
    let mut tint = [0.0_f32; 3];
    for (_, rgb) in bright_samples.iter().take(top_n) {
        tint[0] += rgb[0];
        tint[1] += rgb[1];
        tint[2] += rgb[2];
    }
    let inv_n = 1.0 / (top_n as f32);
    // Blend 65% toward pure white so rim-light never creates neon color fringes.
    let rim_tint_rgb = [
        (tint[0] * inv_n * 0.35 + 255.0 * 0.65).clamp(180.0, 255.0),
        (tint[1] * inv_n * 0.35 + 255.0 * 0.65).clamp(180.0, 255.0),
        (tint[2] * inv_n * 0.35 + 255.0 * 0.65).clamp(180.0, 255.0),
    ];

    BackgroundLightingProfile {
        ambient_lab,
        key_light_from_left,
        rim_tint_rgb,
    }
}

fn finalize_lab_stats(
    sum: [f64; 3],
    sum_sq: [f64; 3],
    count: usize,
    l_values: &mut [f32],
) -> LabStats {
    if count == 0 {
        return LabStats {
            mean: [55.0, 0.0, 0.0],
            std: [15.0, 10.0, 10.0],
            l_p10: 35.0,
            l_p90: 75.0,
        };
    }
    let n = count as f64;
    let mut mean = [0.0_f32; 3];
    let mut std = [0.0_f32; 3];
    for c in 0..3 {
        let m = sum[c] / n;
        let var = (sum_sq[c] / n - m * m).max(0.0);
        mean[c] = m as f32;
        std[c] = var.sqrt() as f32;
    }

    l_values.sort_by(|a, b| a.total_cmp(b));
    let len = l_values.len();
    let l_p10 = l_values[(len / 10).min(len - 1)];
    let l_p90 = l_values[((len * 9) / 10).min(len - 1)];

    LabStats {
        mean,
        std,
        l_p10,
        l_p90,
    }
}

/// Applies deterministic `0 GB` VRAM CIELAB / Reinhard color & exposure transfer, directional
/// silhouette rim-light, and `1–2 px` edge-decontaminated alpha refinement to `face_rgba` (`FR-YT-06`).
pub fn harmonize_face_rgba(
    face_rgba: &RgbaImage,
    background: &RgbImage,
    placement: YtFacePlacement,
    config: &YtFaceHarmonizationConfig,
) -> Result<RgbaImage, AppError> {
    let (w, h) = face_rgba.dimensions();
    if w == 0 || h == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot harmonize a zero-sized face cutout".to_string(),
        ));
    }

    let bg_profile = sample_background_lighting(background, placement);

    // Compute foreground CIELAB distribution strictly over confident portrait pixels.
    let mut fg_sum = [0.0_f64; 3];
    let mut fg_sum_sq = [0.0_f64; 3];
    let mut fg_l_values: Vec<f32> = Vec::new();
    let mut fg_count = 0usize;
    for px in face_rgba.pixels() {
        if px[3] >= 128 {
            let lab = srgb_to_lab(px[0], px[1], px[2]);
            for c in 0..3 {
                let v = f64::from(lab[c]);
                fg_sum[c] += v;
                fg_sum_sq[c] += v * v;
            }
            fg_l_values.push(lab[0]);
            fg_count += 1;
        }
    }

    if fg_count == 0 {
        return Ok(face_rgba.clone());
    }

    let fg_stats = finalize_lab_stats(fg_sum, fg_sum_sq, fg_count, &mut fg_l_values);
    let bg_stats = bg_profile.ambient_lab;

    let strength = config
        .color_strength
        .clamp(HARMONIZATION_MIN_STRENGTH, HARMONIZATION_MAX_STRENGTH);
    // Keep luminance shift slightly gentler than chromaticity shift to protect facial readability.
    let luma_strength = (strength * 0.72).clamp(0.30, 0.50);

    // Guard zero-variance / extreme-dark / extreme-neon backgrounds (Review Focus #5).
    let target_l_mean = bg_stats.mean[0].clamp(28.0, 82.0);
    let target_a_mean = fg_stats.mean[1] + (bg_stats.mean[1] - fg_stats.mean[1]).clamp(-26.0, 26.0);
    let target_b_mean = fg_stats.mean[2] + (bg_stats.mean[2] - fg_stats.mean[2]).clamp(-28.0, 28.0);
    let target_mean = [target_l_mean, target_a_mean, target_b_mean];

    let mut scale_ratios = [1.0_f32; 3];
    for (c, ratio) in scale_ratios.iter_mut().enumerate() {
        if fg_stats.std[c] > 1.0 && bg_stats.std[c] > 1.5 {
            *ratio = (bg_stats.std[c] / fg_stats.std[c]).clamp(0.60, 1.40);
        }
    }

    // Subtle shadow/highlight range compression/expansion based on background p10..p90 spread.
    let fg_span = (fg_stats.l_p90 - fg_stats.l_p10).max(8.0);
    let bg_span = (bg_stats.l_p90 - bg_stats.l_p10).clamp(18.0, 80.0);
    let contrast_ratio = if bg_stats.std[0] > 1.5 {
        (bg_span / fg_span).clamp(0.75, 1.30)
    } else {
        1.0
    };

    let width_usize = w as usize;
    let height_usize = h as usize;
    let src_raw = face_rgba.as_raw();
    let mut transferred = vec![0u8; src_raw.len()];

    transferred
        .par_chunks_exact_mut(width_usize * 4)
        .zip(src_raw.par_chunks_exact(width_usize * 4))
        .for_each(|(dst_row, src_row)| {
            for x in 0..width_usize {
                let idx = x * 4;
                let a = src_row[idx + 3];
                if a == 0 {
                    dst_row[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
                    continue;
                }
                let lab = srgb_to_lab(src_row[idx], src_row[idx + 1], src_row[idx + 2]);

                // Blended Reinhard transfer + shadow/highlight contrast matching on L*.
                let l_reinhard = (lab[0] - fg_stats.mean[0])
                    * (scale_ratios[0] * 0.5 + contrast_ratio * 0.5)
                    + target_mean[0];
                let a_reinhard = (lab[1] - fg_stats.mean[1]) * scale_ratios[1] + target_mean[1];
                let b_reinhard = (lab[2] - fg_stats.mean[2]) * scale_ratios[2] + target_mean[2];

                let out_lab = [
                    (lab[0] * (1.0 - luma_strength) + l_reinhard * luma_strength).clamp(0.0, 100.0),
                    lab[1] * (1.0 - strength) + a_reinhard * strength,
                    lab[2] * (1.0 - strength) + b_reinhard * strength,
                ];
                let rgb = lab_to_srgb(out_lab);
                dst_row[idx] = rgb[0];
                dst_row[idx + 1] = rgb[1];
                dst_row[idx + 2] = rgb[2];
                dst_row[idx + 3] = a;
            }
        });

    // Edge decontamination (clean semi-transparent border pixels using nearest confident interior RGB)
    // and subtle directional silhouette rim-light facing the sampled key light.
    let rim_strength = config.rim_light_strength.clamp(0.0, 0.5);
    let key_dir: isize = if bg_profile.key_light_from_left {
        -1
    } else {
        1
    };
    let rim_tint = bg_profile.rim_tint_rgb;
    let rim_band: isize = ((w.min(h) / 36).clamp(3, 8)) as isize;

    let pre_rim = transferred.clone();
    for y in 0..height_usize {
        for x in 0..width_usize {
            let idx = (y * width_usize + x) * 4;
            let a = pre_rim[idx + 3];
            if a == 0 {
                continue;
            }

            // Decontaminate semi-transparent outer fringe (1..235) from nearest confident neighbor.
            if a < 235
                && let Some(clean_rgb) =
                    sample_confident_neighbor_rgb(&pre_rim, width_usize, height_usize, x, y)
            {
                let blend = (1.0 - f32::from(a) / 235.0) * 0.75;
                for c in 0..3 {
                    let orig = f32::from(transferred[idx + c]);
                    transferred[idx + c] =
                        (orig * (1.0 - blend) + f32::from(clean_rgb[c]) * blend).round() as u8;
                }
            }

            // Directional rim-light on pixels whose key-light-facing side reaches silhouette transparency.
            if rim_strength > 0.0 && a >= 64 {
                let mut edge_weight = 0.0_f32;
                for step in 1..=rim_band {
                    let sx = (x as isize) + key_dir * step;
                    let outside_alpha = if sx < 0 || sx >= (width_usize as isize) {
                        0.0_f32
                    } else {
                        f32::from(pre_rim[(y * width_usize + sx as usize) * 4 + 3]) / 255.0
                    };
                    if outside_alpha < 0.35 {
                        let falloff = 1.0 - ((step - 1) as f32 / (rim_band as f32));
                        edge_weight = (1.0 - outside_alpha) * falloff;
                        break;
                    }
                }
                if edge_weight > 0.0 {
                    let mix = (edge_weight * rim_strength).clamp(0.0, 0.45);
                    for c in 0..3 {
                        let base = f32::from(transferred[idx + c]);
                        transferred[idx + c] = (base + (rim_tint[c] - base) * mix)
                            .clamp(0.0, 255.0)
                            .round() as u8;
                    }
                }
            }
        }
    }

    // Optional 1-2 px soft alpha edge feathering for seamless compositing.
    let feather_px = config.edge_feather_px.min(2) as usize;
    if feather_px > 0 && width_usize >= 3 && height_usize >= 3 {
        apply_alpha_box_feather(&mut transferred, width_usize, height_usize, feather_px);
    }

    RgbaImage::from_raw(w, h, transferred).ok_or_else(|| {
        AppError::ErrImageDecode("Failed to construct harmonized face RGBA image".to_string())
    })
}

fn sample_confident_neighbor_rgb(
    rgba: &[u8],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
) -> Option<[u8; 3]> {
    let mut sum = [0u32; 3];
    let mut count = 0u32;
    let y0 = y.saturating_sub(2);
    let y1 = (y + 2).min(height - 1);
    let x0 = x.saturating_sub(2);
    let x1 = (x + 2).min(width - 1);

    for ny in y0..=y1 {
        for nx in x0..=x1 {
            let idx = (ny * width + nx) * 4;
            if rgba[idx + 3] >= 235 {
                sum[0] += u32::from(rgba[idx]);
                sum[1] += u32::from(rgba[idx + 1]);
                sum[2] += u32::from(rgba[idx + 2]);
                count += 1;
            }
        }
    }

    Some([
        sum[0].checked_div(count)? as u8,
        sum[1].checked_div(count)? as u8,
        sum[2].checked_div(count)? as u8,
    ])
}

fn apply_alpha_box_feather(rgba: &mut [u8], width: usize, height: usize, radius: usize) {
    let len = width * height;
    let alpha_src: Vec<f32> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .take(len)
        .map(|px| f32::from(px[3]))
        .collect();

    let mut horiz = vec![0.0_f32; len];
    let denom = (radius * 2 + 1) as f32;
    let r_isize = radius as isize;
    let max_x = (width - 1) as isize;
    let max_y = (height - 1) as isize;

    horiz
        .par_chunks_exact_mut(width)
        .zip(alpha_src.par_chunks_exact(width))
        .for_each(|(dst_row, src_row)| {
            if src_row.iter().all(|&a| a == 0.0) {
                return;
            }
            for (x, dst) in dst_row.iter_mut().enumerate() {
                let mut sum = 0.0_f32;
                for d in -r_isize..=r_isize {
                    let sx = (x as isize + d).clamp(0, max_x) as usize;
                    sum += src_row[sx];
                }
                *dst = sum / denom;
            }
        });

    rgba.par_chunks_exact_mut(width * 4)
        .enumerate()
        .for_each(|(y, dst_row)| {
            let row = y * width;
            for x in 0..width {
                // Only soften near silhouette boundaries; keep fully transparent exterior at 0.
                let orig_a = alpha_src[row + x];
                if orig_a == 0.0 {
                    continue;
                }
                let mut sum = 0.0_f32;
                for d in -r_isize..=r_isize {
                    let sy = (y as isize + d).clamp(0, max_y) as usize;
                    sum += horiz[sy * width + x];
                }
                // Min with original alpha prevents outward bleed into transparent background.
                let feathered = (sum / denom).min(orig_a);
                dst_row[x * 4 + 3] = feathered.clamp(0.0, 255.0).round() as u8;
            }
        });
}

/// Computes the deterministic bottom-anchored placement rectangle for a face cutout on a canvas.
pub fn compute_face_blend_rect(
    canvas_w: u32,
    canvas_h: u32,
    face_w: u32,
    face_h: u32,
    placement: YtFacePlacement,
    height_fraction: f32,
) -> YtFaceBlendRect {
    let frac = height_fraction.clamp(0.40, 0.95);
    let safe_fw = face_w.max(1) as f32;
    let safe_fh = face_h.max(1) as f32;

    let mut target_h = ((canvas_h as f32) * frac).round().max(1.0);
    let mut target_w = (target_h * (safe_fw / safe_fh)).round().max(1.0);
    let max_w = ((canvas_w as f32) * 0.85).max(1.0);
    if target_w > max_w {
        let scale = max_w / target_w;
        target_w = max_w;
        target_h = (target_h * scale).round().max(1.0);
    }

    let rect_w = (target_w as u32).clamp(1, canvas_w);
    let rect_h = (target_h as u32).clamp(1, canvas_h);
    let margin_x = ((canvas_w as f32) * 0.04).round() as u32;
    let x = match placement {
        YtFacePlacement::Left => margin_x.min(canvas_w.saturating_sub(rect_w)),
        YtFacePlacement::Right => canvas_w.saturating_sub(rect_w).saturating_sub(margin_x),
        YtFacePlacement::Center => canvas_w.saturating_sub(rect_w) / 2,
    };
    let y = canvas_h.saturating_sub(rect_h);

    YtFaceBlendRect {
        x,
        y,
        width: rect_w,
        height: rect_h,
    }
}

/// Cover-crops `background` to exact `aspect` dimensions (`1280×720` or `720×1280`) and
/// alpha-composites `harmonized_face` at the computed [`YtFaceBlendRect`].
pub fn composite_harmonized_face(
    background: &DynamicImage,
    harmonized_face: &RgbaImage,
    aspect: YtCanvasAspect,
    placement: YtFacePlacement,
    height_fraction: f32,
) -> Result<(RgbImage, YtFaceBlendRect), AppError> {
    let rgb = background.to_rgb8();
    composite_harmonized_face_rgb(&rgb, harmonized_face, aspect, placement, height_fraction)
}

/// Same as [`composite_harmonized_face`] accepting an already-decoded [`RgbImage`] to avoid
/// redundant full-frame RGB conversions.
pub fn composite_harmonized_face_rgb(
    background: &RgbImage,
    harmonized_face: &RgbaImage,
    aspect: YtCanvasAspect,
    placement: YtFacePlacement,
    height_fraction: f32,
) -> Result<(RgbImage, YtFaceBlendRect), AppError> {
    if background.width() == 0 || background.height() == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot composite onto a zero-sized background image".to_string(),
        ));
    }
    if harmonized_face.width() == 0 || harmonized_face.height() == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot composite a zero-sized harmonized face cutout".to_string(),
        ));
    }

    let (canvas_w, canvas_h) = aspect.dimensions();
    let mut canvas = cover_resize_rgb(background, canvas_w, canvas_h);
    let rect = compute_face_blend_rect(
        canvas_w,
        canvas_h,
        harmonized_face.width(),
        harmonized_face.height(),
        placement,
        height_fraction,
    );

    let scaled_face =
        if harmonized_face.width() == rect.width && harmonized_face.height() == rect.height {
            harmonized_face.clone()
        } else {
            resize(
                harmonized_face,
                rect.width,
                rect.height,
                FilterType::Lanczos3,
            )
        };

    for fy in 0..rect.height {
        let cy = rect.y + fy;
        if cy >= canvas_h {
            continue;
        }
        for fx in 0..rect.width {
            let cx = rect.x + fx;
            if cx >= canvas_w {
                continue;
            }
            let src = scaled_face.get_pixel(fx, fy).0;
            let a = u16::from(src[3]);
            if a == 0 {
                continue;
            }
            let dst = canvas.get_pixel(cx, cy).0;
            if a == 255 {
                canvas.put_pixel(cx, cy, Rgb([src[0], src[1], src[2]]));
            } else {
                let inv = 255 - a;
                let r = ((u16::from(src[0]) * a + u16::from(dst[0]) * inv + 127) / 255) as u8;
                let g = ((u16::from(src[1]) * a + u16::from(dst[1]) * inv + 127) / 255) as u8;
                let b = ((u16::from(src[2]) * a + u16::from(dst[2]) * inv + 127) / 255) as u8;
                canvas.put_pixel(cx, cy, Rgb([r, g, b]));
            }
        }
    }

    Ok((canvas, rect))
}

fn cover_resize_rgb(rgb: &RgbImage, target_w: u32, target_h: u32) -> RgbImage {
    let (src_w, src_h) = rgb.dimensions();
    if src_w == target_w && src_h == target_h {
        return rgb.clone();
    }

    let scale = ((target_w as f32) / (src_w as f32)).max((target_h as f32) / (src_h as f32));
    let scaled_w = ((src_w as f32) * scale).ceil().max(target_w as f32) as u32;
    let scaled_h = ((src_h as f32) * scale).ceil().max(target_h as f32) as u32;
    let scaled = resize(rgb, scaled_w, scaled_h, FilterType::Lanczos3);

    let crop_x = (scaled_w.saturating_sub(target_w)) / 2;
    let crop_y = (scaled_h.saturating_sub(target_h)) / 2;
    crop_imm(&scaled, crop_x, crop_y, target_w, target_h).to_image()
}
