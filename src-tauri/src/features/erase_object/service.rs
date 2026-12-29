use crate::features::erase_object::composite::{
    composite_inpainted_patch_in_place, dilate_binary_mask, extract_non_opaque_alpha,
    recombine_source_alpha,
};
use crate::features::erase_object::dto::{
    DEFAULT_ERASE_MODEL_ID, DEFAULT_MIGAN_PATCH_SIZE, EraseItemResult, EraseJobOptions, EraseMask,
    EraseMaskSource, EraseMemoryResult, EraseOptions, EraseOutputFormat, EraseWarning,
    InpaintModelProfile, LARGE_MASK_WARNING_RATIO, MAX_MASK_DILATE_PX, MAX_MASK_PNG_BYTES,
    MaskRect,
};
use crate::features::erase_object::pipeline::{
    InpaintModelSpec, LamaWorkingSize, compute_crop_context, compute_lama_working_size,
    edge_pad_rgb, postprocess_rgb_tensor_f32, postprocess_rgb_tensor_u8,
    preprocess_mask_to_nchw_f32, preprocess_mask_to_nchw_u8, preprocess_migan_4ch_nchw_f32,
    preprocess_rgb_to_nchw_f32, preprocess_rgb_to_nchw_u8, resize_binary_mask_conservative,
    zero_pad_mask,
};
use crate::model::catalog::ModelFeature;
use crate::model::error::AppError;
use crate::model::image::RgbColor;
use crate::model::job::{JobPayload, MessageParam};
use crate::model::provider::ExecutionProvider;
use crate::model::settings::OutputConfig;
use crate::services::config_store::ConfigStore;
use crate::services::file_ops::{
    OutputNamingOptions, OutputPathResolution, commit_output_atomically, ensure_writable_dir,
};
use crate::services::image_ops::{
    ExtractedMetadata, encode_jpeg_mozjpeg, encode_png_oxipng, encode_webp_libwebp,
    is_animated_gif, is_multipage_tiff, normalize_to_srgb8, open_validated_reader,
    supported_format_name, validate_dimensions, validate_input_path,
};
use crate::services::job_queue::{JobContext, JobResultMap};
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::ModelManager;
use crate::services::ort_runtime::{OrtInferenceError, OrtRuntimeCore, OrtSessionFactory};
use image::imageops::{FilterType, crop_imm, resize};
use image::metadata::Orientation;
use image::{DynamicImage, GrayImage, ImageDecoder, ImageFormat, ImageReader, RgbImage};
use ort::session::Session;
use ort::value::{Tensor, TensorElementType, ValueType};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tokio_util::sync::CancellationToken;

struct DecodedSourceImage {
    image: DynamicImage,
    source_format: String,
    original_size_bytes: u64,
    warnings: Vec<EraseWarning>,
}

/// Shared backend services required to execute an Erase Object job.
pub struct EraseContext<'a, F: OrtSessionFactory> {
    pub config_store: &'a ConfigStore,
    pub model_manager: &'a ModelManager,
    pub ort_runtime: &'a OrtRuntimeCore<F>,
}

/// Output returned by [`erase_dynamic_image`] before encoding/writing.
#[derive(Debug, Clone, PartialEq)]
pub struct EraseInferenceOutput {
    pub image: DynamicImage,
    pub has_alpha: bool,
    pub active_provider: ExecutionProvider,
    pub fallback_to_cpu: bool,
    pub mask_coverage: f32,
    pub crop_rect: MaskRect,
    pub warnings: Vec<EraseWarning>,
}

/// Execution seam implemented by `ort::session::Session` (and test doubles) so `MI-GAN` and
/// `LaMa` inference can run against real ONNX Runtime sessions and deterministic fallback harnesses.
pub trait InpaintSession {
    /// Runs inpainting on a cropped RGB patch + matching binary mask (`0 = keep`, `255 = erase`).
    fn run_inpaint(
        &mut self,
        crop_rgb: &RgbImage,
        crop_mask: &GrayImage,
        spec: &InpaintModelSpec,
    ) -> Result<RgbImage, OrtInferenceError>;
}

struct InputMeta {
    name: String,
    elem_type: TensorElementType,
    channels: Option<i64>,
    static_hw: Option<(u32, u32)>,
}

