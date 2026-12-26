use crate::features::remove_bg::composite::apply_background_mode;
use crate::features::remove_bg::dto::{
    DEFAULT_REMOVE_BG_MODEL_ID, RemoveBgBackgroundMode, RemoveBgBatchResult, RemoveBgItemResult,
    RemoveBgMask, RemoveBgMemoryResult, RemoveBgModelProfile, RemoveBgOptions,
    RemoveBgOutputFormat, RemoveBgWarning, RgbColor,
};
use crate::features::remove_bg::pipeline::{
    RemoveBgModelSpec, postprocess_mask_tensor, preprocess_rgb_to_nchw_f32,
    resolve_input_dimensions,
};
use crate::model::catalog::ModelFeature;
use crate::model::error::AppError;
use crate::model::job::{JobPayload, MessageParam};
use crate::model::settings::OutputConfig;
use crate::services::config_store::ConfigStore;
use crate::services::file_ops::{
    OutputNamingOptions, OutputPathResolution, commit_output_atomically, ensure_writable_dir,
    expand_batch_inputs, resolve_mirrored_output_dir,
};
use crate::services::image_ops::{
    ExtractedMetadata, encode_jpeg_mozjpeg, encode_png_oxipng, encode_webp_libwebp,
    is_animated_gif, is_multipage_tiff, normalize_to_srgb8, open_validated_reader,
    supported_format_name, validate_dimensions, validate_input_path,
};
use crate::services::job_queue::{JobContext, JobResultMap};
use crate::services::model_manager::ModelManager;
use crate::services::ort_runtime::{
    InferenceOutcome, OrtInferenceError, OrtRuntimeCore, OrtSessionFactory,
};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat};
use ort::session::Session;
use ort::value::{Tensor, ValueType};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Decoded source image metadata and pixel data prepared for Remove Background inference.
struct DecodedSourceImage {
    image: DynamicImage,
    source_format: String,
    original_size_bytes: u64,
    warnings: Vec<RemoveBgWarning>,
}

/// Execution seam implemented by `ort::session::Session` (and test doubles) so Remove Background
/// inference can run against real ONNX Runtime sessions and deterministic fallback harnesses.
pub trait SegmentationSession {
    /// Runs segmentation inference for `image` using `spec` and returns the resized alpha mask.
    fn run_segmentation(
        &mut self,
        image: &DynamicImage,
        spec: &RemoveBgModelSpec,
    ) -> Result<RemoveBgMask, OrtInferenceError>;
}

impl SegmentationSession for Session {
    fn run_segmentation(
        &mut self,
        image: &DynamicImage,
        spec: &RemoveBgModelSpec,
    ) -> Result<RemoveBgMask, OrtInferenceError> {
        let (input_name, declared_shape) = inspect_primary_input(self);
        let (target_w, target_h) = resolve_input_dimensions(spec, declared_shape.as_deref())?;

        let tensor_data = preprocess_rgb_to_nchw_f32(image, target_w, target_h, spec)?;
        let input_tensor = Tensor::from_array((
            [1usize, 3usize, target_h as usize, target_w as usize],
            tensor_data.into_boxed_slice(),
        ))?;

        let outputs = self.run(ort::inputs![input_name.as_str() => input_tensor])?;
        if outputs.len() == 0 {
            return Err(OrtInferenceError::Execution(
                "ONNX segmentation model returned zero output tensors".to_string(),
            ));
        }

        let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;
        let dims: Vec<i64> = shape.iter().copied().collect();
        let mask =
            postprocess_mask_tensor(&dims, data, image.width(), image.height(), spec.activation)?;
        Ok(mask)
    }
}

fn inspect_primary_input(session: &Session) -> (String, Option<Vec<i64>>) {
    let Some(first_input) = session.inputs().first() else {
        return ("input".to_string(), None);
    };

    let name = first_input.name().to_string();
    let shape = match first_input.dtype() {
        ValueType::Tensor { shape, .. } => Some(shape.iter().copied().collect()),
        _ => None,
    };

    (name, shape)
}

