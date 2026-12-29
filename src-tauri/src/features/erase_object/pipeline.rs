use crate::features::erase_object::dto::{
    DEFAULT_LAMA_FIXED_SIZE, DEFAULT_MIGAN_PATCH_SIZE, InpaintModelProfile, LAMA_SIZE_MULTIPLE,
    MAX_LAMA_INFERENCE_DIM, MaskRect,
};
use crate::model::error::AppError;
use image::imageops::{FilterType, resize};
use image::{GrayImage, Luma, RgbImage};

/// Minimum context padding in pixels around a mask bounding box.
pub const DEFAULT_CROP_MIN_MARGIN_PX: u32 = 64;

/// Relative context expansion ratio around a mask bounding box (`0.5` = 50% of bbox edge per side).
pub const DEFAULT_CROP_CONTEXT_RATIO: f32 = 0.5;

/// Input RGB value range expected by an inpainting ONNX model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageValueRange {
    ZeroToOne,
    MinusOneToOne,
}

/// Mask polarity convention expected by an inpainting ONNX model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskPolarity {
    /// `1.0` = erase hole, `0.0` = keep known pixels (standard `LaMa`).
    OneIsErase,
    /// `1.0` = keep known pixels, `0.0` = erase hole (standard `MI-GAN`).
    OneIsKeep,
}

/// Working tensor resolution strategy for `LaMa` inference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LamaWorkingSize {
    /// Resize crop + mask directly to `(width, height)` (fixed-shape ONNX or downscaled large crop).
    Resize { width: u32, height: u32 },
    /// Reflect/edge-pad crop + mask to `(width, height)` (next multiple of 8 for dynamic ONNX).
    PadToMultiple { width: u32, height: u32 },
}

/// Static inference specification for an inpainting model profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InpaintModelSpec {
    pub profile: InpaintModelProfile,
    pub default_size: u32,
    pub image_range: ImageValueRange,
    pub mask_polarity: MaskPolarity,
    pub zero_masked_rgb: bool,
}

impl InpaintModelSpec {
    /// Returns the canonical inference specification for `profile`.
    pub fn for_profile(profile: InpaintModelProfile) -> Self {
        match profile {
            InpaintModelProfile::MiGan => Self {
                profile,
                default_size: DEFAULT_MIGAN_PATCH_SIZE,
                image_range: ImageValueRange::MinusOneToOne,
                mask_polarity: MaskPolarity::OneIsKeep,
                zero_masked_rgb: true,
            },
            InpaintModelProfile::LaMa => Self {
                profile,
                default_size: DEFAULT_LAMA_FIXED_SIZE,
                image_range: ImageValueRange::ZeroToOne,
                mask_polarity: MaskPolarity::OneIsErase,
                zero_masked_rgb: false,
            },
        }
    }
}

