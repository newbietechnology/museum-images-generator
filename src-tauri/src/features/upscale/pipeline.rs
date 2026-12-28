use crate::features::upscale::dto::UpscaleModelProfile;
use crate::model::error::AppError;
use image::{DynamicImage, GrayImage, RgbImage, RgbaImage};
use rayon::prelude::*;

const PARALLEL_PIXEL_THRESHOLD: usize = 16_384;
const LANCZOS3_RADIUS: f64 = 3.0;

/// Static inference specification for a super-resolution model profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpscaleModelSpec {
    pub profile: UpscaleModelProfile,
    pub native_scale: u32,
    /// Required spatial alignment multiple (`8` for SwinIR window attention, `1` otherwise).
    pub window_multiple: u32,
}

impl UpscaleModelSpec {
    /// Returns the canonical Real-ESRGAN inference spec for `profile`.
    pub fn for_profile(profile: UpscaleModelProfile) -> Self {
        Self {
            profile,
            native_scale: profile.native_scale(),
            window_multiple: 1,
        }
    }

    /// Resolves native scale (`2x` vs `4x`) and window-alignment multiple from `model_id`.
    pub fn for_model(model_id: &str, profile: UpscaleModelProfile) -> Self {
        let lower = model_id.to_ascii_lowercase();
        let native_scale = if lower.contains("-x2")
            || lower.contains("_x2")
            || lower.contains("-2x")
            || lower.ends_with("x2")
        {
            2
        } else {
            profile.native_scale()
        };
        let window_multiple = if lower.contains("swin") { 8 } else { 1 };
        Self {
            profile,
            native_scale,
            window_multiple,
        }
    }
}

/// Computes `(sub_tile, sub_pad)` for a fixed static `(static_w, static_h)` model so that
/// every padded tile crop (`sub_tile + 2 * sub_pad`) stays strictly `<= min(static_w, static_h)`.
pub fn compute_static_sub_tile(static_w: u32, static_h: u32) -> (u32, u32) {
    let min_edge = static_w.min(static_h).max(1);
    let sub_pad = (min_edge / 16).min(16);
    let sub_tile = min_edge.saturating_sub(sub_pad.saturating_mul(2)).max(1);
    (sub_tile, sub_pad)
}

/// Rounds `(width, height)` up to the next multiple of `multiple` (no-op when `multiple <= 1`).
pub fn compute_padded_window_dims(width: u32, height: u32, multiple: u32) -> (u32, u32) {
    if multiple <= 1 {
        return (width, height);
    }
    let pad_w = width.div_ceil(multiple).saturating_mul(multiple);
    let pad_h = height.div_ceil(multiple).saturating_mul(multiple);
    (pad_w, pad_h)
}

/// Preprocesses an RGB tile into an NCHW `[1, 3, H, W]` `f32` tensor normalized to `[0.0, 1.0]`.
pub fn preprocess_rgb_tile_to_nchw_f32(tile: &RgbImage) -> Result<Vec<f32>, AppError> {
    let (width, height) = tile.dimensions();
    if width == 0 || height == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot preprocess a zero-sized tile for upscaling".to_string(),
        ));
    }

    let plane_len = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| {
            AppError::ErrValidation("Upscale tile spatial size overflowed".to_string())
        })?;
    let total_len = plane_len.checked_mul(3).ok_or_else(|| {
        AppError::ErrValidation("Upscale tile tensor channel size overflowed".to_string())
    })?;

    let mut tensor = vec![0.0_f32; total_len];
    let (plane_r, rest) = tensor.split_at_mut(plane_len);
    let (plane_g, plane_b) = rest.split_at_mut(plane_len);

    let inv_255 = 1.0_f32 / 255.0_f32;
    let raw = tile.as_raw();
    let row_pixels = width as usize;
    let row_bytes = row_pixels * 3;
    if plane_len >= PARALLEL_PIXEL_THRESHOLD {
        plane_r
            .par_chunks_exact_mut(row_pixels)
            .zip(plane_g.par_chunks_exact_mut(row_pixels))
            .zip(plane_b.par_chunks_exact_mut(row_pixels))
            .zip(raw.par_chunks_exact(row_bytes))
            .for_each(|(((r_row, g_row), b_row), src_row)| {
                for (x, px) in src_row.as_chunks::<3>().0.iter().enumerate() {
                    r_row[x] = f32::from(px[0]) * inv_255;
                    g_row[x] = f32::from(px[1]) * inv_255;
                    b_row[x] = f32::from(px[2]) * inv_255;
                }
            });
    } else {
        for (idx, px) in raw.as_chunks::<3>().0.iter().enumerate() {
            plane_r[idx] = f32::from(px[0]) * inv_255;
            plane_g[idx] = f32::from(px[1]) * inv_255;
            plane_b[idx] = f32::from(px[2]) * inv_255;
        }
    }

    Ok(tensor)
}

