use crate::features::remove_bg::dto::{RemoveBgMask, RemoveBgModelProfile};
use crate::model::error::AppError;
use image::imageops::{FilterType, resize};
use image::{DynamicImage, GrayImage};

/// Standard ImageNet per-channel RGB mean used by `BiRefNet-lite` (`FR-RB-01`).
pub const IMAGENET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];

/// Standard ImageNet per-channel RGB standard deviation used by `BiRefNet-lite`.
pub const IMAGENET_STD: [f32; 3] = [0.229, 0.224, 0.225];

/// Official `IS-Net` (`isnet-general-use`) per-channel RGB mean.
pub const ISNET_MEAN: [f32; 3] = [0.5, 0.5, 0.5];

/// Official `IS-Net` (`isnet-general-use`) per-channel RGB standard deviation.
pub const ISNET_STD: [f32; 3] = [1.0, 1.0, 1.0];

/// Default target square resolution (`1024x1024`) when an ONNX model declares dynamic spatial dims.
pub const DEFAULT_SEGMENTATION_SIZE: u32 = 1024;

/// Maximum spatial dimension permitted for ONNX segmentation tensors to guard laptop memory.
pub const MAX_SEGMENTATION_INPUT_DIM: u32 = 4096;

/// Output activation strategy converting raw neural network values into `[0.0, 1.0]` alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskOutputActivation {
    /// Always apply logistic sigmoid (`1 / (1 + exp(-x))`), matching raw-logit `BiRefNet` exports.
    Sigmoid,
    /// Apply sigmoid only when outputs contain logits outside `[0.0, 1.0]`; otherwise clamp
    /// directly so pre-activated `IS-Net` probability exports are never double-sigmoided.
    AutoSigmoidOrClamp,
}

/// Static preprocessing and postprocessing parameters for a segmentation model profile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RemoveBgModelSpec {
    pub profile: RemoveBgModelProfile,
    pub default_width: u32,
    pub default_height: u32,
    pub mean: [f32; 3],
    pub std: [f32; 3],
    pub activation: MaskOutputActivation,
}

impl RemoveBgModelSpec {
    /// Returns the canonical inference pipeline specification for `profile`.
    pub fn for_profile(profile: RemoveBgModelProfile) -> Self {
        match profile {
            RemoveBgModelProfile::BiRefNetLite => Self {
                profile,
                default_width: DEFAULT_SEGMENTATION_SIZE,
                default_height: DEFAULT_SEGMENTATION_SIZE,
                mean: IMAGENET_MEAN,
                std: IMAGENET_STD,
                activation: MaskOutputActivation::Sigmoid,
            },
            RemoveBgModelProfile::IsNet => Self {
                profile,
                default_width: DEFAULT_SEGMENTATION_SIZE,
                default_height: DEFAULT_SEGMENTATION_SIZE,
                mean: ISNET_MEAN,
                std: ISNET_STD,
                activation: MaskOutputActivation::AutoSigmoidOrClamp,
            },
        }
    }
}

/// Resolves the `(width, height)` input tensor dimensions from an ONNX model's declared NCHW shape
/// (`[N, C, H, W]`), falling back to `spec`'s default size when dimensions are dynamic (`<= 0`).
pub fn resolve_input_dimensions(
    spec: &RemoveBgModelSpec,
    declared_shape: Option<&[i64]>,
) -> Result<(u32, u32), AppError> {
    let (width, height) = match declared_shape {
        Some([_, _, h, w]) if *h > 0 && *w > 0 => {
            let width = u32::try_from(*w).map_err(|_| {
                AppError::ErrValidation(format!(
                    "ONNX model declares invalid input width dimension: {w}"
                ))
            })?;
            let height = u32::try_from(*h).map_err(|_| {
                AppError::ErrValidation(format!(
                    "ONNX model declares invalid input height dimension: {h}"
                ))
            })?;
            (width, height)
        }
        Some([_, _, h, _]) if *h > 0 => {
            let height = u32::try_from(*h).map_err(|_| {
                AppError::ErrValidation(format!(
                    "ONNX model declares invalid input height dimension: {h}"
                ))
            })?;
            (spec.default_width, height)
        }
        Some([_, _, _, w]) if *w > 0 => {
            let width = u32::try_from(*w).map_err(|_| {
                AppError::ErrValidation(format!(
                    "ONNX model declares invalid input width dimension: {w}"
                ))
            })?;
            (width, spec.default_height)
        }
        _ => (spec.default_width, spec.default_height),
    };

    if width == 0
        || height == 0
        || width > MAX_SEGMENTATION_INPUT_DIM
        || height > MAX_SEGMENTATION_INPUT_DIM
    {
        return Err(AppError::ErrValidation(format!(
            "Segmentation input dimensions {width}x{height} are outside supported bounds (1..={MAX_SEGMENTATION_INPUT_DIM})"
        )));
    }

    Ok((width, height))
}