/// Computes a context-padded crop rectangle around `mask_bbox`, clamped cleanly to `(img_w, img_h)`.
///
/// For `MI-GAN`, expands toward a balanced square patch (when the image allows) so 512x512
/// resizing preserves aspect ratio and surrounding texture context.
pub fn compute_crop_context(
    img_w: u32,
    img_h: u32,
    mask_bbox: MaskRect,
    profile: InpaintModelProfile,
    margin_override: Option<u32>,
) -> Result<MaskRect, AppError> {
    if img_w == 0 || img_h == 0 {
        return Err(AppError::ErrValidation(
            "Image dimensions must be non-zero for crop-context calculation".to_string(),
        ));
    }
    if mask_bbox.width == 0 || mask_bbox.height == 0 {
        return Err(AppError::ErrValidation(
            "Mask bounding box must be non-zero".to_string(),
        ));
    }
    if mask_bbox.x.saturating_add(mask_bbox.width) > img_w
        || mask_bbox.y.saturating_add(mask_bbox.height) > img_h
    {
        return Err(AppError::ErrValidation(
            "Mask bounding box exceeds image bounds".to_string(),
        ));
    }

    let max_edge = mask_bbox.width.max(mask_bbox.height);
    let adaptive_margin = ((max_edge as f32) * DEFAULT_CROP_CONTEXT_RATIO).round() as u32;
    let margin = margin_override.unwrap_or_else(|| adaptive_margin.max(DEFAULT_CROP_MIN_MARGIN_PX));

    let mut target_w = mask_bbox
        .width
        .saturating_add(margin.saturating_mul(2))
        .min(img_w);
    let mut target_h = mask_bbox
        .height
        .saturating_add(margin.saturating_mul(2))
        .min(img_h);

    if profile == InpaintModelProfile::MiGan {
        let side = target_w.max(target_h).min(img_w.min(img_h));
        if side >= mask_bbox.width && side >= mask_bbox.height {
            target_w = side;
            target_h = side;
        }
    }

    let center_x = mask_bbox.x.saturating_add(mask_bbox.width / 2);
    let center_y = mask_bbox.y.saturating_add(mask_bbox.height / 2);

    let max_x = img_w.saturating_sub(target_w);
    let max_y = img_h.saturating_sub(target_h);
    let x = center_x.saturating_sub(target_w / 2).min(max_x);
    let y = center_y.saturating_sub(target_h / 2).min(max_y);

    // Guarantee the clamped crop still fully contains mask_bbox.
    let left = x.min(mask_bbox.x);
    let top = y.min(mask_bbox.y);
    let right = x
        .saturating_add(target_w)
        .max(mask_bbox.x.saturating_add(mask_bbox.width))
        .min(img_w);
    let bottom = y
        .saturating_add(target_h)
        .max(mask_bbox.y.saturating_add(mask_bbox.height))
        .min(img_h);

    Ok(MaskRect {
        x: left,
        y: top,
        width: right.saturating_sub(left).max(1),
        height: bottom.saturating_sub(top).max(1),
    })
}

/// Computes the inference tensor size for `LaMa`:
/// - Static ONNX shape `(w, h)` -> `Resize { width: w, height: h }`.
/// - Dynamic ONNX shape within `MAX_LAMA_INFERENCE_DIM` -> `PadToMultiple` (next multiple of 8).
/// - Dynamic oversized crop -> aspect-preserving `Resize` rounded to multiples of 8 (`<= MAX_LAMA_INFERENCE_DIM`).
pub fn compute_lama_working_size(
    crop_w: u32,
    crop_h: u32,
    declared_static_hw: Option<(u32, u32)>,
) -> Result<LamaWorkingSize, AppError> {
    if crop_w == 0 || crop_h == 0 {
        return Err(AppError::ErrValidation(
            "Crop dimensions must be non-zero for LaMa inference".to_string(),
        ));
    }

    if let Some((static_w, static_h)) = declared_static_hw {
        if static_w == 0 || static_h == 0 {
            return Err(AppError::ErrValidation(
                "Declared static LaMa dimensions must be non-zero".to_string(),
            ));
        }
        return Ok(LamaWorkingSize::Resize {
            width: static_w,
            height: static_h,
        });
    }

    let padded_w = round_up_multiple(crop_w, LAMA_SIZE_MULTIPLE);
    let padded_h = round_up_multiple(crop_h, LAMA_SIZE_MULTIPLE);
    if padded_w <= MAX_LAMA_INFERENCE_DIM && padded_h <= MAX_LAMA_INFERENCE_DIM {
        return Ok(LamaWorkingSize::PadToMultiple {
            width: padded_w,
            height: padded_h,
        });
    }

    let scale = (MAX_LAMA_INFERENCE_DIM as f32) / (crop_w.max(crop_h) as f32);
    let scaled_w =
        round_down_multiple(((crop_w as f32) * scale).floor() as u32, LAMA_SIZE_MULTIPLE)
            .clamp(LAMA_SIZE_MULTIPLE, MAX_LAMA_INFERENCE_DIM);
    let scaled_h =
        round_down_multiple(((crop_h as f32) * scale).floor() as u32, LAMA_SIZE_MULTIPLE)
            .clamp(LAMA_SIZE_MULTIPLE, MAX_LAMA_INFERENCE_DIM);

    Ok(LamaWorkingSize::Resize {
        width: scaled_w,
        height: scaled_h,
    })
}