/// Resolves the active Remove Background model ID and matching [`RemoveBgModelProfile`].
pub fn resolve_remove_bg_model(
    options: &RemoveBgOptions,
    config_store: &ConfigStore,
    model_manager: &ModelManager,
) -> Result<(String, RemoveBgModelProfile), AppError> {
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
            .get(ModelFeature::RemoveBg.as_str())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());

        if let Some(configured) = configured_default {
            configured
        } else if let Ok(resolved) = model_manager.load_manifest() {
            resolved
                .manifest
                .models
                .iter()
                .find(|entry| entry.feature == ModelFeature::RemoveBg && entry.default)
                .or_else(|| {
                    resolved
                        .manifest
                        .models
                        .iter()
                        .find(|entry| entry.feature == ModelFeature::RemoveBg)
                })
                .map(|entry| entry.id.clone())
                .unwrap_or_else(|| DEFAULT_REMOVE_BG_MODEL_ID.to_string())
        } else {
            DEFAULT_REMOVE_BG_MODEL_ID.to_string()
        }
    };

    let profile = options
        .model_profile
        .unwrap_or_else(|| RemoveBgModelProfile::from_model_id(&model_id));

    Ok((model_id, profile))
}

/// Runs local ONNX background segmentation (`BiRefNet-lite` / `IS-Net`) on a decoded
/// [`DynamicImage`] via `ort_runtime`, returning the full-resolution alpha mask and active EP.
pub fn segment_dynamic_image<F>(
    image: &DynamicImage,
    model_id: &str,
    profile: RemoveBgModelProfile,
    ort_runtime: &OrtRuntimeCore<F>,
) -> Result<InferenceOutcome<RemoveBgMask>, AppError>
where
    F: OrtSessionFactory,
    F::Session: SegmentationSession,
{
    let spec = RemoveBgModelSpec::for_profile(profile);
    ort_runtime.run_session(model_id, |session| session.run_segmentation(image, &spec))
}

struct RuntimeRefs<'a, F: OrtSessionFactory> {
    config_store: &'a ConfigStore,
    model_manager: &'a ModelManager,
    ort_runtime: &'a OrtRuntimeCore<F>,
}

/// Removes the background from a single image file in memory, returning encoded output bytes
/// along with the full-resolution segmentation mask for preview/refinement (`FR-RB-01..02`).
pub fn remove_bg_to_memory<F>(
    input_path: &Path,
    options: &RemoveBgOptions,
    config_store: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntimeCore<F>,
) -> Result<RemoveBgMemoryResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: SegmentationSession,
{
    options.validate()?;
    let custom_bg = load_custom_background_if_needed(&options.background)?;
    let deps = RuntimeRefs {
        config_store,
        model_manager,
        ort_runtime,
    };
    remove_bg_to_memory_with_bg(input_path, options, custom_bg.as_ref(), &deps)
}

fn remove_bg_to_memory_with_bg<F>(
    input_path: &Path,
    options: &RemoveBgOptions,
    custom_background: Option<&DynamicImage>,
    deps: &RuntimeRefs<'_, F>,
) -> Result<RemoveBgMemoryResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: SegmentationSession,
{
    let (model_id, model_profile) =
        resolve_remove_bg_model(options, deps.config_store, deps.model_manager)?;
    let mut source = decode_source_image(input_path)?;

    let outcome = segment_dynamic_image(&source.image, &model_id, model_profile, deps.ort_runtime)?;
    if outcome.fallback_to_cpu {
        source.warnings.push(RemoveBgWarning::DirectMlFallbackToCpu);
    }

    let mask = outcome.output;
    let composited =
        apply_background_mode(&source.image, &mask, &options.background, custom_background)?;

    let encoded_bytes = encode_remove_bg_output(&composited, options)?;
    let output_size_bytes = encoded_bytes.len() as u64;

    Ok(RemoveBgMemoryResult {
        bytes: encoded_bytes,
        mask,
        model_id,
        model_profile,
        active_provider: outcome.active_provider.as_execution_provider(),
        fallback_to_cpu: outcome.fallback_to_cpu,
        source_format: source.source_format,
        output_format: options.output_format,
        width: source.image.width(),
        height: source.image.height(),
        original_size_bytes: source.original_size_bytes,
        output_size_bytes,
        warnings: source.warnings,
    })
}