/// Preprocesses `image` into an NCHW `[1, 3, target_height, target_width]` float32 tensor
/// normalized with `spec.mean` and `spec.std`.
pub fn preprocess_rgb_to_nchw_f32(
    image: &DynamicImage,
    target_width: u32,
    target_height: u32,
    spec: &RemoveBgModelSpec,
) -> Result<Vec<f32>, AppError> {
    if image.width() == 0 || image.height() == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot preprocess a zero-sized image for background removal".to_string(),
        ));
    }
    if target_width == 0
        || target_height == 0
        || target_width > MAX_SEGMENTATION_INPUT_DIM
        || target_height > MAX_SEGMENTATION_INPUT_DIM
    {
        return Err(AppError::ErrValidation(format!(
            "Invalid target segmentation dimensions {target_width}x{target_height}"
        )));
    }
    if spec.std.iter().any(|&s| !s.is_finite() || s <= 0.0) {
        return Err(AppError::ErrValidation(
            "Model normalization std values must be strictly positive finite numbers".to_string(),
        ));
    }

    let rgb = image.to_rgb8();
    let resized = if rgb.width() == target_width && rgb.height() == target_height {
        rgb
    } else {
        resize(&rgb, target_width, target_height, FilterType::Triangle)
    };

    let plane_len = (target_width as usize)
        .checked_mul(target_height as usize)
        .ok_or_else(|| {
            AppError::ErrValidation("Segmentation tensor spatial size overflowed".to_string())
        })?;
    let total_len = plane_len.checked_mul(3).ok_or_else(|| {
        AppError::ErrValidation("Segmentation tensor channel size overflowed".to_string())
    })?;

    let mut tensor = vec![0.0_f32; total_len];
    let (plane_r, rest) = tensor.split_at_mut(plane_len);
    let (plane_g, plane_b) = rest.split_at_mut(plane_len);

    let inv_255 = 1.0_f32 / 255.0_f32;
    let [mean_r, mean_g, mean_b] = spec.mean;
    let [inv_std_r, inv_std_g, inv_std_b] = [
        1.0_f32 / spec.std[0],
        1.0_f32 / spec.std[1],
        1.0_f32 / spec.std[2],
    ];

    for (idx, pixel) in resized.pixels().enumerate() {
        let [r, g, b] = pixel.0;
        plane_r[idx] = (f32::from(r) * inv_255 - mean_r) * inv_std_r;
        plane_g[idx] = (f32::from(g) * inv_255 - mean_g) * inv_std_g;
        plane_b[idx] = (f32::from(b) * inv_255 - mean_b) * inv_std_b;
    }

    Ok(tensor)
}

/// Converts a raw ONNX segmentation output tensor (`[1, 1, H, W]`, `[1, H, W]`, or `[H, W]`)
/// into a full-resolution [`RemoveBgMask`] matching `(orig_width, orig_height)`.
///
/// Blank/constant masks (all foreground or all background) are handled cleanly with zero
/// division-by-zero risk.
pub fn postprocess_mask_tensor(
    shape: &[i64],
    data: &[f32],
    orig_width: u32,
    orig_height: u32,
    activation: MaskOutputActivation,
) -> Result<RemoveBgMask, AppError> {
    if orig_width == 0 || orig_height == 0 {
        return Err(AppError::ErrValidation(
            "Original image dimensions must be non-zero".to_string(),
        ));
    }

    let (mask_width, mask_height) = extract_mask_spatial_dims(shape)?;
    let expected_len = (mask_width as usize)
        .checked_mul(mask_height as usize)
        .ok_or_else(|| AppError::ErrValidation("Output mask dimensions overflowed".to_string()))?;

    if data.len() < expected_len {
        return Err(AppError::ErrImageDecode(format!(
            "Segmentation output tensor has {} elements, expected at least {expected_len} for shape {shape:?}",
            data.len()
        )));
    }
    let slice = &data[..expected_len];

    let apply_sigmoid = match activation {
        MaskOutputActivation::Sigmoid => true,
        MaskOutputActivation::AutoSigmoidOrClamp => requires_sigmoid(slice),
    };

    let mut mask_u8 = Vec::with_capacity(expected_len);
    for &raw in slice {
        let prob = activate_value(raw, apply_sigmoid);
        mask_u8.push((prob * 255.0_f32).round() as u8);
    }

    if mask_width == orig_width && mask_height == orig_height {
        return RemoveBgMask::from_alpha(orig_width, orig_height, mask_u8);
    }

    let low_res = GrayImage::from_raw(mask_width, mask_height, mask_u8).ok_or_else(|| {
        AppError::ErrImageDecode("Failed to construct intermediate grayscale mask".to_string())
    })?;
    let resized = resize(&low_res, orig_width, orig_height, FilterType::Triangle);

    RemoveBgMask::from_alpha(orig_width, orig_height, resized.into_raw())
}

fn extract_mask_spatial_dims(shape: &[i64]) -> Result<(u32, u32), AppError> {
    let (h, w) = match shape {
        [n, c, h, w] if *n >= 1 && *c >= 1 && *h > 0 && *w > 0 => (*h, *w),
        [n, h, w] if *n >= 1 && *h > 0 && *w > 0 => (*h, *w),
        [h, w] if *h > 0 && *w > 0 => (*h, *w),
        _ => {
            return Err(AppError::ErrImageDecode(format!(
                "Unsupported segmentation output tensor shape {shape:?}; expected [1, 1, H, W], [1, H, W], or [H, W]"
            )));
        }
    };

    let width = u32::try_from(w).map_err(|_| {
        AppError::ErrImageDecode(format!("Invalid segmentation output width dimension: {w}"))
    })?;
    let height = u32::try_from(h).map_err(|_| {
        AppError::ErrImageDecode(format!("Invalid segmentation output height dimension: {h}"))
    })?;

    Ok((width, height))
}

fn requires_sigmoid(values: &[f32]) -> bool {
    const EPSILON: f32 = 1e-4;
    values
        .iter()
        .any(|&v| v.is_finite() && !(-EPSILON..=1.0 + EPSILON).contains(&v))
}

#[inline]
fn activate_value(raw: f32, apply_sigmoid: bool) -> f32 {
    if raw.is_nan() {
        return 0.0;
    }
    if raw.is_infinite() {
        return if raw.is_sign_positive() { 1.0 } else { 0.0 };
    }
    if apply_sigmoid {
        let clamped_logit = raw.clamp(-88.0, 88.0);
        (1.0_f32 / (1.0_f32 + (-clamped_logit).exp())).clamp(0.0, 1.0)
    } else {
        raw.clamp(0.0, 1.0)
    }
}
