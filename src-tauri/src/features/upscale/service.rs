use crate::features::upscale::dto::{
    DEFAULT_CPU_TILE_SIZE, DEFAULT_UPSCALE_MODEL_ID, MAX_UPSCALE_OUTPUT_DIMENSION,
    UpscaleItemResult, UpscaleMemoryResult, UpscaleModelProfile, UpscaleOptions,
    UpscaleOutputFormat, UpscaleScale, UpscaleTileProgress, UpscaleWarning,
};
use crate::features::upscale::pipeline::{
    UpscaleModelSpec, compute_padded_window_dims, compute_static_sub_tile,
    extract_non_opaque_alpha, postprocess_rgb_tile_tensor, preprocess_rgb_tile_to_nchw_f32,
    recombine_rgb_and_alpha, resize_rgb_lanczos3, upscale_alpha_lanczos3,
};
use crate::features::upscale::tiling::run_tiled_upscale_controlled;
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
    ExtractedMetadata, MAX_WEBP_DIMENSION, encode_jpeg_mozjpeg, encode_png_fast, encode_png_oxipng,
    encode_webp_libwebp, is_animated_gif, is_multipage_tiff, normalize_to_srgb8,
    open_validated_reader, supported_format_name, validate_dimensions, validate_input_path,
};
use crate::services::job_queue::{JobContext, JobResultMap};
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::ModelManager;
use crate::services::ort_runtime::{OrtInferenceError, OrtRuntimeCore, OrtSessionFactory};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, RgbImage};
use ort::session::Session;
use ort::value::{Tensor, ValueType};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// Decoded source image metadata and pixel data prepared for Upscale inference.
struct DecodedSourceImage {
    image: DynamicImage,
    source_format: String,
    original_size_bytes: u64,
    warnings: Vec<UpscaleWarning>,
}

/// Shared backend services required to execute an Upscale job.
pub struct UpscaleContext<'a, F: OrtSessionFactory> {
    pub config_store: &'a ConfigStore,
    pub model_manager: &'a ModelManager,
    pub ort_runtime: &'a OrtRuntimeCore<F>,
}

/// Per-stage wall-clock timing breakdown for upscale diagnostics and benchmarking.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpscaleStageTimings {
    pub inference_ms: u64,
    pub blend_ms: u64,
    pub resize_ms: u64,
}

/// Output returned by [`upscale_dynamic_image`] before encoding/writing.
#[derive(Debug, Clone, PartialEq)]
pub struct UpscaleInferenceOutput {
    pub image: DynamicImage,
    pub scale: UpscaleScale,
    pub has_alpha: bool,
    pub active_provider: ExecutionProvider,
    pub adapter_name: Option<String>,
    pub device_id: Option<i32>,
    pub fallback_to_cpu: bool,
    pub tile_count: usize,
    pub tile_size_used: u32,
    pub tile_pad_used: u32,
    pub timings: UpscaleStageTimings,
    pub warnings: Vec<UpscaleWarning>,
}

/// Execution seam implemented by `ort::session::Session` (and test doubles) so tiled
/// super-resolution (`Real-ESRGAN`, `RealPLKSR`, `SwinIR`) can run against real ONNX Runtime
/// sessions and deterministic fallback harnesses.
pub trait SuperResolutionSession {
    /// Runs native (`2x` or `4x`) super-resolution on a single RGB tile.
    fn run_tile(
        &mut self,
        tile: &RgbImage,
        spec: &UpscaleModelSpec,
    ) -> Result<RgbImage, OrtInferenceError>;
}