/// Converts a raw Real-ESRGAN ONNX output tensor (`[1, 3, H, W]` or `[3, H, W]`)
/// into a clamped `RgbImage` matching `(expected_width, expected_height)`.
pub fn postprocess_rgb_tile_tensor(
    shape: &[i64],
    data: &[f32],
    expected_width: u32,
    expected_height: u32,
) -> Result<RgbImage, AppError> {
    if expected_width == 0 || expected_height == 0 {
        return Err(AppError::ErrValidation(
            "Expected upscaled tile dimensions must be non-zero".to_string(),
        ));
    }

    let (out_width, out_height) = extract_rgb_spatial_dims(shape)?;
    if out_width != expected_width || out_height != expected_height {
        return Err(AppError::ErrImageDecode(format!(
            "Upscale model output dimensions {out_width}x{out_height} do not match expected {expected_width}x{expected_height}"
        )));
    }

    let plane_len = (out_width as usize)
        .checked_mul(out_height as usize)
        .ok_or_else(|| {
            AppError::ErrValidation("Upscale output tile size overflowed".to_string())
        })?;
    let expected_len = plane_len.checked_mul(3).ok_or_else(|| {
        AppError::ErrValidation("Upscale output tensor length overflowed".to_string())
    })?;

    if data.len() < expected_len {
        return Err(AppError::ErrImageDecode(format!(
            "Upscale output tensor has {} elements, expected at least {expected_len} for shape {shape:?}",
            data.len()
        )));
    }

    let plane_r = &data[..plane_len];
    let plane_g = &data[plane_len..plane_len * 2];
    let plane_b = &data[plane_len * 2..expected_len];

    let mut raw_rgb = vec![0_u8; expected_len];
    let row_pixels = out_width as usize;
    let row_bytes = row_pixels * 3;
    if plane_len >= PARALLEL_PIXEL_THRESHOLD {
        raw_rgb
            .par_chunks_exact_mut(row_bytes)
            .zip(plane_r.par_chunks_exact(row_pixels))
            .zip(plane_g.par_chunks_exact(row_pixels))
            .zip(plane_b.par_chunks_exact(row_pixels))
            .for_each(|(((dst_row, r_row), g_row), b_row)| {
                for x in 0..row_pixels {
                    let base = x * 3;
                    dst_row[base] = clamp_unit_to_u8(r_row[x]);
                    dst_row[base + 1] = clamp_unit_to_u8(g_row[x]);
                    dst_row[base + 2] = clamp_unit_to_u8(b_row[x]);
                }
            });
    } else {
        for idx in 0..plane_len {
            let base = idx * 3;
            raw_rgb[base] = clamp_unit_to_u8(plane_r[idx]);
            raw_rgb[base + 1] = clamp_unit_to_u8(plane_g[idx]);
            raw_rgb[base + 2] = clamp_unit_to_u8(plane_b[idx]);
        }
    }

    RgbImage::from_raw(out_width, out_height, raw_rgb).ok_or_else(|| {
        AppError::ErrImageDecode("Failed to construct upscaled RGB tile image".to_string())
    })
}

fn extract_rgb_spatial_dims(shape: &[i64]) -> Result<(u32, u32), AppError> {
    let (h, w) = match shape {
        [n, c, h, w] if *n >= 1 && *c == 3 && *h > 0 && *w > 0 => (*h, *w),
        [c, h, w] if *c == 3 && *h > 0 && *w > 0 => (*h, *w),
        _ => {
            return Err(AppError::ErrImageDecode(format!(
                "Unsupported upscale output tensor shape {shape:?}; expected [1, 3, H, W] or [3, H, W]"
            )));
        }
    };

    let width = u32::try_from(w).map_err(|_| {
        AppError::ErrImageDecode(format!("Invalid upscale output width dimension: {w}"))
    })?;
    let height = u32::try_from(h).map_err(|_| {
        AppError::ErrImageDecode(format!("Invalid upscale output height dimension: {h}"))
    })?;

    Ok((width, height))
}

#[inline]
fn clamp_unit_to_u8(raw: f32) -> u8 {
    let clamped = if raw.is_nan() {
        0.0
    } else if raw.is_infinite() {
        if raw.is_sign_positive() { 1.0 } else { 0.0 }
    } else {
        raw.clamp(0.0, 1.0)
    };
    (clamped * 255.0_f32).round() as u8
}

