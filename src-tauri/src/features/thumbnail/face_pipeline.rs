use crate::features::thumbnail::dto::{
    YtCanvasAspect, YtFaceBlendRect, YtFaceCutoutMetadata, YtFaceWarning,
};
use crate::features::thumbnail::yunet::inspect_first_input;
use crate::model::catalog::ModelFeature;
use crate::model::error::AppError;
use crate::services::config_store::ConfigStore;
use crate::services::image_ops::{open_validated_reader, validate_dimensions, validate_input_path};
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::ModelManager;
use crate::services::ort_runtime::{OrtInferenceError, OrtRuntimeCore, OrtSessionFactory};
use image::imageops::{FilterType, crop_imm, resize};
use image::metadata::Orientation;
use image::{DynamicImage, GrayImage, ImageDecoder, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use ort::session::Session;
use ort::value::Tensor;
use std::path::Path;
use tokio_util::sync::CancellationToken;

const IMAGENET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const IMAGENET_STD: [f32; 3] = [0.229, 0.224, 0.225];
const ISNET_MEAN: [f32; 3] = [0.5, 0.5, 0.5];
const ISNET_STD: [f32; 3] = [1.0, 1.0, 1.0];
const DEFAULT_CUTOUT_INPUT_DIM: u32 = 1024;
const MAX_CUTOUT_INPUT_DIM: u32 = 2048;
const MAX_DIRECT_UPSCALE_TILE: u32 = 512;
const MAX_STATIC_UPSCALE_DIM: u32 = 1024;
/// Maximum edge length retained for working face cutouts so harmonization stays fast (< 50 ms)
/// and memory-bounded on 8 GB laptops (matches 1280x720 / 720x1280 thumbnail canvas bounds).
pub const MAX_WORKING_CUTOUT_EDGE: u32 = 1280;

/// Prepared RGBA user face cutout produced by [`prepare_user_face`] (`FR-YT-06`).
#[derive(Debug, Clone)]
pub struct PreparedUserFace {
    pub cutout_rgba: RgbaImage,
    pub metadata: YtFaceCutoutMetadata,
    pub warnings: Vec<YtFaceWarning>,
}

/// Final harmonized user face output ready for `result` rendering and `Edit` Konva layers.
#[derive(Debug, Clone)]
pub struct HarmonizedFaceOutput {
    pub harmonized_rgba: RgbaImage,
    pub composited_rgb: RgbImage,
    pub blend_rect: YtFaceBlendRect,
    pub warnings: Vec<YtFaceWarning>,
}

/// Self-contained ONNX session seam for user face cutout (`BiRefNet-lite` / `IS-Net`) and
/// conditional quality recovery (`RealPLKSR` / `Real-ESRGAN`) inside `features/thumbnail/`.
pub trait ThumbnailFaceOrtSession {
    fn run_face_cutout(
        &mut self,
        image: &DynamicImage,
        use_isnet_norm: bool,
    ) -> Result<Vec<u8>, OrtInferenceError>;

    fn run_face_upscale(&mut self, tile: &RgbImage) -> Result<RgbImage, OrtInferenceError>;
}

impl ThumbnailFaceOrtSession for Session {
    fn run_face_cutout(
        &mut self,
        image: &DynamicImage,
        use_isnet_norm: bool,
    ) -> Result<Vec<u8>, OrtInferenceError> {
        let (input_name, declared_shape) = inspect_first_input(self);
        let (target_w, target_h) = resolve_cutout_dims(declared_shape.as_deref())?;
        let (mean, std) = if use_isnet_norm {
            (ISNET_MEAN, ISNET_STD)
        } else {
            (IMAGENET_MEAN, IMAGENET_STD)
        };

        let rgb = image.to_rgb8();
        let resized = if rgb.width() == target_w && rgb.height() == target_h {
            rgb
        } else {
            resize(&rgb, target_w, target_h, FilterType::Triangle)
        };

        let plane_len = (target_w as usize) * (target_h as usize);
        let mut tensor_data = vec![0.0_f32; plane_len * 3];
        let (r_plane, rest) = tensor_data.split_at_mut(plane_len);
        let (g_plane, b_plane) = rest.split_at_mut(plane_len);
        let inv_255 = 1.0_f32 / 255.0_f32;
        for (idx, px) in resized.pixels().enumerate() {
            r_plane[idx] = (f32::from(px[0]) * inv_255 - mean[0]) / std[0];
            g_plane[idx] = (f32::from(px[1]) * inv_255 - mean[1]) / std[1];
            b_plane[idx] = (f32::from(px[2]) * inv_255 - mean[2]) / std[2];
        }

        let input_tensor = Tensor::from_array((
            [1usize, 3usize, target_h as usize, target_w as usize],
            tensor_data.into_boxed_slice(),
        ))?;
        let outputs = self.run(ort::inputs![input_name.as_str() => input_tensor])?;
        if outputs.len() == 0 {
            return Err(OrtInferenceError::Execution(
                "Face cutout ONNX model returned zero output tensors".to_string(),
            ));
        }

        let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;
        let dims: Vec<i64> = shape.iter().copied().collect();
        let (mask_w, mask_h) = extract_mask_dims(&dims)?;
        let expected = (mask_w as usize) * (mask_h as usize);
        if data.len() < expected {
            return Err(OrtInferenceError::Execution(format!(
                "Face cutout output shorter than expected {expected} elements"
            )));
        }

        let slice = &data[..expected];
        let apply_sigmoid = if use_isnet_norm {
            slice
                .iter()
                .any(|&v| v.is_finite() && !(-0.001..=1.001).contains(&v))
        } else {
            true
        };

        let mut alpha_low = Vec::with_capacity(expected);
        for &raw in slice {
            let prob = if !raw.is_finite() {
                0.0
            } else if apply_sigmoid {
                1.0 / (1.0 + (-raw.clamp(-40.0, 40.0)).exp())
            } else {
                raw.clamp(0.0, 1.0)
            };
            alpha_low.push((prob * 255.0).round() as u8);
        }

        if mask_w == image.width() && mask_h == image.height() {
            return Ok(alpha_low);
        }

        let low_gray = GrayImage::from_raw(mask_w, mask_h, alpha_low).ok_or_else(|| {
            AppError::ErrImageDecode("Failed constructing face cutout alpha buffer".to_string())
        })?;
        Ok(resize(
            &low_gray,
            image.width(),
            image.height(),
            FilterType::Triangle,
        )
        .into_raw())
    }

    fn run_face_upscale(&mut self, tile: &RgbImage) -> Result<RgbImage, OrtInferenceError> {
        let (input_name, declared_in) = inspect_first_input(self);
        let static_hw = match declared_in.as_deref() {
            Some([_, _, h, w]) if *h > 0 && *w > 0 => {
                let sw = u32::try_from(*w).map_err(|_| {
                    AppError::ErrValidation(format!("Invalid static upscale input width: {w}"))
                })?;
                let sh = u32::try_from(*h).map_err(|_| {
                    AppError::ErrValidation(format!("Invalid static upscale input height: {h}"))
                })?;
                if sw > MAX_STATIC_UPSCALE_DIM || sh > MAX_STATIC_UPSCALE_DIM {
                    return Err(OrtInferenceError::App(AppError::ErrValidation(format!(
                        "Static face upscale model input {sw}x{sh} exceeds safe bound {MAX_STATIC_UPSCALE_DIM}"
                    ))));
                }
                Some((sw, sh))
            }
            _ => None,
        };

        let (src_w, src_h) = tile.dimensions();
        if src_w == 0 || src_h == 0 {
            return Err(OrtInferenceError::App(AppError::ErrImageDecode(
                "Cannot upscale a zero-sized face cutout".to_string(),
            )));
        }

        // Honor exact static model shape without clamping; cap dynamic models to <= 512px.
        let (run_w, run_h) = match static_hw {
            Some((sw, sh)) => (sw, sh),
            None if src_w <= MAX_DIRECT_UPSCALE_TILE && src_h <= MAX_DIRECT_UPSCALE_TILE => {
                (src_w, src_h)
            }
            None => {
                let ratio = (MAX_DIRECT_UPSCALE_TILE as f32) / (src_w.max(src_h) as f32);
                (
                    ((src_w as f32) * ratio).round().max(1.0) as u32,
                    ((src_h as f32) * ratio).round().max(1.0) as u32,
                )
            }
        };

        let working = if run_w == src_w && run_h == src_h {
            tile.clone()
        } else {
            resize(tile, run_w, run_h, FilterType::Triangle)
        };

        let plane_len = (run_w as usize) * (run_h as usize);
        let mut input_data = vec![0.0_f32; plane_len * 3];
        let (r_plane, rest) = input_data.split_at_mut(plane_len);
        let (g_plane, b_plane) = rest.split_at_mut(plane_len);
        let inv_255 = 1.0_f32 / 255.0_f32;
        for (idx, px) in working.pixels().enumerate() {
            r_plane[idx] = f32::from(px[0]) * inv_255;
            g_plane[idx] = f32::from(px[1]) * inv_255;
            b_plane[idx] = f32::from(px[2]) * inv_255;
        }

        let input_tensor = Tensor::from_array((
            [1usize, 3usize, run_h as usize, run_w as usize],
            input_data.into_boxed_slice(),
        ))?;
        let outputs = self.run(ort::inputs![input_name.as_str() => input_tensor])?;
        if outputs.len() == 0 {
            return Err(OrtInferenceError::Execution(
                "Face upscale ONNX model returned zero output tensors".to_string(),
            ));
        }

        let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;
        let dims: Vec<i64> = shape.iter().copied().collect();
        let (out_w, out_h) = extract_rgb_dims(&dims)?;
        let out_plane = (out_w as usize) * (out_h as usize);
        if data.len() < out_plane * 3 {
            return Err(OrtInferenceError::Execution(format!(
                "Face upscale output shorter than expected {} elements",
                out_plane * 3
            )));
        }

        let mut raw_rgb = vec![0u8; out_plane * 3];
        for idx in 0..out_plane {
            let base = idx * 3;
            raw_rgb[base] = clamp_unit_to_u8(data[idx]);
            raw_rgb[base + 1] = clamp_unit_to_u8(data[out_plane + idx]);
            raw_rgb[base + 2] = clamp_unit_to_u8(data[out_plane * 2 + idx]);
        }

        let raw_img = RgbImage::from_raw(out_w, out_h, raw_rgb).ok_or_else(|| {
            AppError::ErrImageDecode("Failed constructing upscaled face RGB image".to_string())
        })?;

        // Trust the real ONNX output ratio directly (never guess from model_id) and cap to
        // MAX_WORKING_CUTOUT_EDGE while preserving exact source aspect ratio.
        let inferred_scale = ((out_h as f32) / (run_h as f32)).round().clamp(1.0, 4.0) as u32;
        let (desired_w, desired_h) = cap_dimensions_preserving_aspect(
            src_w.saturating_mul(inferred_scale),
            src_h.saturating_mul(inferred_scale),
            MAX_WORKING_CUTOUT_EDGE,
        );
        if out_w == desired_w && out_h == desired_h {
            Ok(raw_img)
        } else {
            Ok(resize(&raw_img, desired_w, desired_h, FilterType::Lanczos3))
        }
    }
}

fn cap_dimensions_preserving_aspect(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    let max_dim = w.max(h);
    if max_dim <= max_edge || max_dim == 0 {
        return (w.max(1), h.max(1));
    }
    let ratio = (max_edge as f32) / (max_dim as f32);
    (
        ((w as f32) * ratio).round().max(1.0) as u32,
        ((h as f32) * ratio).round().max(1.0) as u32,
    )
}

fn cap_rgba_working_size(rgba: RgbaImage) -> RgbaImage {
    let (w, h) = rgba.dimensions();
    let (cw, ch) = cap_dimensions_preserving_aspect(w, h, MAX_WORKING_CUTOUT_EDGE);
    if cw == w && ch == h {
        rgba
    } else {
        resize(&rgba, cw, ch, FilterType::Lanczos3)
    }
}

fn resolve_cutout_dims(declared_shape: Option<&[i64]>) -> Result<(u32, u32), AppError> {
    let (w, h) = match declared_shape {
        Some([_, _, h, w]) if *h > 0 && *w > 0 => (
            u32::try_from(*w)
                .map_err(|_| AppError::ErrValidation(format!("Invalid cutout input width: {w}")))?,
            u32::try_from(*h).map_err(|_| {
                AppError::ErrValidation(format!("Invalid cutout input height: {h}"))
            })?,
        ),
        _ => (DEFAULT_CUTOUT_INPUT_DIM, DEFAULT_CUTOUT_INPUT_DIM),
    };
    if w == 0 || h == 0 || w > MAX_CUTOUT_INPUT_DIM || h > MAX_CUTOUT_INPUT_DIM {
        return Err(AppError::ErrValidation(format!(
            "Face cutout input dimensions {w}x{h} outside supported bounds"
        )));
    }
    Ok((w, h))
}

fn extract_mask_dims(shape: &[i64]) -> Result<(u32, u32), AppError> {
    let (h, w) = match shape {
        [n, c, h, w] if *n >= 1 && *c >= 1 && *h > 0 && *w > 0 => (*h, *w),
        [n, h, w] if *n >= 1 && *h > 0 && *w > 0 => (*h, *w),
        [h, w] if *h > 0 && *w > 0 => (*h, *w),
        _ => {
            return Err(AppError::ErrImageDecode(format!(
                "Unsupported face cutout output tensor shape {shape:?}"
            )));
        }
    };
    Ok((w as u32, h as u32))
}

fn extract_rgb_dims(shape: &[i64]) -> Result<(u32, u32), AppError> {
    let (h, w) = match shape {
        [n, c, h, w] if *n >= 1 && *c == 3 && *h > 0 && *w > 0 => (*h, *w),
        [c, h, w] if *c == 3 && *h > 0 && *w > 0 => (*h, *w),
        _ => {
            return Err(AppError::ErrImageDecode(format!(
                "Unsupported face upscale output tensor shape {shape:?}"
            )));
        }
    };
    Ok((w as u32, h as u32))
}

#[inline]
fn clamp_unit_to_u8(v: f32) -> u8 {
    if !v.is_finite() {
        return if v.is_sign_positive() && v.is_infinite() {
            255
        } else {
            0
        };
    }
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Validates and decodes an optional user face photo (`JPEG`, `PNG`, or `WebP` only) with
/// EXIF orientation applied before segmentation or cropping (`FR-YT-06`, Review Focus #2).
pub fn load_validated_user_face_image(path: &Path) -> Result<DynamicImage, AppError> {
    validate_input_path(path)?;
    let reader = open_validated_reader(path)?;
    match reader.format() {
        Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP) => {}
        Some(other) => {
            return Err(AppError::ErrValidation(format!(
                "Unsupported custom face format '{other:?}'; use JPEG, PNG, or WebP"
            )));
        }
        None => {
            return Err(AppError::ErrImageDecode(
                "Unrecognized custom face image format; use JPEG, PNG, or WebP".to_string(),
            ));
        }
    }

    let mut decoder = reader.into_decoder().map_err(|err| {
        AppError::ErrImageDecode(format!("Failed to initialize custom face decoder: {err}"))
    })?;
    let (raw_w, raw_h) = decoder.dimensions();
    if raw_w == 0 || raw_h == 0 {
        return Err(AppError::ErrImageDecode(
            "Custom face image has zero width or height".to_string(),
        ));
    }
    validate_dimensions(raw_w, raw_h)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);

    let mut decoded = DynamicImage::from_decoder(decoder).map_err(|err| {
        AppError::ErrImageDecode(format!("Failed to decode custom face image: {err}"))
    })?;
    if orientation != Orientation::NoTransforms {
        decoded.apply_orientation(orientation);
    }
    validate_dimensions(decoded.width(), decoded.height())?;
    Ok(decoded)
}