impl SuperResolutionSession for Session {
    fn run_tile(
        &mut self,
        tile: &RgbImage,
        spec: &UpscaleModelSpec,
    ) -> Result<RgbImage, OrtInferenceError> {
        let io = inspect_upscale_io(self);
        if let Some(channels) = io.expected_channels
            && channels > 0
            && channels != 3
        {
            return Err(OrtInferenceError::App(AppError::ErrValidation(format!(
                "Incompatible upscale model: expected 3-channel RGB input, model requires {channels} channel(s)"
            ))));
        }

        let effective_scale = io.inferred_scale.unwrap_or(spec.native_scale);
        let mut effective_spec = *spec;
        effective_spec.native_scale = effective_scale;

        let (tile_w, tile_h) = tile.dimensions();
        if let Some((sw, sh)) = io.static_hw {
            if tile_w <= sw && tile_h <= sh {
                return run_single_upscale_pass(
                    self,
                    &io.input_name,
                    tile,
                    Some((sw, sh)),
                    &effective_spec,
                );
            }
            // Sub-tile inputs larger than a model's fixed static HxW, reserving 2 * sub_pad
            // so every padded sub-crop fits strictly within (sw, sh).
            let (sub_tile, sub_pad) = compute_static_sub_tile(sw, sh);
            let (upscaled, _) = run_tiled_upscale_controlled(
                tile,
                sub_tile,
                sub_pad,
                effective_scale,
                &CancellationToken::new(),
                |_| {},
                |_sub_spec, sub_crop| {
                    run_single_upscale_pass(
                        self,
                        &io.input_name,
                        sub_crop,
                        Some((sw, sh)),
                        &effective_spec,
                    )
                },
            )?;
            return Ok(upscaled);
        }

        let target_hw = if effective_spec.window_multiple > 1 {
            let (pw, ph) =
                compute_padded_window_dims(tile_w, tile_h, effective_spec.window_multiple);
            if (pw, ph) != (tile_w, tile_h) {
                Some((pw, ph))
            } else {
                None
            }
        } else {
            None
        };

        run_single_upscale_pass(self, &io.input_name, tile, target_hw, &effective_spec)
    }
}

struct UpscaleSessionIo {
    input_name: String,
    expected_channels: Option<i64>,
    static_hw: Option<(u32, u32)>,
    inferred_scale: Option<u32>,
}

fn extract_tensor_static_hw(dtype: &ValueType) -> (Option<i64>, Option<(u32, u32)>) {
    match dtype {
        ValueType::Tensor { shape, .. } => {
            let dims: Vec<i64> = shape.iter().copied().collect();
            match dims.as_slice() {
                [_, c, h, w] => {
                    let static_hw = if *h > 0 && *w > 0 {
                        u32::try_from(*w).ok().zip(u32::try_from(*h).ok())
                    } else {
                        None
                    };
                    (Some(*c), static_hw)
                }
                _ => (None, None),
            }
        }
        _ => (None, None),
    }
}

fn inspect_upscale_io(session: &Session) -> UpscaleSessionIo {
    let Some(first) = session.inputs().first() else {
        return UpscaleSessionIo {
            input_name: "input".to_string(),
            expected_channels: None,
            static_hw: None,
            inferred_scale: None,
        };
    };
    let input_name = first.name().to_string();
    let (expected_channels, static_hw) = extract_tensor_static_hw(first.dtype());
    let out_static_hw = session
        .outputs()
        .first()
        .and_then(|out| extract_tensor_static_hw(out.dtype()).1);
    let inferred_scale = match (static_hw, out_static_hw) {
        (Some((in_w, in_h)), Some((out_w, out_h)))
            if in_w > 0
                && in_h > 0
                && out_w % in_w == 0
                && out_h % in_h == 0
                && out_w / in_w == out_h / in_h =>
        {
            Some(out_w / in_w)
        }
        _ => None,
    };
    UpscaleSessionIo {
        input_name,
        expected_channels,
        static_hw,
        inferred_scale,
    }
}