/// Resizes an RGB image (e.g. native `4x` Real-ESRGAN output) to `(target_width, target_height)`
/// using a separable `rayon`-parallel `Lanczos3` resampler.
pub fn resize_rgb_lanczos3(
    image: &RgbImage,
    target_width: u32,
    target_height: u32,
) -> Result<RgbImage, AppError> {
    if target_width == 0 || target_height == 0 {
        return Err(AppError::ErrValidation(
            "Target resize dimensions must be non-zero".to_string(),
        ));
    }
    let (src_w, src_h) = image.dimensions();
    if src_w == 0 || src_h == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot resize a zero-sized RGB image".to_string(),
        ));
    }
    if src_w == target_width && src_h == target_height {
        return Ok(image.clone());
    }

    let raw = resize_interleaved_lanczos3::<3>(
        image.as_raw(),
        src_w as usize,
        src_h as usize,
        target_width as usize,
        target_height as usize,
    )?;
    RgbImage::from_raw(target_width, target_height, raw).ok_or_else(|| {
        AppError::ErrImageDecode("Failed to construct resized RGB image".to_string())
    })
}

/// Extracts an 8-bit alpha channel when `image` has an alpha channel with at least one non-opaque pixel.
pub fn extract_non_opaque_alpha(image: &DynamicImage) -> Option<GrayImage> {
    if !image.color().has_alpha() {
        return None;
    }

    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut has_transparency = false;
    let mut alpha_bytes = Vec::with_capacity((width as usize).saturating_mul(height as usize));

    for pixel in rgba.pixels() {
        let a = pixel.0[3];
        if a < u8::MAX {
            has_transparency = true;
        }
        alpha_bytes.push(a);
    }

    if !has_transparency {
        return None;
    }

    GrayImage::from_raw(width, height, alpha_bytes)
}

/// Upscales an 8-bit alpha channel to `(target_width, target_height)` using a separable
/// `rayon`-parallel `Lanczos3` resampler.
pub fn upscale_alpha_lanczos3(
    alpha: &GrayImage,
    target_width: u32,
    target_height: u32,
) -> Result<GrayImage, AppError> {
    if target_width == 0 || target_height == 0 {
        return Err(AppError::ErrValidation(
            "Target alpha upscale dimensions must be non-zero".to_string(),
        ));
    }
    let (src_w, src_h) = alpha.dimensions();
    if src_w == 0 || src_h == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot resize a zero-sized alpha image".to_string(),
        ));
    }
    if src_w == target_width && src_h == target_height {
        return Ok(alpha.clone());
    }

    let raw = resize_interleaved_lanczos3::<1>(
        alpha.as_raw(),
        src_w as usize,
        src_h as usize,
        target_width as usize,
        target_height as usize,
    )?;
    GrayImage::from_raw(target_width, target_height, raw).ok_or_else(|| {
        AppError::ErrImageDecode("Failed to construct resized alpha image".to_string())
    })
}

struct AxisTaps {
    start: usize,
    weights: Vec<f32>,
}

fn lanczos3_kernel(x: f64) -> f64 {
    let ax = x.abs();
    if ax < 1e-8 {
        1.0
    } else if ax < LANCZOS3_RADIUS {
        let px = std::f64::consts::PI * ax;
        let px_a = px / LANCZOS3_RADIUS;
        (px.sin() / px) * (px_a.sin() / px_a)
    } else {
        0.0
    }
}

fn build_lanczos3_taps(src_len: usize, dst_len: usize) -> Vec<AxisTaps> {
    let ratio = src_len as f64 / dst_len as f64;
    let filter_scale = ratio.max(1.0);
    let support = LANCZOS3_RADIUS * filter_scale;

    (0..dst_len)
        .map(|dst_i| {
            let center = (dst_i as f64 + 0.5) * ratio - 0.5;
            let left = (center - support).floor().max(0.0) as usize;
            let right = (center + support)
                .ceil()
                .min(src_len.saturating_sub(1) as f64) as usize;

            let mut weights = Vec::with_capacity(right.saturating_sub(left) + 1);
            let mut sum = 0.0_f64;
            for src_i in left..=right {
                let w = lanczos3_kernel((src_i as f64 - center) / filter_scale);
                weights.push(w);
                sum += w;
            }

            let inv_sum = if sum.abs() > 1e-12 { 1.0 / sum } else { 0.0 };
            let norm_weights = weights.into_iter().map(|w| (w * inv_sum) as f32).collect();
            AxisTaps {
                start: left,
                weights: norm_weights,
            }
        })
        .collect()
}