/// Edge-pads an `RgbImage` on the right/bottom to `(target_w, target_h)`.
pub fn edge_pad_rgb(src: &RgbImage, target_w: u32, target_h: u32) -> Result<RgbImage, AppError> {
    let (src_w, src_h) = src.dimensions();
    if src_w == 0 || src_h == 0 || target_w < src_w || target_h < src_h {
        return Err(AppError::ErrValidation(
            "Invalid dimensions for RGB edge padding".to_string(),
        ));
    }
    if target_w == src_w && target_h == src_h {
        return Ok(src.clone());
    }

    let mut out = RgbImage::new(target_w, target_h);
    for y in 0..target_h {
        let sy = y.min(src_h - 1);
        for x in 0..target_w {
            let sx = x.min(src_w - 1);
            out.put_pixel(x, y, *src.get_pixel(sx, sy));
        }
    }
    Ok(out)
}

/// Zero-pads a binary mask `GrayImage` on the right/bottom to `(target_w, target_h)`.
pub fn zero_pad_mask(src: &GrayImage, target_w: u32, target_h: u32) -> Result<GrayImage, AppError> {
    let (src_w, src_h) = src.dimensions();
    if src_w == 0 || src_h == 0 || target_w < src_w || target_h < src_h {
        return Err(AppError::ErrValidation(
            "Invalid dimensions for mask zero padding".to_string(),
        ));
    }
    if target_w == src_w && target_h == src_h {
        return Ok(src.clone());
    }

    let mut out = GrayImage::from_pixel(target_w, target_h, Luma([0]));
    for y in 0..src_h {
        for x in 0..src_w {
            out.put_pixel(x, y, *src.get_pixel(x, y));
        }
    }
    Ok(out)
}

/// Resizes a binary mask (`0 = keep`, `255 = erase`) conservatively for fixed-shape inpainting.
///
/// When downscaling, any destination pixel overlapping a painted region (`> 0` after bilinear
/// filtering) becomes `255` so thin strokes and object edges are never dropped before inference.
pub fn resize_binary_mask_conservative(
    mask: &GrayImage,
    target_w: u32,
    target_h: u32,
) -> GrayImage {
    let (src_w, src_h) = mask.dimensions();
    if (src_w, src_h) == (target_w, target_h) || target_w == 0 || target_h == 0 {
        return mask.clone();
    }
    let threshold = if target_w < src_w || target_h < src_h {
        1_u8
    } else {
        128_u8
    };
    let mut resized = resize(mask, target_w, target_h, FilterType::Triangle);
    for px in resized.as_mut() {
        *px = if *px >= threshold { 255 } else { 0 };
    }
    resized
}

/// Preprocesses an RGB image into NCHW `[1, 3, H, W]` `f32` in `[0, 1]` or `[-1, 1]`.
/// When `zero_masked_by` is `Some(mask)`, erased pixels (`mask != 0`) are zeroed in the tensor.
pub fn preprocess_rgb_to_nchw_f32(
    rgb: &RgbImage,
    range: ImageValueRange,
    zero_masked_by: Option<&GrayImage>,
) -> Result<Vec<f32>, AppError> {
    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot preprocess a zero-sized RGB image for inpainting".to_string(),
        ));
    }
    if let Some(mask) = zero_masked_by
        && mask.dimensions() != (w, h)
    {
        return Err(AppError::ErrValidation(
            "Mask dimensions do not match RGB dimensions during preprocessing".to_string(),
        ));
    }

    let plane_len = checked_plane_len(w, h)?;
    let total_len = plane_len.checked_mul(3).ok_or_else(|| {
        AppError::ErrValidation("Inpaint RGB tensor channel size overflowed".to_string())
    })?;
    let mut tensor = vec![0.0_f32; total_len];
    let (plane_r, rest) = tensor.split_at_mut(plane_len);
    let (plane_g, plane_b) = rest.split_at_mut(plane_len);

    let inv_255 = 1.0_f32 / 255.0_f32;
    let mask_raw = zero_masked_by.map(GrayImage::as_raw);

    for (idx, pixel) in rgb.pixels().enumerate() {
        if let Some(m) = mask_raw
            && m[idx] != 0
        {
            continue;
        }
        let [r, g, b] = pixel.0;
        match range {
            ImageValueRange::ZeroToOne => {
                plane_r[idx] = f32::from(r) * inv_255;
                plane_g[idx] = f32::from(g) * inv_255;
                plane_b[idx] = f32::from(b) * inv_255;
            }
            ImageValueRange::MinusOneToOne => {
                plane_r[idx] = f32::from(r) * (2.0_f32 * inv_255) - 1.0_f32;
                plane_g[idx] = f32::from(g) * (2.0_f32 * inv_255) - 1.0_f32;
                plane_b[idx] = f32::from(b) * (2.0_f32 * inv_255) - 1.0_f32;
            }
        }
    }

    Ok(tensor)
}