/// Removes the background from a single image file and atomically commits the output to disk
/// honoring conflict policy and overwrite protection.
pub fn remove_bg_image<F>(
    input_path: &Path,
    output_dir: Option<&Path>,
    options: &RemoveBgOptions,
    default_output_config: &OutputConfig,
    config_store: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntimeCore<F>,
) -> Result<RemoveBgItemResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: SegmentationSession,
{
    options.validate()?;
    let custom_bg = load_custom_background_if_needed(&options.background)?;
    let deps = RuntimeRefs {
        config_store,
        model_manager,
        ort_runtime,
    };
    remove_bg_image_with_bg(
        input_path,
        output_dir,
        options,
        custom_bg.as_ref(),
        default_output_config,
        &deps,
    )
}

fn remove_bg_image_with_bg<F>(
    input_path: &Path,
    output_dir: Option<&Path>,
    options: &RemoveBgOptions,
    custom_background: Option<&DynamicImage>,
    default_output_config: &OutputConfig,
    deps: &RuntimeRefs<'_, F>,
) -> Result<RemoveBgItemResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: SegmentationSession,
{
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

    let processed = remove_bg_to_memory_with_bg(input_path, options, custom_background, deps)?;

    let naming = OutputNamingOptions {
        output_dir: effective_output_dir,
        suffix_pattern,
        target_extension: Some(processed.output_format.extension()),
        conflict_policy,
    };

    match commit_output_atomically(input_path, &naming, &processed.bytes)? {
        OutputPathResolution::Skip(existing_path) => Ok(RemoveBgItemResult {
            input_path: input_path.to_string_lossy().into_owned(),
            output_path: Some(existing_path.to_string_lossy().into_owned()),
            model_id: processed.model_id,
            active_provider: Some(processed.active_provider),
            fallback_to_cpu: processed.fallback_to_cpu,
            source_format: Some(processed.source_format),
            output_format: processed.output_format,
            width: processed.width,
            height: processed.height,
            original_size_bytes: processed.original_size_bytes,
            output_size_bytes: 0,
            skipped: true,
            warnings: processed.warnings,
            error_code: None,
            error_message: None,
        }),
        OutputPathResolution::Write(target_path) => Ok(RemoveBgItemResult {
            input_path: input_path.to_string_lossy().into_owned(),
            output_path: Some(target_path.to_string_lossy().into_owned()),
            model_id: processed.model_id,
            active_provider: Some(processed.active_provider),
            fallback_to_cpu: processed.fallback_to_cpu,
            source_format: Some(processed.source_format),
            output_format: processed.output_format,
            width: processed.width,
            height: processed.height,
            original_size_bytes: processed.original_size_bytes,
            output_size_bytes: processed.output_size_bytes,
            skipped: false,
            warnings: processed.warnings,
            error_code: None,
            error_message: None,
        }),
    }
}

