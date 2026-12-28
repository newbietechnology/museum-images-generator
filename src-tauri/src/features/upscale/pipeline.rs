use crate::features::upscale::dto::UpscaleModelProfile;
use crate::model::error::AppError;
use image::imageops::{FilterType, resize};
use image::{DynamicImage, GrayImage, RgbImage, RgbaImage};

/// Static inference specification for a Real-ESRGAN super-resolution model profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpscaleModelSpec {
    pub profile: UpscaleModelProfile,
    pub native_scale: u32,
}

impl UpscaleModelSpec {
    /// Returns the canonical Real-ESRGAN inference spec for `profile`.
    pub fn for_profile(profile: UpscaleModelProfile) -> Self {
        Self {
            profile,
            native_scale: profile.native_scale(),
        }
    }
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
    for (idx, pixel) in tile.pixels().enumerate() {
        let [r, g, b] = pixel.0;
        plane_r[idx] = f32::from(r) * inv_255;
        plane_g[idx] = f32::from(g) * inv_255;
        plane_b[idx] = f32::from(b) * inv_255;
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
    for idx in 0..plane_len {
        let base = idx * 3;
        raw_rgb[base] = clamp_unit_to_u8(plane_r[idx]);
        raw_rgb[base + 1] = clamp_unit_to_u8(plane_g[idx]);
        raw_rgb[base + 2] = clamp_unit_to_u8(plane_b[idx]);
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

/// Resizes an RGB image (e.g. native `4x` Real-ESRGAN output) to `(target_width, target_height)` via `Lanczos3`.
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
    Ok(resize(
        image,
        target_width,
        target_height,
        FilterType::Lanczos3,
    ))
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

/// Upscales an 8-bit alpha channel to `(target_width, target_height)` via `Lanczos3`.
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
    Ok(resize(
        alpha,
        target_width,
        target_height,
        FilterType::Lanczos3,
    ))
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