fn run_single_upscale_pass(
    session: &mut Session,
    input_name: &str,
    tile: &RgbImage,
    static_hw: Option<(u32, u32)>,
    spec: &UpscaleModelSpec,
) -> Result<RgbImage, OrtInferenceError> {
    let (tile_w, tile_h) = tile.dimensions();
    let (work_tile, padded_to) = match static_hw {
        Some((sw, sh)) if (tile_w, tile_h) != (sw, sh) => (
            std::borrow::Cow::Owned(edge_pad_rgb_tile(tile, sw, sh)),
            Some((sw, sh)),
        ),
        _ => (std::borrow::Cow::Borrowed(tile), None),
    };

    let (run_w, run_h) = work_tile.dimensions();
    let expected_run_w = run_w.checked_mul(spec.native_scale).ok_or_else(|| {
        OrtInferenceError::App(AppError::ErrValidation(
            "Upscaled tile width overflowed".to_string(),
        ))
    })?;
    let expected_run_h = run_h.checked_mul(spec.native_scale).ok_or_else(|| {
        OrtInferenceError::App(AppError::ErrValidation(
            "Upscaled tile height overflowed".to_string(),
        ))
    })?;

    let tensor_data = preprocess_rgb_tile_to_nchw_f32(&work_tile)?;
    let input_tensor = Tensor::from_array((
        [1usize, 3usize, run_h as usize, run_w as usize],
        tensor_data.into_boxed_slice(),
    ))?;

    let outputs = session.run(ort::inputs![input_name => input_tensor])?;
    if outputs.len() == 0 {
        return Err(OrtInferenceError::Execution(
            "ONNX super-resolution model returned zero output tensors".to_string(),
        ));
    }

    let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;
    let dims: Vec<i64> = shape.iter().copied().collect();
    let upscaled = postprocess_rgb_tile_tensor(&dims, data, expected_run_w, expected_run_h)?;

    if padded_to.is_some() {
        let crop_w = tile_w.saturating_mul(spec.native_scale);
        let crop_h = tile_h.saturating_mul(spec.native_scale);
        Ok(image::imageops::crop_imm(&upscaled, 0, 0, crop_w, crop_h).to_image())
    } else {
        Ok(upscaled)
    }
}

fn edge_pad_rgb_tile(tile: &RgbImage, target_w: u32, target_h: u32) -> RgbImage {
    let (src_w, src_h) = tile.dimensions();
    let mut padded = RgbImage::new(target_w, target_h);
    let max_x = src_w.saturating_sub(1);
    let max_y = src_h.saturating_sub(1);
    for y in 0..target_h {
        let sy = y.min(max_y);
        for x in 0..target_w {
            let sx = x.min(max_x);
            padded.put_pixel(x, y, *tile.get_pixel(sx, sy));
        }
    }
    padded
}

/// Resolves the active Upscale model ID and matching [`UpscaleModelProfile`].
pub fn resolve_upscale_model(
    options: &UpscaleOptions,
    config_store: &ConfigStore,
    model_manager: &ModelManager,
) -> Result<(String, UpscaleModelProfile), AppError> {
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
            .get(ModelFeature::Upscale.as_str())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());

        if let Some(configured) = configured_default {
            configured
        } else if let Ok(resolved) = model_manager.load_manifest() {
            resolved
                .manifest
                .models
                .iter()
                .find(|entry| entry.feature == ModelFeature::Upscale && entry.default)
                .or_else(|| {
                    resolved
                        .manifest
                        .models
                        .iter()
                        .find(|entry| entry.feature == ModelFeature::Upscale)
                })
                .map(|entry| entry.id.clone())
                .unwrap_or_else(|| DEFAULT_UPSCALE_MODEL_ID.to_string())
        } else {
            DEFAULT_UPSCALE_MODEL_ID.to_string()
        }
    };

    let profile = options
        .model_profile
        .unwrap_or_else(|| UpscaleModelProfile::from_model_id(&model_id));

    Ok((model_id, profile))
}