/// Preprocesses a binary mask (`0 = keep`, `>0 = erase`) into NCHW `[1, 1, H, W]` `f32`.
pub fn preprocess_mask_to_nchw_f32(
    mask: &GrayImage,
    polarity: MaskPolarity,
) -> Result<Vec<f32>, AppError> {
    let (w, h) = mask.dimensions();
    if w == 0 || h == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot preprocess a zero-sized mask for inpainting".to_string(),
        ));
    }
    let plane_len = checked_plane_len(w, h)?;
    let mut tensor = Vec::with_capacity(plane_len);
    for &p in mask.as_raw() {
        let is_erase = p != 0;
        let val = match polarity {
            MaskPolarity::OneIsErase => {
                if is_erase {
                    1.0_f32
                } else {
                    0.0_f32
                }
            }
            MaskPolarity::OneIsKeep => {
                if is_erase {
                    0.0_f32
                } else {
                    1.0_f32
                }
            }
        };
        tensor.push(val);
    }
    Ok(tensor)
}

/// Preprocesses RGB + binary mask into the official 4-channel `MI-GAN` generator input
/// `[1, 4, H, W]`: `[known_mask - 0.5, r_masked, g_masked, b_masked]` with RGB in `[-1, 1]`.
pub fn preprocess_migan_4ch_nchw_f32(
    rgb: &RgbImage,
    mask: &GrayImage,
) -> Result<Vec<f32>, AppError> {
    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot preprocess a zero-sized image for MI-GAN 4ch input".to_string(),
        ));
    }
    if mask.dimensions() != (w, h) {
        return Err(AppError::ErrValidation(
            "Mask dimensions do not match RGB dimensions for MI-GAN 4ch input".to_string(),
        ));
    }

    let plane_len = checked_plane_len(w, h)?;
    let total_len = plane_len
        .checked_mul(4)
        .ok_or_else(|| AppError::ErrValidation("MI-GAN 4ch tensor size overflowed".to_string()))?;
    let mut tensor = vec![0.0_f32; total_len];
    let (plane_m, rest) = tensor.split_at_mut(plane_len);
    let (plane_r, rest) = rest.split_at_mut(plane_len);
    let (plane_g, plane_b) = rest.split_at_mut(plane_len);

    let inv_255 = 1.0_f32 / 255.0_f32;
    let mask_raw = mask.as_raw();
    for (idx, pixel) in rgb.pixels().enumerate() {
        if mask_raw[idx] != 0 {
            plane_m[idx] = -0.5_f32;
            continue;
        }
        plane_m[idx] = 0.5_f32;
        let [r, g, b] = pixel.0;
        plane_r[idx] = f32::from(r) * (2.0_f32 * inv_255) - 1.0_f32;
        plane_g[idx] = f32::from(g) * (2.0_f32 * inv_255) - 1.0_f32;
        plane_b[idx] = f32::from(b) * (2.0_f32 * inv_255) - 1.0_f32;
    }

    Ok(tensor)
}