fn inspect_session_inputs(session: &Session) -> Vec<InputMeta> {
    session
        .inputs()
        .iter()
        .map(|outlet| {
            let name = outlet.name().to_string();
            match outlet.dtype() {
                ValueType::Tensor { ty, shape, .. } => {
                    let dims: Vec<i64> = shape.iter().copied().collect();
                    let (channels, static_hw) = match dims.as_slice() {
                        [_, c, h, w] => {
                            let hw = if *h > 0 && *w > 0 {
                                u32::try_from(*w).ok().zip(u32::try_from(*h).ok())
                            } else {
                                None
                            };
                            (Some(*c), hw)
                        }
                        _ => (None, None),
                    };
                    InputMeta {
                        name,
                        elem_type: *ty,
                        channels,
                        static_hw,
                    }
                }
                _ => InputMeta {
                    name,
                    elem_type: TensorElementType::Float32,
                    channels: None,
                    static_hw: None,
                },
            }
        })
        .collect()
}

impl InpaintSession for Session {
    fn run_inpaint(
        &mut self,
        crop_rgb: &RgbImage,
        crop_mask: &GrayImage,
        spec: &InpaintModelSpec,
    ) -> Result<RgbImage, OrtInferenceError> {
        let inputs_meta = inspect_session_inputs(self);
        if inputs_meta.is_empty() {
            return Err(OrtInferenceError::Execution(
                "ONNX inpainting model declares zero input tensors".to_string(),
            ));
        }

        let (crop_w, crop_h) = crop_rgb.dimensions();
        let primary_static_hw = inputs_meta.iter().find_map(|m| m.static_hw);

        // Prepare working RGB + mask according to profile and model's static vs dynamic shape.
        let (work_rgb, work_mask, padded_from): (
            Cow<'_, RgbImage>,
            Cow<'_, GrayImage>,
            Option<(u32, u32)>,
        ) = match spec.profile {
            InpaintModelProfile::LaMa => {
                match compute_lama_working_size(crop_w, crop_h, primary_static_hw)? {
                    LamaWorkingSize::PadToMultiple { width, height } => {
                        if (width, height) == (crop_w, crop_h) {
                            (Cow::Borrowed(crop_rgb), Cow::Borrowed(crop_mask), None)
                        } else {
                            (
                                Cow::Owned(edge_pad_rgb(crop_rgb, width, height)?),
                                Cow::Owned(zero_pad_mask(crop_mask, width, height)?),
                                Some((crop_w, crop_h)),
                            )
                        }
                    }
                    LamaWorkingSize::Resize { width, height } => {
                        if (width, height) == (crop_w, crop_h) {
                            (Cow::Borrowed(crop_rgb), Cow::Borrowed(crop_mask), None)
                        } else {
                            (
                                Cow::Owned(resize(crop_rgb, width, height, FilterType::Lanczos3)),
                                Cow::Owned(resize_binary_mask_conservative(
                                    crop_mask, width, height,
                                )),
                                None,
                            )
                        }
                    }
                }
            }
            InpaintModelProfile::MiGan => {
                let (target_w, target_h) = if let Some((sw, sh)) = primary_static_hw {
                    (sw, sh)
                } else if crop_w > DEFAULT_MIGAN_PATCH_SIZE || crop_h > DEFAULT_MIGAN_PATCH_SIZE {
                    (spec.default_size, spec.default_size)
                } else {
                    (crop_w, crop_h)
                };
                if (target_w, target_h) == (crop_w, crop_h) {
                    (Cow::Borrowed(crop_rgb), Cow::Borrowed(crop_mask), None)
                } else {
                    (
                        Cow::Owned(resize(crop_rgb, target_w, target_h, FilterType::Lanczos3)),
                        Cow::Owned(resize_binary_mask_conservative(
                            crop_mask, target_w, target_h,
                        )),
                        None,
                    )
                }
            }
        };

        let (work_w, work_h) = work_rgb.dimensions();
        let outputs = if inputs_meta.len() == 1 {
            let meta = &inputs_meta[0];
            if meta.channels == Some(4) {
                let data = preprocess_migan_4ch_nchw_f32(&work_rgb, &work_mask)?;
                let tensor = Tensor::from_array((
                    [1usize, 4usize, work_h as usize, work_w as usize],
                    data.into_boxed_slice(),
                ))?;
                self.run(ort::inputs![meta.name.as_str() => tensor])?
            } else {
                return Err(OrtInferenceError::Execution(format!(
                    "Unsupported single-input inpainting model '{}' with channels {:?}",
                    meta.name, meta.channels
                )));
            }
        } else {
            // Two-input models (LaMa or MI-GAN image + mask).
            let (img_meta, mask_meta) = resolve_image_and_mask_inputs(&inputs_meta);
            if img_meta.elem_type == TensorElementType::Uint8
                && mask_meta.elem_type == TensorElementType::Uint8
            {
                let img_data = preprocess_rgb_to_nchw_u8(&work_rgb)?;
                let mask_data = preprocess_mask_to_nchw_u8(&work_mask, spec.mask_polarity)?;
                let img_tensor = Tensor::from_array((
                    [1usize, 3usize, work_h as usize, work_w as usize],
                    img_data.into_boxed_slice(),
                ))?;
                let mask_tensor = Tensor::from_array((
                    [1usize, 1usize, work_h as usize, work_w as usize],
                    mask_data.into_boxed_slice(),
                ))?;
                self.run(ort::inputs![
                    img_meta.name.as_str() => img_tensor,
                    mask_meta.name.as_str() => mask_tensor,
                ])?
            } else {
                let zero_mask = if spec.zero_masked_rgb {
                    Some(work_mask.as_ref())
                } else {
                    None
                };
                let img_data = preprocess_rgb_to_nchw_f32(&work_rgb, spec.image_range, zero_mask)?;
                let mask_data = preprocess_mask_to_nchw_f32(&work_mask, spec.mask_polarity)?;
                let img_tensor = Tensor::from_array((
                    [1usize, 3usize, work_h as usize, work_w as usize],
                    img_data.into_boxed_slice(),
                ))?;
                let mask_tensor = Tensor::from_array((
                    [1usize, 1usize, work_h as usize, work_w as usize],
                    mask_data.into_boxed_slice(),
                ))?;
                self.run(ort::inputs![
                    img_meta.name.as_str() => img_tensor,
                    mask_meta.name.as_str() => mask_tensor,
                ])?
            }
        };

        if outputs.len() == 0 {
            return Err(OrtInferenceError::Execution(
                "ONNX inpainting model returned zero output tensors".to_string(),
            ));
        }

        let is_u8_out = matches!(
            outputs[0].dtype(),
            ValueType::Tensor {
                ty: TensorElementType::Uint8,
                ..
            }
        );

        let raw_patch = if is_u8_out {
            let (shape, data) = outputs[0].try_extract_tensor::<u8>()?;
            let dims: Vec<i64> = shape.iter().copied().collect();
            postprocess_rgb_tensor_u8(&dims, data, work_w, work_h)?
        } else {
            let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;
            let dims: Vec<i64> = shape.iter().copied().collect();
            postprocess_rgb_tensor_f32(&dims, data, work_w, work_h)?
        };

        if let Some((orig_w, orig_h)) = padded_from {
            Ok(crop_imm(&raw_patch, 0, 0, orig_w, orig_h).to_image())
        } else {
            Ok(raw_patch)
        }
    }
}