/// Runs tiled Real-ESRGAN super-resolution on a decoded [`DynamicImage`] via `ort_runtime`,
/// halving tile size (`512 -> 256`) on mid-tile GPU VRAM errors before falling back to CPU EP.
pub fn upscale_dynamic_image<F>(
    image: &DynamicImage,
    model_id: &str,
    profile: UpscaleModelProfile,
    options: &UpscaleOptions,
    config_store: &ConfigStore,
    ort_runtime: &OrtRuntimeCore<F>,
) -> Result<UpscaleInferenceOutput, AppError>
where
    F: OrtSessionFactory,
    F::Session: SuperResolutionSession,
{
    let token = CancellationToken::new();
    upscale_dynamic_image_with_progress(
        image,
        (model_id, profile),
        options,
        config_store,
        ort_runtime,
        &token,
        |_| {},
    )
}

/// Runs tiled Real-ESRGAN super-resolution with cooperative tile cancellation, per-tile progress
/// callbacks (`Tile X/Y`), optional `2x` Lanczos3 downsampling, and alpha-channel upscaling.
pub fn upscale_dynamic_image_with_progress<F, P>(
    image: &DynamicImage,
    model: (&str, UpscaleModelProfile),
    options: &UpscaleOptions,
    config_store: &ConfigStore,
    ort_runtime: &OrtRuntimeCore<F>,
    cancel_token: &CancellationToken,
    mut on_progress: P,
) -> Result<UpscaleInferenceOutput, AppError>
where
    F: OrtSessionFactory,
    F::Session: SuperResolutionSession,
    P: FnMut(UpscaleTileProgress),
{
    let (model_id, profile) = model;
    options.validate()?;
    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let (source_width, source_height) = (image.width(), image.height());
    let target_scale = options.scale;
    let target_width = source_width
        .checked_mul(target_scale.factor())
        .ok_or_else(|| AppError::ErrValidation("Upscaled output width overflowed".to_string()))?;
    let target_height = source_height
        .checked_mul(target_scale.factor())
        .ok_or_else(|| AppError::ErrValidation("Upscaled output height overflowed".to_string()))?;

    let max_output_dim = match options.output_format {
        UpscaleOutputFormat::Webp => MAX_WEBP_DIMENSION.min(MAX_UPSCALE_OUTPUT_DIMENSION),
        UpscaleOutputFormat::Png | UpscaleOutputFormat::Jpeg => MAX_UPSCALE_OUTPUT_DIMENSION,
    };
    if target_width > max_output_dim || target_height > max_output_dim {
        return Err(AppError::ErrValidation(format!(
            "Target upscaled dimensions {target_width}x{target_height} exceed the maximum supported {} output limit of {max_output_dim}px",
            options.output_format.format_name()
        )));
    }

    let alpha_channel = extract_non_opaque_alpha(image);
    let rgb = image.to_rgb8();
    let spec = UpscaleModelSpec::for_model(model_id, profile);
    let settings = config_store.get()?;
    let requested_ep = settings.execution_provider;
    let profile_budget = settings.performance_profile.budget(1);
    let cpu_tile_budget = profile_budget.upscale_cpu_tile_size;
    let gpu_tile_budget = profile_budget.upscale_gpu_tile_size;

    let initial_tile_size = options.tile_size.unwrap_or(match requested_ep {
        ExecutionProvider::Cpu => cpu_tile_budget,
        ExecutionProvider::Auto | ExecutionProvider::DirectMl => gpu_tile_budget,
    });
    let tile_pad = options.tile_pad;

    let mut provider_attempt: usize = 0;
    let outcome = ort_runtime.run_session(model_id, |session| {
        if cancel_token.is_cancelled() {
            return Err(OrtInferenceError::App(AppError::ErrCancelled));
        }

        let is_cpu_fallback_pass = provider_attempt > 0;
        provider_attempt = provider_attempt.saturating_add(1);

        let mut tile_size = if is_cpu_fallback_pass {
            initial_tile_size.min(cpu_tile_budget)
        } else {
            initial_tile_size
        };
        let min_oom_tile_size = cpu_tile_budget.min(DEFAULT_CPU_TILE_SIZE);
        let mut halved_on_oom = false;

        loop {
            let tiled_start = Instant::now();
            let mut tile_inference_elapsed = Duration::ZERO;
            let result = run_tiled_upscale_controlled(
                &rgb,
                tile_size,
                tile_pad,
                spec.native_scale,
                cancel_token,
                &mut on_progress,
                |_tile_spec, tile_crop| {
                    let tile_start = Instant::now();
                    let out = session.run_tile(tile_crop, &spec);
                    tile_inference_elapsed =
                        tile_inference_elapsed.saturating_add(tile_start.elapsed());
                    out
                },
            );

            match result {
                Ok((upscaled, tile_count)) => {
                    let tiled_total = tiled_start.elapsed();
                    let blend_elapsed = tiled_total.saturating_sub(tile_inference_elapsed);
                    return Ok((
                        upscaled,
                        tile_count,
                        tile_size,
                        halved_on_oom,
                        tile_inference_elapsed,
                        blend_elapsed,
                    ));
                }
                Err(OrtInferenceError::Execution(err))
                    if !is_cpu_fallback_pass && !halved_on_oom && tile_size > min_oom_tile_size =>
                {
                    let next_tile_size = (tile_size / 2).max(min_oom_tile_size);
                    if next_tile_size == tile_size || tile_pad >= next_tile_size / 2 {
                        return Err(OrtInferenceError::Execution(err));
                    }
                    tile_size = next_tile_size;
                    halved_on_oom = true;
                }
                Err(err) => return Err(err),
            }
        }
    })?;

    let (
        upscaled_native,
        tile_count,
        tile_size_used,
        halved_on_oom,
        tile_inference_elapsed,
        blend_elapsed,
    ) = outcome.output;
    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let resize_start = Instant::now();
    let final_rgb = if upscaled_native.dimensions() == (target_width, target_height) {
        upscaled_native
    } else {
        resize_rgb_lanczos3(&upscaled_native, target_width, target_height)?
    };

    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let (final_image, has_alpha) = if let Some(alpha) = alpha_channel {
        let upscaled_alpha = upscale_alpha_lanczos3(&alpha, target_width, target_height)?;
        if cancel_token.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }
        let rgba = recombine_rgb_and_alpha(&final_rgb, &upscaled_alpha)?;
        (DynamicImage::ImageRgba8(rgba), true)
    } else {
        (DynamicImage::ImageRgb8(final_rgb), false)
    };
    let resize_elapsed = resize_start.elapsed();

    let mut warnings = Vec::new();
    if halved_on_oom && !outcome.fallback_to_cpu {
        warnings.push(UpscaleWarning::TileSizeHalvedOnVramOom);
    }
    if outcome.fallback_to_cpu {
        warnings.push(UpscaleWarning::DirectMlFallbackToCpu);
    }

    Ok(UpscaleInferenceOutput {
        image: final_image,
        scale: target_scale,
        has_alpha,
        active_provider: outcome.active_provider.as_execution_provider(),
        adapter_name: outcome.adapter_name,
        device_id: outcome.device_id,
        fallback_to_cpu: outcome.fallback_to_cpu,
        tile_count,
        tile_size_used,
        tile_pad_used: tile_pad,
        timings: UpscaleStageTimings {
            inference_ms: duration_to_ms(tile_inference_elapsed),
            blend_ms: duration_to_ms(blend_elapsed),
            resize_ms: duration_to_ms(resize_elapsed),
        },
        warnings,
    })
}

