use crate::features::upscale::dto::{
    DEFAULT_CPU_TILE_SIZE, DEFAULT_GPU_TILE_SIZE, DEFAULT_UPSCALE_MODEL_ID, UpscaleItemResult,
    UpscaleMemoryResult, UpscaleModelProfile, UpscaleOptions, UpscaleOutputFormat, UpscaleWarning,
};
use crate::features::upscale::pipeline::{
    UpscaleModelSpec, postprocess_rgb_tile_tensor, preprocess_rgb_tile_to_nchw_f32,
};
use crate::features::upscale::tiling::run_tiled_upscale;
use crate::model::catalog::ModelFeature;
use crate::model::error::AppError;
use crate::model::image::RgbColor;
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
use crate::services::model_manager::ModelManager;
use crate::services::ort_runtime::{OrtInferenceError, OrtRuntimeCore, OrtSessionFactory};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, RgbImage};
use ort::session::Session;
use ort::value::Tensor;
use std::fs;
use std::path::Path;

/// Decoded source image metadata and pixel data prepared for Upscale inference.
struct DecodedSourceImage {
    image: DynamicImage,
    source_format: String,
    original_size_bytes: u64,
    warnings: Vec<UpscaleWarning>,
}

/// Output returned by [`upscale_dynamic_image`] before encoding/writing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpscaleInferenceOutput {
    pub image: RgbImage,
    pub active_provider: ExecutionProvider,
    pub fallback_to_cpu: bool,
    pub tile_count: usize,
    pub tile_size_used: u32,
    pub tile_pad_used: u32,
    pub warnings: Vec<UpscaleWarning>,
}

/// Execution seam implemented by `ort::session::Session` (and test doubles) so tiled Real-ESRGAN
/// inference can run against real ONNX Runtime sessions and deterministic fallback harnesses.
pub trait SuperResolutionSession {
    /// Runs 4x Real-ESRGAN super-resolution on a single RGB tile.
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
        let input_name = self
            .inputs()
            .first()
            .map(|input| input.name().to_string())
            .unwrap_or_else(|| "input".to_string());

        let (tile_w, tile_h) = tile.dimensions();
        let expected_w = tile_w.checked_mul(spec.native_scale).ok_or_else(|| {
            OrtInferenceError::App(AppError::ErrValidation(
                "Upscaled tile width overflowed".to_string(),
            ))
        })?;
        let expected_h = tile_h.checked_mul(spec.native_scale).ok_or_else(|| {
            OrtInferenceError::App(AppError::ErrValidation(
                "Upscaled tile height overflowed".to_string(),
            ))
        })?;

        let tensor_data = preprocess_rgb_tile_to_nchw_f32(tile)?;
        let input_tensor = Tensor::from_array((
            [1usize, 3usize, tile_h as usize, tile_w as usize],
            tensor_data.into_boxed_slice(),
        ))?;

        let outputs = self.run(ort::inputs![input_name.as_str() => input_tensor])?;
        if outputs.len() == 0 {
            return Err(OrtInferenceError::Execution(
                "ONNX super-resolution model returned zero output tensors".to_string(),
            ));
        }

        let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;
        let dims: Vec<i64> = shape.iter().copied().collect();
        let upscaled = postprocess_rgb_tile_tensor(&dims, data, expected_w, expected_h)?;
        Ok(upscaled)
    }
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

/// Runs tiled 4x Real-ESRGAN super-resolution on a decoded [`DynamicImage`] via `ort_runtime`,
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
    options.validate()?;
    let rgb = image.to_rgb8();
    let spec = UpscaleModelSpec::for_profile(profile);
    let requested_ep = config_store.get()?.execution_provider;

    let initial_tile_size = options.tile_size.unwrap_or(match requested_ep {
        ExecutionProvider::Cpu => DEFAULT_CPU_TILE_SIZE,
        ExecutionProvider::Auto | ExecutionProvider::DirectMl => DEFAULT_GPU_TILE_SIZE,
    });
    let tile_pad = options.tile_pad;

    let mut provider_attempt: usize = 0;
    let outcome = ort_runtime.run_session(model_id, |session| {
        let is_cpu_fallback_pass = provider_attempt > 0;
        provider_attempt = provider_attempt.saturating_add(1);

        let mut tile_size = if is_cpu_fallback_pass {
            initial_tile_size.min(DEFAULT_CPU_TILE_SIZE)
        } else {
            initial_tile_size
        };
        let mut halved_on_oom = false;

        loop {
            let result = run_tiled_upscale(
                &rgb,
                tile_size,
                tile_pad,
                spec.native_scale,
                |_tile_spec, tile_crop| session.run_tile(tile_crop, &spec),
            );

            match result {
                Ok((upscaled, tile_count)) => {
                    return Ok((upscaled, tile_count, tile_size, halved_on_oom));
                }
                Err(OrtInferenceError::Execution(err))
                    if !is_cpu_fallback_pass
                        && !halved_on_oom
                        && tile_size > DEFAULT_CPU_TILE_SIZE =>
                {
                    let next_tile_size = (tile_size / 2).max(DEFAULT_CPU_TILE_SIZE);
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

    let (upscaled, tile_count, tile_size_used, halved_on_oom) = outcome.output;
    let mut warnings = Vec::new();
    if halved_on_oom && !outcome.fallback_to_cpu {
        warnings.push(UpscaleWarning::TileSizeHalvedOnVramOom);
    }
    if outcome.fallback_to_cpu {
        warnings.push(UpscaleWarning::DirectMlFallbackToCpu);
    }

    Ok(UpscaleInferenceOutput {
        image: upscaled,
        active_provider: outcome.active_provider.as_execution_provider(),
        fallback_to_cpu: outcome.fallback_to_cpu,
        tile_count,
        tile_size_used,
        tile_pad_used: tile_pad,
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
    options.validate()?;
    let (model_id, model_profile) = resolve_upscale_model(options, config_store, model_manager)?;
    let mut source = decode_source_image(input_path)?;

    let inference = upscale_dynamic_image(
        &source.image,
        &model_id,
        model_profile,
        options,
        config_store,
        ort_runtime,
    )?;
    source.warnings.extend(inference.warnings);

    let (output_width, output_height) = inference.image.dimensions();
    let encoded_bytes = encode_upscale_output(&DynamicImage::ImageRgb8(inference.image), options)?;
    let output_size_bytes = encoded_bytes.len() as u64;

    Ok(UpscaleMemoryResult {
        bytes: encoded_bytes,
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
    options.validate()?;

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

    let processed = upscale_to_memory(
        input_path,
        options,
        config_store,
        model_manager,
        ort_runtime,
    )?;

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

fn encode_upscale_output(
    image: &DynamicImage,
    options: &UpscaleOptions,
) -> Result<Vec<u8>, AppError> {
    let empty_metadata = ExtractedMetadata::default();
    match options.output_format {
        UpscaleOutputFormat::Png => encode_png_oxipng(
            image,
            options.effective_png_level(),
            true,
            &empty_metadata,
            None,
        ),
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