fn resolve_image_and_mask_inputs(inputs: &[InputMeta]) -> (&InputMeta, &InputMeta) {
    let mask_idx = inputs
        .iter()
        .position(|m| m.channels == Some(1) || m.name.to_ascii_lowercase().contains("mask"))
        .unwrap_or(1);
    let img_idx = inputs
        .iter()
        .enumerate()
        .find(|(idx, m)| *idx != mask_idx && m.channels == Some(3))
        .map(|(idx, _)| idx)
        .unwrap_or(if mask_idx == 0 { 1 } else { 0 });
    (&inputs[img_idx], &inputs[mask_idx])
}

/// Resolves the active Erase Object model ID and matching [`InpaintModelProfile`].
pub fn resolve_erase_model(
    options: &EraseOptions,
    config_store: &ConfigStore,
    model_manager: &ModelManager,
) -> Result<(String, InpaintModelProfile), AppError> {
    let model_id = if let Some(ref explicit_id) = options.model_id {
        let trimmed = explicit_id.trim();
        if trimmed.is_empty() {
            return Err(AppError::ErrValidation(
                "model_id must not be empty when specified".to_string(),
            ));
        }
        trimmed.to_string()
    } else if let Some(explicit_profile) = options.model_profile {
        explicit_profile.default_model_id().to_string()
    } else {
        let configured_default = config_store
            .get()?
            .default_models
            .get(ModelFeature::EraseObject.as_str())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());

        if let Some(configured) = configured_default {
            configured
        } else if let Ok(resolved) = model_manager.load_manifest() {
            resolved
                .manifest
                .models
                .iter()
                .find(|entry| entry.feature == ModelFeature::EraseObject && entry.default)
                .or_else(|| {
                    resolved
                        .manifest
                        .models
                        .iter()
                        .find(|entry| entry.feature == ModelFeature::EraseObject)
                })
                .map(|entry| entry.id.clone())
                .unwrap_or_else(|| DEFAULT_ERASE_MODEL_ID.to_string())
        } else {
            DEFAULT_ERASE_MODEL_ID.to_string()
        }
    };

    let profile = options
        .model_profile
        .unwrap_or_else(|| InpaintModelProfile::from_model_id(&model_id));

    Ok((model_id, profile))
}