/// Upscales a single image file in memory, returning encoded output bytes and tile metadata.
pub fn upscale_to_memory<F>(
    input_path: &Path,
    options: &UpscaleOptions,
    config_store: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntimeCore<F>,
) -> Result<UpscaleMemoryResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: SuperResolutionSession,
{
    let token = CancellationToken::new();
    let ctx = UpscaleContext {
        config_store,
        model_manager,
        ort_runtime,
    };
    upscale_to_memory_with_progress(input_path, options, &ctx, &token, |_| {})
}

/// Upscales a single image file in memory with cooperative tile cancellation and progress callbacks.
pub fn upscale_to_memory_with_progress<F, P>(
    input_path: &Path,
    options: &UpscaleOptions,
    ctx: &UpscaleContext<'_, F>,
    cancel_token: &CancellationToken,
    on_progress: P,
) -> Result<UpscaleMemoryResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: SuperResolutionSession,
    P: FnMut(UpscaleTileProgress),
{
    let total_start = Instant::now();
    options.validate()?;
    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    let (model_id, model_profile) =
        resolve_upscale_model(options, ctx.config_store, ctx.model_manager)?;
    let mut source = decode_source_image(input_path)?;

    let inference = upscale_dynamic_image_with_progress(
        &source.image,
        (&model_id, model_profile),
        options,
        ctx.config_store,
        ctx.ort_runtime,
        cancel_token,
        on_progress,
    )?;
    source.warnings.extend(inference.warnings);

    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let (output_width, output_height) = (inference.image.width(), inference.image.height());
    let encode_start = Instant::now();
    let encoded_bytes = encode_upscale_output(&inference.image, options)?;
    let encode_ms = duration_to_ms(encode_start.elapsed());
    let total_ms = duration_to_ms(total_start.elapsed());
    let output_size_bytes = encoded_bytes.len() as u64;

    log_upscale_timings(UpscaleTimingLog {
        model_id: &model_id,
        scale: inference.scale,
        output_dims: (output_width, output_height),
        format: options.output_format,
        tile_count: inference.tile_count,
        active_ep: inference.active_provider,
        adapter_name: inference.adapter_name.as_deref(),
        device_id: inference.device_id,
        timings: inference.timings,
        encode_ms,
        total_ms,
    });

    Ok(UpscaleMemoryResult {
        bytes: encoded_bytes,
        scale: inference.scale,
        has_alpha: inference.has_alpha,
        model_id,
        model_profile,
        active_provider: inference.active_provider,
        fallback_to_cpu: inference.fallback_to_cpu,
        source_format: source.source_format,
        output_format: options.output_format,
        source_width: source.image.width(),
        source_height: source.image.height(),
        output_width,
        output_height,
        tile_count: inference.tile_count,
        tile_size_used: inference.tile_size_used,
        tile_pad_used: inference.tile_pad_used,
        original_size_bytes: source.original_size_bytes,
        output_size_bytes,
        warnings: source.warnings,
    })
}