/// Executes a single or batch `JobKind::RemoveBg` job sequentially through the shared job queue
/// with per-item cancellation, aggregate `job://progress` events, and per-item error isolation
/// (`FR-RB-03`).
pub fn run_remove_bg_job<F>(
    ctx: JobContext,
    payload: JobPayload,
    default_output_config: OutputConfig,
    config_store: ConfigStore,
    model_manager: ModelManager,
    ort_runtime: OrtRuntimeCore<F>,
) -> Result<JobResultMap, AppError>
where
    F: OrtSessionFactory,
    F::Session: SegmentationSession,
{
    if payload.inputs.is_empty() {
        return Err(AppError::ErrValidation(
            "Remove Background job requires at least one input file or folder".to_string(),
        ));
    }

    let options: RemoveBgOptions = serde_json::from_value(Value::Object(payload.options))
        .map_err(|err| AppError::ErrValidation(format!("Invalid remove_bg options: {err}")))?;
    options.validate()?;

    let (resolved_model_id, _) = resolve_remove_bg_model(&options, &config_store, &model_manager)?;
    // Fail fast before expanding/iterating if the required model weights are not installed.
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

    let effective_base_dir = explicit_output_dir.as_deref().or_else(|| {
        default_output_config
            .default_output_dir
            .as_deref()
            .filter(|dir| !dir.trim().is_empty())
            .map(Path::new)
    });

    // Decode custom background image once for the entire batch rather than repeating per item.
    let custom_background = load_custom_background_if_needed(&options.background)?;

    let expanded_inputs = expand_batch_inputs(&payload.inputs, options.preserve_folder_structure)?;
    let total = expanded_inputs.len();
    let isolate_item_errors = total > 1;
    let mut results = Vec::with_capacity(total);

    let deps = RuntimeRefs {
        config_store: &config_store,
        model_manager: &model_manager,
        ort_runtime: &ort_runtime,
    };

    for (idx, item) in expanded_inputs.into_iter().enumerate() {
        if ctx.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }

        let item_output_dir =
            resolve_mirrored_output_dir(effective_base_dir, item.relative_dir.as_deref());

        let item_result = match remove_bg_image_with_bg(
            &item.source_path,
            item_output_dir.as_deref(),
            &options,
            custom_background.as_ref(),
            &default_output_config,
            &deps,
        ) {
            Ok(result) => result,
            Err(err @ AppError::ErrCancelled) | Err(err @ AppError::ErrModelMissing(_)) => {
                return Err(err);
            }
            Err(err) if isolate_item_errors => {
                let logged = err.logged("features::remove_bg::service");
                RemoveBgItemResult {
                    input_path: item.source_path.to_string_lossy().into_owned(),
                    output_path: None,
                    model_id: resolved_model_id.clone(),
                    active_provider: None,
                    fallback_to_cpu: false,
                    source_format: None,
                    output_format: options.output_format,
                    width: 0,
                    height: 0,
                    original_size_bytes: fs::metadata(&item.source_path)
                        .map(|m| m.len())
                        .unwrap_or(0),
                    output_size_bytes: 0,
                    skipped: false,
                    warnings: Vec::new(),
                    error_code: Some(logged.code().to_string()),
                    error_message: Some(logged.to_string()),
                }
            }
            Err(err) => return Err(err),
        };

        results.push(item_result);

        if ctx.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }

        let done = idx + 1;
        let mut params = BTreeMap::new();
        params.insert("current".to_string(), MessageParam::Uint(done as u64));
        params.insert("total".to_string(), MessageParam::Uint(total as u64));
        ctx.report_progress(
            done as f32 / total as f32,
            "job_processing_item",
            Some(params),
            done,
            total,
        );
    }

    let batch_result = RemoveBgBatchResult::from_items(results);
    let value = serde_json::to_value(batch_result).map_err(|err| {
        AppError::ErrValidation(format!("Failed to serialize remove_bg batch result: {err}"))
    })?;

    let map: Map<String, Value> = match value {
        Value::Object(obj) => obj,
        _ => Map::new(),
    };

    Ok(Some(map))
}

fn load_custom_background_if_needed(
    mode: &RemoveBgBackgroundMode,
) -> Result<Option<DynamicImage>, AppError> {
    let RemoveBgBackgroundMode::CustomImage { path } = mode else {
        return Ok(None);
    };
    let decoded = decode_source_image(Path::new(path.trim()))?;
    Ok(Some(decoded.image))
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
        warnings.push(RemoveBgWarning::AnimatedGifFirstFrameOnly);
    }
    if source_format == ImageFormat::Tiff && is_multipage_tiff(input_path) {
        warnings.push(RemoveBgWarning::MultiPageTiffFirstPageOnly);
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

fn encode_remove_bg_output(
    image: &DynamicImage,
    options: &RemoveBgOptions,
) -> Result<Vec<u8>, AppError> {
    let empty_metadata = ExtractedMetadata::default();
    match options.output_format {
        RemoveBgOutputFormat::Png => encode_png_oxipng(
            image,
            options.effective_png_level(),
            true,
            &empty_metadata,
            None,
        ),
        RemoveBgOutputFormat::Webp => encode_webp_libwebp(image, options.quality, options.lossless),
        RemoveBgOutputFormat::Jpeg => encode_jpeg_mozjpeg(
            image,
            options.quality,
            RgbColor::default(),
            true,
            &empty_metadata,
        ),
    }
}