/// Runs local ONNX inpainting (`MI-GAN` or `LaMa`) on a decoded [`DynamicImage`] + source-resolution
/// binary [`EraseMask`] via `ort_runtime`.
pub fn erase_dynamic_image<F>(
    image: &DynamicImage,
    mask: &EraseMask,
    model_id: &str,
    profile: InpaintModelProfile,
    options: &EraseOptions,
    ort_runtime: &OrtRuntimeCore<F>,
) -> Result<EraseInferenceOutput, AppError>
where
    F: OrtSessionFactory,
    F::Session: InpaintSession,
{
    let token = CancellationToken::new();
    erase_dynamic_image_with_cancel(
        image,
        mask,
        (model_id, profile),
        options,
        ort_runtime,
        &token,
    )
}

/// Runs local ONNX inpainting with cooperative [`CancellationToken`] support.
pub fn erase_dynamic_image_with_cancel<F>(
    image: &DynamicImage,
    mask: &EraseMask,
    model: (&str, InpaintModelProfile),
    options: &EraseOptions,
    ort_runtime: &OrtRuntimeCore<F>,
    cancel_token: &CancellationToken,
) -> Result<EraseInferenceOutput, AppError>
where
    F: OrtSessionFactory,
    F::Session: InpaintSession,
{
    let (model_id, profile) = model;
    options.validate()?;
    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let (img_w, img_h) = (image.width(), image.height());
    if img_w == 0 || img_h == 0 {
        return Err(AppError::ErrImageDecode(
            "Source image has zero width or height".to_string(),
        ));
    }
    if (mask.width(), mask.height()) != (img_w, img_h) {
        return Err(AppError::ErrValidation(format!(
            "Erase mask dimensions {}x{} do not match source image dimensions {img_w}x{img_h}",
            mask.width(),
            mask.height()
        )));
    }

    let Some(mask_bbox) = mask.bounding_box() else {
        return Err(AppError::ErrValidation(
            "Erase mask is empty; paint over an area to erase first".to_string(),
        ));
    };

    let mask_coverage = mask.coverage_ratio();
    let mut warnings = Vec::new();
    if profile == InpaintModelProfile::MiGan && mask_coverage > LARGE_MASK_WARNING_RATIO {
        warnings.push(EraseWarning::LargeMaskForMiGan {
            coverage_ratio: mask_coverage,
        });
    }

    let crop_rect = compute_crop_context(
        img_w,
        img_h,
        mask_bbox,
        profile,
        options.crop_context_margin_px,
    )?;

    let source_alpha = extract_non_opaque_alpha(image);
    let mut source_rgb = image.to_rgb8();

    let crop_rgb = crop_imm(
        &source_rgb,
        crop_rect.x,
        crop_rect.y,
        crop_rect.width,
        crop_rect.height,
    )
    .to_image();
    let crop_mask = mask.crop_gray_image(crop_rect)?;

    // Dilate the inference mask before running the model so border halos/fringes are genuinely
    // erased by the generator instead of surviving into the feathered composite transition.
    let model_dilate_px = options
        .mask_dilate_px
        .saturating_add(options.mask_feather_px / 2)
        .min(MAX_MASK_DILATE_PX);
    let inpaint_mask: Cow<'_, GrayImage> = if model_dilate_px > 0 {
        Cow::Owned(dilate_binary_mask(&crop_mask, model_dilate_px))
    } else {
        Cow::Borrowed(&crop_mask)
    };

    let spec = InpaintModelSpec::for_profile(profile);

    let infer_start = Instant::now();
    let outcome = match ort_runtime.run_session(model_id, |session| {
        if cancel_token.is_cancelled() {
            return Err(OrtInferenceError::App(AppError::ErrCancelled));
        }
        session.run_inpaint(&crop_rgb, &inpaint_mask, &spec)
    }) {
        Ok(outcome) => outcome,
        Err(AppError::ErrGpuExecution(dml_reason)) => {
            if cancel_token.is_cancelled() {
                return Err(AppError::ErrCancelled);
            }
            log_backend(
                LogLevel::Warn,
                "features::erase_object",
                Some("/remove-object"),
                &format!(
                    "DirectML execution failed for inpaint model '{model_id}', retrying on CPU execution provider: {dml_reason}"
                ),
            );
            let mut cpu_outcome = ort_runtime.run_session_with_provider(
                model_id,
                ExecutionProvider::Cpu,
                |session| {
                    if cancel_token.is_cancelled() {
                        return Err(OrtInferenceError::App(AppError::ErrCancelled));
                    }
                    session.run_inpaint(&crop_rgb, &inpaint_mask, &spec)
                },
            )?;
            cpu_outcome.requested_provider = ExecutionProvider::DirectMl;
            cpu_outcome.fallback_to_cpu = true;
            cpu_outcome.fallback_reason = Some(dml_reason);
            cpu_outcome
        }
        Err(err) => return Err(err),
    };
    let inference_ms = infer_start.elapsed().as_millis() as u64;

    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let fallback_reason = outcome.fallback_reason.clone();
    if outcome.fallback_to_cpu {
        warnings.push(EraseWarning::CpuFallback {
            reason: outcome
                .fallback_reason
                .unwrap_or_else(|| "DirectML execution failed; fell back to CPU EP".to_string()),
        });
    }

    let composite_start = Instant::now();
    composite_inpainted_patch_in_place(
        &mut source_rgb,
        &outcome.output,
        crop_rect,
        &crop_mask,
        options.mask_dilate_px,
        options.mask_feather_px,
    )?;
    let has_alpha = source_alpha.is_some();
    let final_image = recombine_source_alpha(source_rgb, source_alpha.as_ref())?;
    let composite_ms = composite_start.elapsed().as_millis() as u64;

    let req_ep = match outcome.requested_provider {
        ExecutionProvider::Auto => "auto",
        ExecutionProvider::DirectMl => "direct_ml",
        ExecutionProvider::Cpu => "cpu",
    };
    let adapter = outcome.adapter_name.as_deref().unwrap_or("none");
    let dev = outcome
        .device_id
        .map_or_else(|| "none".to_string(), |id| id.to_string());
    let fb = fallback_reason.as_deref().unwrap_or("none");
    log_backend(
        LogLevel::Info,
        "features::erase_object",
        Some("/remove-object"),
        &format!(
            "Erase inference timings: model='{model_id}' requested_ep={req_ep} active_ep={} adapter='{adapter}' device_id={dev} fallback_reason={fb} crop={}x{} mask_coverage={mask_coverage:.3} inference_ms={inference_ms} composite_ms={composite_ms}",
            outcome.active_provider.as_str(),
            crop_rect.width,
            crop_rect.height
        ),
    );

    Ok(EraseInferenceOutput {
        image: final_image,
        has_alpha,
        active_provider: outcome.active_provider.as_execution_provider(),
        fallback_to_cpu: outcome.fallback_to_cpu,
        mask_coverage,
        crop_rect,
        warnings,
    })
}