/// Upscales a single image file and atomically commits the output to disk honoring conflict policy.
pub fn upscale_image<F>(
    input_path: &Path,
    output_dir: Option<&Path>,
    options: &UpscaleOptions,
    default_output_config: &OutputConfig,
    config_store: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntimeCore<F>,
) -> Result<UpscaleItemResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: SuperResolutionSession,
{
    let token = CancellationToken::new();
    let ctx = UpscaleContext {
        config_store,
        model_manager,
        ort_runtime,
    };
    upscale_image_with_progress(
        input_path,
        output_dir,
        options,
        default_output_config,
        &ctx,
        &token,
        |_| {},
    )
}

/// Upscales a single image file with cooperative tile cancellation and per-tile progress callbacks,
/// atomically committing the output to disk only when uncancelled.
pub fn upscale_image_with_progress<F, P>(
    input_path: &Path,
    output_dir: Option<&Path>,
    options: &UpscaleOptions,
    default_output_config: &OutputConfig,
    ctx: &UpscaleContext<'_, F>,
    cancel_token: &CancellationToken,
    on_progress: P,
) -> Result<UpscaleItemResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: SuperResolutionSession,
    P: FnMut(UpscaleTileProgress),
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

    let processed =
        upscale_to_memory_with_progress(input_path, options, ctx, cancel_token, on_progress)?;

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
        OutputPathResolution::Skip(existing_path) => Ok(UpscaleItemResult {
            input_path: input_path.to_string_lossy().into_owned(),
            output_path: Some(existing_path.to_string_lossy().into_owned()),
            scale: processed.scale,
            has_alpha: processed.has_alpha,
            model_id: processed.model_id,
            model_profile: processed.model_profile,
            active_provider: processed.active_provider,
            fallback_to_cpu: processed.fallback_to_cpu,
            source_format: processed.source_format,
            output_format: processed.output_format,
            source_width: processed.source_width,
            source_height: processed.source_height,
            output_width: processed.output_width,
            output_height: processed.output_height,
            tile_count: processed.tile_count,
            tile_size_used: processed.tile_size_used,
            tile_pad_used: processed.tile_pad_used,
            original_size_bytes: processed.original_size_bytes,
            output_size_bytes: 0,
            skipped: true,
            warnings: processed.warnings,
        }),
        OutputPathResolution::Write(target_path) => Ok(UpscaleItemResult {
            input_path: input_path.to_string_lossy().into_owned(),
            output_path: Some(target_path.to_string_lossy().into_owned()),
            scale: processed.scale,
            has_alpha: processed.has_alpha,
            model_id: processed.model_id,
            model_profile: processed.model_profile,
            active_provider: processed.active_provider,
            fallback_to_cpu: processed.fallback_to_cpu,
            source_format: processed.source_format,
            output_format: processed.output_format,
            source_width: processed.source_width,
            source_height: processed.source_height,
            output_width: processed.output_width,
            output_height: processed.output_height,
            tile_count: processed.tile_count,
            tile_size_used: processed.tile_size_used,
            tile_pad_used: processed.tile_pad_used,
            original_size_bytes: processed.original_size_bytes,
            output_size_bytes: processed.output_size_bytes,
            skipped: false,
            warnings: processed.warnings,
        }),
    }
}