/// Generates a deterministic feathered oval portrait cutout fallback when `BiRefNet-lite` is
/// unavailable or produces an empty mask (`FR-YT-06`, Review Focus #3).
pub fn create_feathered_oval_cutout(image: &DynamicImage) -> RgbaImage {
    let rgb = image.to_rgb8();
    let (w, h) = rgb.dimensions();
    let mut out = RgbaImage::new(w, h);
    let cx = (w as f32) * 0.5;
    let cy = (h as f32) * 0.5;
    let rx = ((w as f32) * 0.44).max(1.0);
    let ry = ((h as f32) * 0.46).max(1.0);

    for y in 0..h {
        for x in 0..w {
            let nx = ((x as f32) - cx) / rx;
            let ny = ((y as f32) - cy) / ry;
            let dist = (nx * nx + ny * ny).sqrt();
            let alpha = if dist <= 0.82 {
                255u8
            } else if dist >= 1.0 {
                0u8
            } else {
                let t = (dist - 0.82) / 0.18;
                let smooth = 0.5 * (1.0 + (t * std::f32::consts::PI).cos());
                (smooth * 255.0).clamp(0.0, 255.0).round() as u8
            };
            let px = rgb.get_pixel(x, y).0;
            out.put_pixel(x, y, Rgba([px[0], px[1], px[2], alpha]));
        }
    }
    out
}