/// Erases masked regions of a single image file and returns encoded output bytes in memory.
pub fn erase_image_to_memory<F>(
    input_path: &Path,
    mask: &EraseMask,
    options: &EraseOptions,
    ctx: &EraseContext<'_, F>,
    cancel_token: &CancellationToken,
) -> Result<EraseMemoryResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: InpaintSession,
{
    options.validate()?;
    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let total_start = Instant::now();
    let decode_start = Instant::now();
    let decoded = decode_source_image(input_path)?;
    let decode_ms = decode_start.elapsed().as_millis() as u64;
    let (model_id, model_profile) =
        resolve_erase_model(options, ctx.config_store, ctx.model_manager)?;

    let inference = erase_dynamic_image_with_cancel(
        &decoded.image,
        mask,
        (&model_id, model_profile),
        options,
        ctx.ort_runtime,
        cancel_token,
    )?;

    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let encode_start = Instant::now();
    let bytes = encode_erase_output(&inference.image, options)?;
    let encode_ms = encode_start.elapsed().as_millis() as u64;
    let total_ms = total_start.elapsed().as_millis() as u64;
    let output_size_bytes = bytes.len() as u64;
    let mut warnings = decoded.warnings;
    warnings.extend(inference.warnings);

    log_backend(
        LogLevel::Info,
        "features::erase_object",
        Some("/remove-object"),
        &format!(
            "Erase job timings: model='{model_id}' output={}x{} format={} active_ep={:?} fallback_to_cpu={} decode_ms={decode_ms} encode_ms={encode_ms} total_ms={total_ms}",
            inference.image.width(),
            inference.image.height(),
            options.output_format.format_name(),
            inference.active_provider,
            inference.fallback_to_cpu
        ),
    );

    Ok(EraseMemoryResult {
        bytes,
        model_id,
        model_profile,
        active_provider: inference.active_provider,
        fallback_to_cpu: inference.fallback_to_cpu,
        source_format: decoded.source_format,
        output_format: options.output_format,
        width: inference.image.width(),
        height: inference.image.height(),
        has_alpha: inference.has_alpha,
        mask_coverage: inference.mask_coverage,
        crop_rect: inference.crop_rect,
        original_size_bytes: decoded.original_size_bytes,
        output_size_bytes,
        warnings,
    })
}