/// Executes a single-image `JobKind::Upscale` job through the shared job queue with per-tile
/// `job://progress` updates (`Tile X/Y`) and cooperative tile cancellation (`FR-UP-04`).
pub fn run_upscale_job<F>(
    ctx: JobContext,
    payload: JobPayload,
    default_output_config: OutputConfig,
    config_store: ConfigStore,
    model_manager: ModelManager,
    ort_runtime: OrtRuntimeCore<F>,
) -> Result<JobResultMap, AppError>
where
    F: OrtSessionFactory,
    F::Session: SuperResolutionSession,
{
    if payload.inputs.len() != 1 {
        return Err(AppError::ErrValidation(
            "Upscale job requires exactly one input image file".to_string(),
        ));
    }
    let input_raw = payload.inputs[0].trim();
    if input_raw.is_empty() {
        return Err(AppError::ErrValidation(
            "Upscale job input path must not be empty".to_string(),
        ));
    }

    let options: UpscaleOptions = serde_json::from_value(Value::Object(payload.options))
        .map_err(|err| AppError::ErrValidation(format!("Invalid upscale options: {err}")))?;
    options.validate()?;

    let (resolved_model_id, _) = resolve_upscale_model(&options, &config_store, &model_manager)?;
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

    let upscale_ctx = UpscaleContext {
        config_store: &config_store,
        model_manager: &model_manager,
        ort_runtime: &ort_runtime,
    };
    let cancel_token = ctx.token();
    let progress_ctx = ctx.clone();

    let item = upscale_image_with_progress(
        Path::new(input_raw),
        explicit_output_dir.as_deref(),
        &options,
        &default_output_config,
        &upscale_ctx,
        &cancel_token,
        move |tile: UpscaleTileProgress| {
            let mut params = BTreeMap::new();
            params.insert(
                "tile".to_string(),
                MessageParam::Uint(tile.tile_index as u64),
            );
            params.insert(
                "total".to_string(),
                MessageParam::Uint(tile.tile_total as u64),
            );
            params.insert("label".to_string(), MessageParam::Text(tile.label()));
            progress_ctx.report_progress(
                tile.fraction(),
                "job_upscale_tile",
                Some(params),
                tile.tile_index,
                tile.tile_total,
            );
        },
    )?;

    let value = serde_json::to_value(item).map_err(|err| {
        AppError::ErrValidation(format!("Failed to serialize upscale result: {err}"))
    })?;
    let map: Map<String, Value> = match value {
        Value::Object(obj) => obj,
        _ => Map::new(),
    };
    Ok(Some(map))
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
        warnings.push(UpscaleWarning::AnimatedGifFirstFrameOnly);
    }
    if source_format == ImageFormat::Tiff && is_multipage_tiff(input_path) {
        warnings.push(UpscaleWarning::MultiPageTiffFirstPageOnly);
    }

    let mut decoder = reader.into_decoder().map_err(|err| {
        AppError::ErrImageDecode(format!("Failed to initialize image decoder: {err}"))
    })?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);

    let mut decoded = DynamicImage::from_decoder(decoder)
        .map_err(|err| AppError::ErrImageDecode(format!("Failed to decode image: {err}")))?;

    let decoded_w = decoded.width();
    let decoded_h = decoded.height();
    if decoded_w == 0 || decoded_h == 0 {
        return Err(AppError::ErrImageDecode(
            "Decoded image has zero width or height".to_string(),
        ));
    }
    validate_dimensions(decoded_w, decoded_h)?;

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