fn resize_interleaved_lanczos3<const C: usize>(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
) -> Result<Vec<u8>, AppError> {
    let horiz_taps = build_lanczos3_taps(src_w, dst_w);
    let vert_taps = build_lanczos3_taps(src_h, dst_h);

    let tmp_len = src_h
        .checked_mul(dst_w)
        .and_then(|v| v.checked_mul(C))
        .ok_or_else(|| {
            AppError::ErrValidation("Resize intermediate buffer overflowed".to_string())
        })?;
    let dst_len = dst_h
        .checked_mul(dst_w)
        .and_then(|v| v.checked_mul(C))
        .ok_or_else(|| AppError::ErrValidation("Resize output buffer overflowed".to_string()))?;

    // Pass 1: horizontal Lanczos-3 across source rows in parallel.
    let mut tmp = vec![0.0_f32; tmp_len];
    let src_row_stride = src_w * C;
    let tmp_row_stride = dst_w * C;
    tmp.par_chunks_exact_mut(tmp_row_stride)
        .enumerate()
        .for_each(|(y, tmp_row)| {
            let src_row = &src[y * src_row_stride..(y + 1) * src_row_stride];
            for (x, tap) in horiz_taps.iter().enumerate() {
                let mut acc = [0.0_f32; C];
                for (k, &w) in tap.weights.iter().enumerate() {
                    let s_base = (tap.start + k) * C;
                    for c in 0..C {
                        acc[c] += f32::from(src_row[s_base + c]) * w;
                    }
                }
                let d_base = x * C;
                tmp_row[d_base..d_base + C].copy_from_slice(&acc);
            }
        });

    // Pass 2: vertical Lanczos-3 across destination rows in parallel (reusing one buffer per worker).
    let mut dst = vec![0_u8; dst_len];
    dst.par_chunks_exact_mut(tmp_row_stride)
        .enumerate()
        .for_each_init(
            || vec![0.0_f32; tmp_row_stride],
            |row_acc, (y, dst_row)| {
                row_acc.fill(0.0);
                let tap = &vert_taps[y];
                for (k, &w) in tap.weights.iter().enumerate() {
                    let t_row = &tmp
                        [(tap.start + k) * tmp_row_stride..(tap.start + k + 1) * tmp_row_stride];
                    for (acc_val, &src_val) in row_acc.iter_mut().zip(t_row.iter()) {
                        *acc_val += src_val * w;
                    }
                }
                for (dst_byte, &acc_val) in dst_row.iter_mut().zip(row_acc.iter()) {
                    *dst_byte = acc_val.round().clamp(0.0, 255.0) as u8;
                }
            },
        );

    Ok(dst)
}

/// Recombines an upscaled `RgbImage` and matching-dimension `GrayImage` alpha channel into `RgbaImage`.
pub fn recombine_rgb_and_alpha(rgb: &RgbImage, alpha: &GrayImage) -> Result<RgbaImage, AppError> {
    if rgb.dimensions() != alpha.dimensions() {
        return Err(AppError::ErrValidation(format!(
            "RGB dimensions {:?} do not match alpha dimensions {:?}",
            rgb.dimensions(),
            alpha.dimensions()
        )));
    }

    let (width, height) = rgb.dimensions();
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| {
            AppError::ErrValidation("Upscaled RGBA image size overflowed".to_string())
        })?;
    let total_bytes = pixel_count.checked_mul(4).ok_or_else(|| {
        AppError::ErrValidation("Upscaled RGBA buffer size overflowed".to_string())
    })?;

    let mut rgba_bytes = vec![0_u8; total_bytes];
    let rgb_raw = rgb.as_raw();
    let alpha_raw = alpha.as_raw();

    for (idx, &alpha_val) in alpha_raw.iter().enumerate().take(pixel_count) {
        let rgb_base = idx * 3;
        let rgba_base = idx * 4;
        rgba_bytes[rgba_base] = rgb_raw[rgb_base];
        rgba_bytes[rgba_base + 1] = rgb_raw[rgb_base + 1];
        rgba_bytes[rgba_base + 2] = rgb_raw[rgb_base + 2];
        rgba_bytes[rgba_base + 3] = alpha_val;
    }

    RgbaImage::from_raw(width, height, rgba_bytes).ok_or_else(|| {
        AppError::ErrImageDecode("Failed to construct recombined RGBA image".to_string())
    })
}