/// Erases masked regions of a single image file and atomically writes the output to disk.
pub fn erase_image<F>(
    input_path: &Path,
    mask: &EraseMask,
    output_dir: Option<&Path>,
    options: &EraseOptions,
    default_output_config: &OutputConfig,
    ctx: &EraseContext<'_, F>,
) -> Result<EraseItemResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: InpaintSession,
{
    let token = CancellationToken::new();
    erase_image_with_cancel(
        input_path,
        mask,
        output_dir,
        options,
        default_output_config,
        ctx,
        &token,
    )
}

/// Erases masked regions of a single image file with cooperative cancellation, atomically
/// committing the output to disk only when uncancelled.
pub fn erase_image_with_cancel<F>(
    input_path: &Path,
    mask: &EraseMask,
    output_dir: Option<&Path>,
    options: &EraseOptions,
    default_output_config: &OutputConfig,
    ctx: &EraseContext<'_, F>,
    cancel_token: &CancellationToken,
) -> Result<EraseItemResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: InpaintSession,
{
    options.validate()?;
    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let effective_output_dir = output_dir.or_else(|| {
        default_output_config
            .default_output_dir
            .as_deref()
            .filter(|dir| !dir.trim().is_empty())
            .map(Path::new)
    });

    if let Some(dir) = effective_output_dir {
        ensure_writable_dir(dir)?;
    }

    let suffix_pattern = options
        .suffix_pattern
        .as_deref()
        .unwrap_or(default_output_config.filename_suffix.as_str());
    let conflict_policy = options
        .conflict_policy
        .unwrap_or(default_output_config.conflict_policy);

    let processed = erase_image_to_memory(input_path, mask, options, ctx, cancel_token)?;

    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let naming = OutputNamingOptions {
        output_dir: effective_output_dir,
        suffix_pattern,
        target_extension: Some(processed.output_format.extension()),
        conflict_policy,
    };

    match commit_output_atomically(input_path, &naming, &processed.bytes)? {
        OutputPathResolution::Skip(existing_path) => Ok(EraseItemResult {
            input_path: input_path.to_string_lossy().into_owned(),
            output_path: Some(existing_path.to_string_lossy().into_owned()),
            model_id: processed.model_id,
            model_profile: processed.model_profile,
            active_provider: processed.active_provider,
            fallback_to_cpu: processed.fallback_to_cpu,
            source_format: processed.source_format,
            output_format: processed.output_format,
            width: processed.width,
            height: processed.height,
            has_alpha: processed.has_alpha,
            mask_coverage: processed.mask_coverage,
            crop_rect: processed.crop_rect,
            original_size_bytes: processed.original_size_bytes,
            output_size_bytes: 0,
            skipped: true,
            warnings: processed.warnings,
        }),
        OutputPathResolution::Write(target_path) => Ok(EraseItemResult {
            input_path: input_path.to_string_lossy().into_owned(),
            output_path: Some(target_path.to_string_lossy().into_owned()),
            model_id: processed.model_id,
            model_profile: processed.model_profile,
            active_provider: processed.active_provider,
            fallback_to_cpu: processed.fallback_to_cpu,
            source_format: processed.source_format,
            output_format: processed.output_format,
            width: processed.width,
            height: processed.height,
            has_alpha: processed.has_alpha,
            mask_coverage: processed.mask_coverage,
            crop_rect: processed.crop_rect,
            original_size_bytes: processed.original_size_bytes,
            output_size_bytes: processed.output_size_bytes,
            skipped: false,
            warnings: processed.warnings,
        }),
    }
}

/// Decodes a source-resolution binary [`EraseMask`] from either a file path or a Base64 PNG
/// string (supporting Konva `data:image/png;base64,...` data URLs and alpha-channel overlays).
pub fn load_erase_mask(source: &EraseMaskSource) -> Result<EraseMask, AppError> {
    let decoded = match source {
        EraseMaskSource::Path(path) => {
            validate_input_path(path)?;
            let (w, h) = open_validated_reader(path)?
                .into_dimensions()
                .map_err(|err| {
                    AppError::ErrImageDecode(format!("Failed to read erase mask dimensions: {err}"))
                })?;
            validate_dimensions(w, h)?;
            open_validated_reader(path)?.decode().map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to decode erase mask file: {err}"))
            })?
        }
        EraseMaskSource::PngBase64(raw) => {
            let png_bytes = decode_base64_png_bytes(raw)?;
            let reader = ImageReader::with_format(Cursor::new(&png_bytes), ImageFormat::Png);
            let (w, h) = reader.into_dimensions().map_err(|err| {
                AppError::ErrImageDecode(format!("Invalid PNG erase mask payload: {err}"))
            })?;
            validate_dimensions(w, h)?;
            image::load_from_memory_with_format(&png_bytes, ImageFormat::Png).map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to decode PNG erase mask payload: {err}"))
            })?
        }
    };

    let mask = EraseMask::from_dynamic_image(&decoded)?;
    if mask.is_empty() {
        return Err(AppError::ErrValidation(
            "Erase mask contains no painted pixels".to_string(),
        ));
    }
    Ok(mask)
}