/// Preprocesses an RGB image into NCHW `[1, 3, H, W]` `u8` (used by `migan_pipeline_v2.onnx`).
pub fn preprocess_rgb_to_nchw_u8(rgb: &RgbImage) -> Result<Vec<u8>, AppError> {
    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot preprocess a zero-sized RGB image".to_string(),
        ));
    }
    let plane_len = checked_plane_len(w, h)?;
    let total_len = plane_len
        .checked_mul(3)
        .ok_or_else(|| AppError::ErrValidation("Inpaint u8 RGB tensor overflowed".to_string()))?;
    let mut tensor = vec![0_u8; total_len];
    let (plane_r, rest) = tensor.split_at_mut(plane_len);
    let (plane_g, plane_b) = rest.split_at_mut(plane_len);
    for (idx, pixel) in rgb.pixels().enumerate() {
        let [r, g, b] = pixel.0;
        plane_r[idx] = r;
        plane_g[idx] = g;
        plane_b[idx] = b;
    }
    Ok(tensor)
}

/// Preprocesses a binary mask into NCHW `[1, 1, H, W]` `u8` (`255 = known`, `0 = erase` for
/// `OneIsKeep`, or `255 = erase`, `0 = known` for `OneIsErase`).
pub fn preprocess_mask_to_nchw_u8(
    mask: &GrayImage,
    polarity: MaskPolarity,
) -> Result<Vec<u8>, AppError> {
    let (w, h) = mask.dimensions();
    if w == 0 || h == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot preprocess a zero-sized mask".to_string(),
        ));
    }
    let mut tensor = Vec::with_capacity(checked_plane_len(w, h)?);
    for &p in mask.as_raw() {
        let is_erase = p != 0;
        let val = match polarity {
            MaskPolarity::OneIsErase => {
                if is_erase {
                    255_u8
                } else {
                    0_u8
                }
            }
            MaskPolarity::OneIsKeep => {
                if is_erase {
                    0_u8
                } else {
                    255_u8
                }
            }
        };
        tensor.push(val);
    }
    Ok(tensor)
}

/// Converts a raw `f32` inpainting output tensor (`[1, 3, H, W]` or `[3, H, W]`) to an `RgbImage`.
/// Automatically detects `[-1, 1]`, `[0, 1]`, and `[0, 255]` output conventions.
pub fn postprocess_rgb_tensor_f32(
    shape: &[i64],
    data: &[f32],
    expected_w: u32,
    expected_h: u32,
) -> Result<RgbImage, AppError> {
    let (out_w, out_h) = extract_rgb_spatial_dims(shape)?;
    if out_w != expected_w || out_h != expected_h {
        return Err(AppError::ErrImageDecode(format!(
            "Inpaint output dimensions {out_w}x{out_h} do not match expected {expected_w}x{expected_h}"
        )));
    }
    let plane_len = checked_plane_len(out_w, out_h)?;
    let expected_len = plane_len.checked_mul(3).ok_or_else(|| {
        AppError::ErrValidation("Inpaint output tensor length overflowed".to_string())
    })?;
    if data.len() < expected_len {
        return Err(AppError::ErrImageDecode(format!(
            "Inpaint output tensor has {} elements, expected at least {expected_len}",
            data.len()
        )));
    }

    let slice = &data[..expected_len];
    let mut min_val = f32::INFINITY;
    let mut max_val = f32::NEG_INFINITY;
    for &v in slice {
        if v.is_finite() {
            min_val = min_val.min(v);
            max_val = max_val.max(v);
        }
    }

    let mode = if max_val > 2.0 {
        OutputFloatRange::ZeroTo255
    } else if min_val < -0.05 {
        OutputFloatRange::MinusOneToOne
    } else {
        OutputFloatRange::ZeroToOne
    };

    let plane_r = &slice[..plane_len];
    let plane_g = &slice[plane_len..plane_len * 2];
    let plane_b = &slice[plane_len * 2..expected_len];

    let mut raw = vec![0_u8; expected_len];
    for idx in 0..plane_len {
        let base = idx * 3;
        raw[base] = float_to_u8(plane_r[idx], mode);
        raw[base + 1] = float_to_u8(plane_g[idx], mode);
        raw[base + 2] = float_to_u8(plane_b[idx], mode);
    }

    RgbImage::from_raw(out_w, out_h, raw).ok_or_else(|| {
        AppError::ErrImageDecode("Failed to construct inpainted RGB image".to_string())
    })
}