fn target_face_height_for_aspect(aspect: YtCanvasAspect) -> u32 {
    match aspect {
        YtCanvasAspect::Landscape16x9 => 560,
        YtCanvasAspect::Portrait9x16 => 768,
    }
}

fn resolve_installed_cutout_model(
    config_store: &ConfigStore,
    model_manager: &ModelManager,
) -> Option<String> {
    let mut candidates: Vec<String> = vec!["birefnet-lite".to_string()];
    if let Ok(settings) = config_store.get()
        && let Some(configured) = settings
            .default_models
            .get(ModelFeature::RemoveBg.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    {
        candidates.push(configured);
    }
    candidates.push("isnet-general-use".to_string());
    if let Ok(resolved) = model_manager.load_manifest() {
        for entry in resolved
            .manifest
            .models
            .iter()
            .filter(|m| m.feature == ModelFeature::RemoveBg)
        {
            candidates.push(entry.id.clone());
        }
    }
    candidates
        .into_iter()
        .find(|id| model_manager.resolve_installed_model_path(id).is_ok())
}

fn resolve_installed_upscale_model(
    config_store: &ConfigStore,
    model_manager: &ModelManager,
) -> Option<String> {
    // Prefer photo-faithful RealPLKSR (x2/x4) then fast realesr-general-x4v3 (`FR-YT-06`).
    let mut candidates: Vec<String> = vec![
        "realplksr-x2".to_string(),
        "realplksr-x4".to_string(),
        "realesr-general-x4v3".to_string(),
    ];
    if let Ok(settings) = config_store.get()
        && let Some(configured) = settings
            .default_models
            .get(ModelFeature::Upscale.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    {
        candidates.push(configured);
    }
    if let Ok(resolved) = model_manager.load_manifest() {
        for entry in resolved
            .manifest
            .models
            .iter()
            .filter(|m| m.feature == ModelFeature::Upscale)
        {
            candidates.push(entry.id.clone());
        }
    }
    candidates
        .into_iter()
        .find(|id| model_manager.resolve_installed_model_path(id).is_ok())
}

fn crop_tight_foreground(rgba: &RgbaImage) -> Option<RgbaImage> {
    let (w, h) = rgba.dimensions();
    let total_pixels = (w as usize).saturating_mul(h as usize);
    if total_pixels == 0 {
        return None;
    }

    const FOREGROUND_ALPHA_THRESHOLD: u8 = 128;

    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut fg_pixels = 0usize;

    for y in 0..h {
        for x in 0..w {
            if rgba.get_pixel(x, y)[3] >= FOREGROUND_ALPHA_THRESHOLD {
                fg_pixels += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }

    // Guard empty (< 1%) AND uniform all-opaque (>= 99% with zero background border pixels)
    // masks so a broken cutout falls back cleanly to a feathered oval (Review Focus #3).
    let has_background_border = (0..w).any(|x| {
        rgba.get_pixel(x, 0)[3] < FOREGROUND_ALPHA_THRESHOLD
            || rgba.get_pixel(x, h - 1)[3] < FOREGROUND_ALPHA_THRESHOLD
    }) || (0..h).any(|y| {
        rgba.get_pixel(0, y)[3] < FOREGROUND_ALPHA_THRESHOLD
            || rgba.get_pixel(w - 1, y)[3] < FOREGROUND_ALPHA_THRESHOLD
    });
    if fg_pixels * 100 < total_pixels
        || (fg_pixels * 100 >= total_pixels * 99 && !has_background_border)
        || max_x <= min_x
        || max_y <= min_y
    {
        return None;
    }

    let box_w = max_x - min_x + 1;
    let box_h = max_y - min_y + 1;
    let pad_x = (box_w / 12).max(2);
    let pad_y = (box_h / 12).max(2);
    let x0 = min_x.saturating_sub(pad_x);
    let y0 = min_y.saturating_sub(pad_y);
    let x1 = (max_x + pad_x).min(w - 1);
    let y1 = (max_y + pad_y).min(h - 1);

    let crop_w = x1 - x0 + 1;
    let crop_h = y1 - y0 + 1;
    Some(crop_imm(rgba, x0, y0, crop_w, crop_h).to_image())
}

/// Executes Stage 3 of the `/thumbnail` pipeline (`FR-YT-06`):
/// 1. Validates & decodes user face (`JPEG`/`PNG`/`WebP` + EXIF orientation).
/// 2. Segments foreground via `BiRefNet-lite` / `IS-Net` ONNX (or feathered oval fallback).
/// 3. Conditionally upscales low-resolution cutouts via `RealPLKSR` / `realesr-general-x4v3`
///    (or `Lanczos3` fallback when no upscale model is installed).
pub fn prepare_user_face<F>(
    face_path: &Path,
    target_aspect: YtCanvasAspect,
    config_store: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntimeCore<F>,
    cancel: &CancellationToken,
) -> Result<PreparedUserFace, AppError>
where
    F: OrtSessionFactory,
    F::Session: ThumbnailFaceOrtSession,
{
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let source = load_validated_user_face_image(face_path)?;
    let (source_width, source_height) = (source.width(), source.height());

    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let mut warnings: Vec<YtFaceWarning> = Vec::new();
    let cutout_model_id = resolve_installed_cutout_model(config_store, model_manager);
    let mut cutout_provider = None;
    let mut used_oval_fallback = false;

    let mut cutout_rgba = if let Some(ref model_id) = cutout_model_id {
        let use_isnet = model_id.to_ascii_lowercase().contains("isnet");
        match ort_runtime.run_session(model_id, |session| {
            session.run_face_cutout(&source, use_isnet)
        }) {
            Ok(outcome) => {
                cutout_provider = Some(outcome.active_provider.as_execution_provider());
                if outcome.fallback_to_cpu {
                    warnings.push(YtFaceWarning::CutoutCpuFallback);
                }

                let rgb = source.to_rgb8();
                let mut combined = RgbaImage::new(source_width, source_height);
                for (idx, (dst, src)) in combined.pixels_mut().zip(rgb.pixels()).enumerate() {
                    let alpha = outcome.output.get(idx).copied().unwrap_or(0);
                    *dst = Rgba([src[0], src[1], src[2], alpha]);
                }

                match crop_tight_foreground(&combined) {
                    Some(cropped) => cropped,
                    None => {
                        used_oval_fallback = true;
                        warnings.push(YtFaceWarning::EmptyCutoutMaskFallback);
                        create_feathered_oval_cutout(&source)
                    }
                }
            }
            Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
            Err(err) => {
                log_backend(
                    LogLevel::Warn,
                    "features::thumbnail::face_pipeline",
                    Some("/thumbnail"),
                    &format!(
                        "Face ONNX cutout '{}' failed ({}); falling back to feathered oval",
                        model_id,
                        err.code()
                    ),
                );
                used_oval_fallback = true;
                warnings.push(YtFaceWarning::CutoutModelMissingFallback);
                create_feathered_oval_cutout(&source)
            }
        }
    } else {
        used_oval_fallback = true;
        warnings.push(YtFaceWarning::CutoutModelMissingFallback);
        create_feathered_oval_cutout(&source)
    };

    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    // Cap cutout to thumbnail working bounds before optional upscale / CIELAB harmonization.
    cutout_rgba = cap_rgba_working_size(cutout_rgba);

    let target_height = target_face_height_for_aspect(target_aspect);
    let mut upscaled_via_onnx = false;
    let mut upscale_model_id_used: Option<String> = None;
    let mut upscale_provider = None;

    if cutout_rgba.height() < target_height && cutout_rgba.width() < MAX_WORKING_CUTOUT_EDGE {
        if let Some(upscale_id) = resolve_installed_upscale_model(config_store, model_manager) {
            let (cw, ch) = cutout_rgba.dimensions();
            let mut rgb_only = RgbImage::new(cw, ch);
            let mut alpha_only = GrayImage::new(cw, ch);
            for y in 0..ch {
                for x in 0..cw {
                    let px = cutout_rgba.get_pixel(x, y).0;
                    rgb_only.put_pixel(x, y, Rgb([px[0], px[1], px[2]]));
                    alpha_only.put_pixel(x, y, image::Luma([px[3]]));
                }
            }

            match ort_runtime
                .run_session(&upscale_id, |session| session.run_face_upscale(&rgb_only))
            {
                Ok(outcome) => {
                    upscale_provider = Some(outcome.active_provider.as_execution_provider());
                    if outcome.fallback_to_cpu {
                        warnings.push(YtFaceWarning::UpscaleCpuFallback);
                    }

                    let up_rgb = outcome.output;
                    let (uw, uh) = up_rgb.dimensions();
                    let up_alpha = resize(&alpha_only, uw, uh, FilterType::Lanczos3);
                    let mut merged = RgbaImage::new(uw, uh);
                    for y in 0..uh {
                        for x in 0..uw {
                            let rgb_px = up_rgb.get_pixel(x, y).0;
                            let a = up_alpha.get_pixel(x, y).0[0];
                            merged.put_pixel(x, y, Rgba([rgb_px[0], rgb_px[1], rgb_px[2], a]));
                        }
                    }
                    cutout_rgba = cap_rgba_working_size(merged);
                    upscaled_via_onnx = true;
                    upscale_model_id_used = Some(upscale_id);
                }
                Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
                Err(err) => {
                    log_backend(
                        LogLevel::Warn,
                        "features::thumbnail::face_pipeline",
                        Some("/thumbnail"),
                        &format!(
                            "Face ONNX upscale '{}' failed ({}); falling back to Lanczos3 resize",
                            upscale_id,
                            err.code()
                        ),
                    );
                    warnings.push(YtFaceWarning::UpscaleModelMissingFallback);
                    let scale = (target_height as f32) / (cutout_rgba.height().max(1) as f32);
                    let (nw, nh) = cap_dimensions_preserving_aspect(
                        ((cutout_rgba.width() as f32) * scale).round().max(1.0) as u32,
                        target_height,
                        MAX_WORKING_CUTOUT_EDGE,
                    );
                    cutout_rgba = resize(&cutout_rgba, nw, nh, FilterType::Lanczos3);
                }
            }
        } else {
            warnings.push(YtFaceWarning::UpscaleModelMissingFallback);
            let scale = (target_height as f32) / (cutout_rgba.height().max(1) as f32);
            let (nw, nh) = cap_dimensions_preserving_aspect(
                ((cutout_rgba.width() as f32) * scale).round().max(1.0) as u32,
                target_height,
                MAX_WORKING_CUTOUT_EDGE,
            );
            cutout_rgba = resize(&cutout_rgba, nw, nh, FilterType::Lanczos3);
        }
    }

    let (cutout_width, cutout_height) = cutout_rgba.dimensions();
    Ok(PreparedUserFace {
        cutout_rgba,
        metadata: YtFaceCutoutMetadata {
            source_width,
            source_height,
            cutout_width,
            cutout_height,
            cutout_model_id,
            cutout_provider,
            used_oval_fallback,
            upscaled_via_onnx,
            upscale_model_id: upscale_model_id_used,
            upscale_provider,
        },
        warnings,
    })
}