/// Executes a single-image `JobKind::Inpaint` (`/remove-object`) job through the shared job queue
/// with source-resolution binary mask ingestion and cooperative cancellation (`FR-ER-02`).
pub fn run_inpaint_job<F>(
    ctx: JobContext,
    payload: JobPayload,
    default_output_config: OutputConfig,
    config_store: ConfigStore,
    model_manager: ModelManager,
    ort_runtime: OrtRuntimeCore<F>,
) -> Result<JobResultMap, AppError>
where
    F: OrtSessionFactory,
    F::Session: InpaintSession,
{
    if payload.inputs.len() != 1 {
        return Err(AppError::ErrValidation(
            "Erase Object job requires exactly one input image file".to_string(),
        ));
    }
    let input_raw = payload.inputs[0].trim();
    if input_raw.is_empty() {
        return Err(AppError::ErrValidation(
            "Erase Object job input path must not be empty".to_string(),
        ));
    }

    let job_options: EraseJobOptions = serde_json::from_value(Value::Object(payload.options))
        .map_err(|err| AppError::ErrValidation(format!("Invalid erase_object options: {err}")))?;
    let mask_source = job_options.resolve_mask_source()?;
    let options = job_options.erase;

    let (resolved_model_id, _) = resolve_erase_model(&options, &config_store, &model_manager)?;
    let _ = model_manager.resolve_installed_model_path(&resolved_model_id)?;

    let explicit_output_dir = payload
        .output_dir
        .as_deref()
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from);

    if let Some(dir) = explicit_output_dir.as_deref() {
        ensure_writable_dir(dir)?;
    }

    if ctx.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let mask = load_erase_mask(&mask_source)?;

    let erase_ctx = EraseContext {
        config_store: &config_store,
        model_manager: &model_manager,
        ort_runtime: &ort_runtime,
    };
    let cancel_token = ctx.token();

    let item = erase_image_with_cancel(
        Path::new(input_raw),
        &mask,
        explicit_output_dir.as_deref(),
        &options,
        &default_output_config,
        &erase_ctx,
        &cancel_token,
    )?;

    let mut params = BTreeMap::new();
    params.insert("current".to_string(), MessageParam::Uint(1));
    params.insert("total".to_string(), MessageParam::Uint(1));
    ctx.report_progress(1.0, "job_processing_item", Some(params), 1, 1);

    let value = serde_json::to_value(item).map_err(|err| {
        AppError::ErrValidation(format!("Failed to serialize erase_object result: {err}"))
    })?;
    let map: Map<String, Value> = match value {
        Value::Object(obj) => obj,
        _ => Map::new(),
    };
    Ok(Some(map))
}

fn decode_base64_png_bytes(raw: &str) -> Result<Vec<u8>, AppError> {
    let trimmed = raw.trim();
    let payload = if let Some((prefix, rest)) = trimmed.split_once(',') {
        if !prefix.eq_ignore_ascii_case("data:image/png;base64") {
            return Err(AppError::ErrValidation(
                "mask_png_base64 data URL must use data:image/png;base64, prefix".to_string(),
            ));
        }
        rest
    } else {
        trimmed
    };

    let estimated_bytes = ((payload.len() / 4) * 3).min(MAX_MASK_PNG_BYTES);
    let mut out = Vec::with_capacity(estimated_bytes);
    let mut quartet = [0_u8; 4];
    let mut q_len = 0_usize;
    let mut saw_padding = false;

    for byte in payload.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if saw_padding {
            return Err(AppError::ErrValidation(
                "Invalid Base64 padding in mask_png_base64".to_string(),
            ));
        }
        quartet[q_len] = byte;
        q_len += 1;

        if q_len == 4 {
            q_len = 0;
            let pad_count = quartet.iter().rev().take_while(|&&b| b == b'=').count();
            if pad_count > 2 {
                return Err(AppError::ErrValidation(
                    "Invalid Base64 padding in mask_png_base64".to_string(),
                ));
            }
            if pad_count > 0 {
                saw_padding = true;
            }

            let v0 = decode_b64_char(quartet[0])?;
            let v1 = decode_b64_char(quartet[1])?;
            let v2 = if quartet[2] == b'=' {
                if pad_count != 2 {
                    return Err(AppError::ErrValidation(
                        "Invalid Base64 padding in mask_png_base64".to_string(),
                    ));
                }
                0
            } else {
                decode_b64_char(quartet[2])?
            };
            let v3 = if quartet[3] == b'=' {
                0
            } else {
                decode_b64_char(quartet[3])?
            };

            let decoded_chunk_len = 3 - pad_count;
            if out.len() + decoded_chunk_len > MAX_MASK_PNG_BYTES {
                return Err(AppError::ErrValidation(format!(
                    "Decoded mask_png_base64 exceeds maximum allowed size of {MAX_MASK_PNG_BYTES} bytes"
                )));
            }

            let triple =
                ((v0 as u32) << 18) | ((v1 as u32) << 12) | ((v2 as u32) << 6) | (v3 as u32);
            out.push(((triple >> 16) & 0xFF) as u8);
            if pad_count < 2 {
                out.push(((triple >> 8) & 0xFF) as u8);
            }
            if pad_count == 0 {
                out.push((triple & 0xFF) as u8);
            }
        }
    }

    if q_len != 0 || out.is_empty() {
        return Err(AppError::ErrValidation(
            "Invalid Base64 length in mask_png_base64".to_string(),
        ));
    }

    Ok(out)
}