fn duration_to_ms(dur: Duration) -> u64 {
    u64::try_from(dur.as_millis()).unwrap_or(u64::MAX)
}

struct UpscaleTimingLog<'a> {
    model_id: &'a str,
    scale: UpscaleScale,
    output_dims: (u32, u32),
    format: UpscaleOutputFormat,
    tile_count: usize,
    active_ep: ExecutionProvider,
    adapter_name: Option<&'a str>,
    device_id: Option<i32>,
    timings: UpscaleStageTimings,
    encode_ms: u64,
    total_ms: u64,
}

fn log_upscale_timings(info: UpscaleTimingLog<'_>) {
    let ep_str = match info.active_ep {
        ExecutionProvider::DirectMl => "directml",
        ExecutionProvider::Cpu => "cpu",
        ExecutionProvider::Auto => "auto",
    };
    let adapter = info.adapter_name.unwrap_or("none");
    let dev = info
        .device_id
        .map_or_else(|| "none".to_string(), |id| id.to_string());
    log_backend(
        LogLevel::Info,
        "features::upscale",
        Some("/enhance"),
        &format!(
            "Upscale timings: model='{}' scale={} output={}x{} format={} tiles={} active_ep={ep_str} adapter='{adapter}' device_id={dev} inference_ms={} blend_ms={} resize_ms={} encode_ms={} total_ms={}",
            info.model_id,
            info.scale.as_str(),
            info.output_dims.0,
            info.output_dims.1,
            info.format.format_name(),
            info.tile_count,
            info.timings.inference_ms,
            info.timings.blend_ms,
            info.timings.resize_ms,
            info.encode_ms,
            info.total_ms,
        ),
    );
}

fn encode_upscale_output(
    image: &DynamicImage,
    options: &UpscaleOptions,
) -> Result<Vec<u8>, AppError> {
    let empty_metadata = ExtractedMetadata::default();
    match options.output_format {
        UpscaleOutputFormat::Png => match options.png_optimization_level {
            Some(level) => encode_png_oxipng(image, level, true, &empty_metadata, None),
            None => encode_png_fast(image),
        },
        UpscaleOutputFormat::Webp => encode_webp_libwebp(image, options.quality, options.lossless),
        UpscaleOutputFormat::Jpeg => encode_jpeg_mozjpeg(
            image,
            options.quality,
            RgbColor::default(),
            true,
            &empty_metadata,
        ),
    }
}