/// Converts a raw `u8` inpainting output tensor (`[1, 3, H, W]` or `[3, H, W]`) to an `RgbImage`.
pub fn postprocess_rgb_tensor_u8(
    shape: &[i64],
    data: &[u8],
    expected_w: u32,
    expected_h: u32,
) -> Result<RgbImage, AppError> {
    let (out_w, out_h) = extract_rgb_spatial_dims(shape)?;
    if out_w != expected_w || out_h != expected_h {
        return Err(AppError::ErrImageDecode(format!(
            "Inpaint u8 output dimensions {out_w}x{out_h} do not match expected {expected_w}x{expected_h}"
        )));
    }
    let plane_len = checked_plane_len(out_w, out_h)?;
    let expected_len = plane_len.checked_mul(3).ok_or_else(|| {
        AppError::ErrValidation("Inpaint u8 output tensor length overflowed".to_string())
    })?;
    if data.len() < expected_len {
        return Err(AppError::ErrImageDecode(format!(
            "Inpaint u8 output tensor has {} elements, expected at least {expected_len}",
            data.len()
        )));
    }

    let plane_r = &data[..plane_len];
    let plane_g = &data[plane_len..plane_len * 2];
    let plane_b = &data[plane_len * 2..expected_len];

    let mut raw = vec![0_u8; expected_len];
    for idx in 0..plane_len {
        let base = idx * 3;
        raw[base] = plane_r[idx];
        raw[base + 1] = plane_g[idx];
        raw[base + 2] = plane_b[idx];
    }

    RgbImage::from_raw(out_w, out_h, raw).ok_or_else(|| {
        AppError::ErrImageDecode("Failed to construct inpainted u8 RGB image".to_string())
    })
}

#[derive(Debug, Clone, Copy)]
enum OutputFloatRange {
    MinusOneToOne,
    ZeroToOne,
    ZeroTo255,
}

fn float_to_u8(v: f32, mode: OutputFloatRange) -> u8 {
    if !v.is_finite() {
        return 0;
    }
    let scaled = match mode {
        OutputFloatRange::MinusOneToOne => (v.clamp(-1.0, 1.0) + 1.0) * 127.5,
        OutputFloatRange::ZeroToOne => v.clamp(0.0, 1.0) * 255.0,
        OutputFloatRange::ZeroTo255 => v.clamp(0.0, 255.0),
    };
    scaled.round().clamp(0.0, 255.0) as u8
}

fn extract_rgb_spatial_dims(shape: &[i64]) -> Result<(u32, u32), AppError> {
    let (h, w) = match shape {
        [n, c, h, w] if *n >= 1 && *c == 3 && *h > 0 && *w > 0 => (*h, *w),
        [c, h, w] if *c == 3 && *h > 0 && *w > 0 => (*h, *w),
        _ => {
            return Err(AppError::ErrImageDecode(format!(
                "Unsupported inpaint output tensor shape {shape:?}; expected [1, 3, H, W] or [3, H, W]"
            )));
        }
    };
    let width = u32::try_from(w)
        .map_err(|_| AppError::ErrImageDecode(format!("Invalid output width {w}")))?;
    let height = u32::try_from(h)
        .map_err(|_| AppError::ErrImageDecode(format!("Invalid output height {h}")))?;
    Ok((width, height))
}

fn checked_plane_len(width: u32, height: u32) -> Result<usize, AppError> {
    (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| AppError::ErrValidation("Inpaint spatial size overflowed".to_string()))
}

fn round_up_multiple(value: u32, multiple: u32) -> u32 {
    if multiple == 0 {
        return value;
    }
    let rem = value % multiple;
    if rem == 0 {
        value
    } else {
        value.saturating_add(multiple - rem)
    }
}

fn round_down_multiple(value: u32, multiple: u32) -> u32 {
    if multiple == 0 {
        return value;
    }
    value - (value % multiple)
}