fn decode_b64_char(byte: u8) -> Result<u8, AppError> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(AppError::ErrValidation(
            "Invalid Base64 character in mask_png_base64".to_string(),
        )),
    }
}

fn decode_source_image(input_path: &Path) -> Result<DecodedSourceImage, AppError> {
    validate_input_path(input_path)?;

    let file_meta = fs::metadata(input_path).map_err(|err| {
        AppError::ErrImageDecode(format!("Failed to read image file metadata: {err}"))
    })?;
    if !file_meta.is_file() {
        return Err(AppError::ErrImageDecode(
            "Target path is not a regular image file".to_string(),
        ));
    }

    let original_size_bytes = file_meta.len();
    if original_size_bytes == 0 {
        return Err(AppError::ErrImageDecode(
            "Image file is empty (0 bytes)".to_string(),
        ));
    }

    let reader = open_validated_reader(input_path)?;
    let source_format = reader.format().ok_or_else(|| {
        AppError::ErrImageDecode("Unsupported or unrecognized image format".to_string())
    })?;
    let source_format_name = supported_format_name(source_format).ok_or_else(|| {
        AppError::ErrImageDecode("Unsupported or unrecognized image format".to_string())
    })?;

    if source_format == ImageFormat::Avif {
        return Err(AppError::ErrImageDecode(
            "AVIF input decoding is not supported yet; choose PNG, JPEG, WebP, BMP, TIFF, GIF, or ICO as input"
                .to_string(),
        ));
    }

    let mut warnings = Vec::new();
    if source_format == ImageFormat::Gif && is_animated_gif(input_path) {
        warnings.push(EraseWarning::AnimatedGifFirstFrameOnly);
    }
    if source_format == ImageFormat::Tiff && is_multipage_tiff(input_path) {
        warnings.push(EraseWarning::MultiPageTiffFirstPageOnly);
    }

    let mut decoder = reader.into_decoder().map_err(|err| {
        AppError::ErrImageDecode(format!("Failed to initialize image decoder: {err}"))
    })?;
    let (decoded_w, decoded_h) = decoder.dimensions();
    if decoded_w == 0 || decoded_h == 0 {
        return Err(AppError::ErrImageDecode(
            "Decoded image has zero width or height".to_string(),
        ));
    }
    validate_dimensions(decoded_w, decoded_h)?;

    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);

    let mut decoded = DynamicImage::from_decoder(decoder)
        .map_err(|err| AppError::ErrImageDecode(format!("Failed to decode image: {err}")))?;

    if orientation != Orientation::NoTransforms {
        decoded.apply_orientation(orientation);
    }

    let normalized = normalize_to_srgb8(decoded);

    Ok(DecodedSourceImage {
        image: normalized,
        source_format: source_format_name.to_string(),
        original_size_bytes,
        warnings,
    })
}

fn encode_erase_output(image: &DynamicImage, options: &EraseOptions) -> Result<Vec<u8>, AppError> {
    let empty_metadata = ExtractedMetadata::default();
    match options.output_format {
        EraseOutputFormat::Png => encode_png_oxipng(
            image,
            options.effective_png_level(),
            true,
            &empty_metadata,
            None,
        ),
        EraseOutputFormat::Webp => encode_webp_libwebp(image, options.quality, options.lossless),
        EraseOutputFormat::Jpeg => encode_jpeg_mozjpeg(
            image,
            options.quality,
            RgbColor::default(),
            true,
            &empty_metadata,
        ),
    }
}
