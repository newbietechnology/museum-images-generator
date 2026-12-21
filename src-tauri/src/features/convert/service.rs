use crate::features::convert::codecs::encode_converted_image;
use crate::features::convert::dto::{
    ConvertBatchResult, ConvertFormat, ConvertItemResult, ConvertMemoryResult, ConvertOptions,
    ConvertWarning,
};
use crate::model::error::AppError;
use crate::model::job::JobPayload;
use crate::model::settings::OutputConfig;
use crate::services::file_ops::{
    OutputNamingOptions, OutputPathResolution, commit_output_atomically, ensure_writable_dir,
    expand_batch_inputs, resolve_mirrored_output_dir,
};
use crate::services::image_ops::{
    ExtractedMetadata, is_animated_gif, is_multipage_tiff, normalize_to_srgb8,
    open_validated_reader, supported_format_name, validate_dimensions, validate_input_path,
};
use crate::services::job_queue::{JobContext, JobResultMap};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Converts a single image file in memory without writing to disk.
pub fn convert_to_memory(
    input_path: &Path,
    options: &ConvertOptions,
) -> Result<ConvertMemoryResult, AppError> {
    options.validate()?;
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
        warnings.push(ConvertWarning::AnimatedGifFirstFrameOnly);
    }
    if source_format == ImageFormat::Tiff && is_multipage_tiff(input_path) {
        warnings.push(ConvertWarning::MultiPageTiffFirstPageOnly);
    }

    let mut decoder = reader.into_decoder().map_err(|err| {
        AppError::ErrImageDecode(format!("Failed to initialize image decoder: {err}"))
    })?;

    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let metadata = ExtractedMetadata {
        exif: decoder.exif_metadata().ok().flatten(),
        icc_profile: decoder.icc_profile().ok().flatten(),
    };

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

    let preserve_exif_in_output = !options.strip_metadata
        && metadata.exif.is_some()
        && matches!(options.format, ConvertFormat::Jpeg | ConvertFormat::Png);

    if orientation != Orientation::NoTransforms && !preserve_exif_in_output {
        decoded.apply_orientation(orientation);
    }

    let normalized = normalize_to_srgb8(decoded);
    let output_width = normalized.width();
    let output_height = normalized.height();

    let encoded_bytes = encode_converted_image(&normalized, options, &metadata)?;
    let output_size_bytes = encoded_bytes.len() as u64;

    let ico_sizes = if options.format == ConvertFormat::Ico {
        options.normalized_ico_sizes()
    } else {
        Vec::new()
    };

    Ok(ConvertMemoryResult {
        bytes: encoded_bytes,
        source_format: source_format_name.to_string(),
        target_format: options.format,
        width: output_width,
        height: output_height,
        original_size_bytes,
        output_size_bytes,
        ico_sizes,
        warnings,
    })
}

/// Converts a single image file and atomically commits the output to disk honoring overwrite
/// protection and collision policies.
pub fn convert_image(
    input_path: &Path,
    output_dir: Option<&Path>,
    options: &ConvertOptions,
    default_output_config: &OutputConfig,
) -> Result<ConvertItemResult, AppError> {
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

    let converted = convert_to_memory(input_path, options)?;

    let naming = OutputNamingOptions {
        output_dir: effective_output_dir,
        suffix_pattern,
        target_extension: Some(converted.target_format.extension()),
        conflict_policy,
    };

    match commit_output_atomically(input_path, &naming, &converted.bytes)? {
        OutputPathResolution::Skip(existing_path) => Ok(ConvertItemResult {
            input_path: input_path.to_string_lossy().into_owned(),
            output_path: existing_path.to_string_lossy().into_owned(),
            source_format: converted.source_format,
            target_format: converted.target_format,
            width: converted.width,
            height: converted.height,
            original_size_bytes: converted.original_size_bytes,
            output_size_bytes: 0,
            ico_sizes: converted.ico_sizes,
            skipped: true,
            warnings: converted.warnings,
        }),
        OutputPathResolution::Write(target_path) => Ok(ConvertItemResult {
            input_path: input_path.to_string_lossy().into_owned(),
            output_path: target_path.to_string_lossy().into_owned(),
            source_format: converted.source_format,
            target_format: converted.target_format,
            width: converted.width,
            height: converted.height,
            original_size_bytes: converted.original_size_bytes,
            output_size_bytes: converted.output_size_bytes,
            ico_sizes: converted.ico_sizes,
            skipped: false,
            warnings: converted.warnings,
        }),
    }
}

/// Executes a `JobKind::Convert` job on the shared `JobQueue` Tokio/Rayon pool with
/// per-item cancellation and structured `ConvertBatchResult` telemetry.
pub fn run_convert_job(
    ctx: JobContext,
    payload: JobPayload,
    default_output_config: OutputConfig,
) -> Result<JobResultMap, AppError> {
    if payload.inputs.is_empty() {
        return Err(AppError::ErrValidation(
            "Convert job requires at least one input file".to_string(),
        ));
    }

    let options: ConvertOptions = serde_json::from_value(Value::Object(payload.options))
        .map_err(|err| AppError::ErrValidation(format!("Invalid convert options: {err}")))?;
    options.validate()?;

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

    let expanded_inputs = expand_batch_inputs(&payload.inputs, options.preserve_folder_structure)?;

    let items = ctx.run_parallel_items(expanded_inputs, |item, _job_ctx| {
        let item_output_dir =
            resolve_mirrored_output_dir(effective_base_dir, item.relative_dir.as_deref());
        convert_image(
            &item.source_path,
            item_output_dir.as_deref(),
            &options,
            &default_output_config,
        )
    })?;

    let batch_result = ConvertBatchResult::from_items(items);
    let value = serde_json::to_value(batch_result).map_err(|err| {
        AppError::ErrValidation(format!("Failed to serialize convert batch result: {err}"))
    })?;

    let map: Map<String, Value> = match value {
        Value::Object(obj) => obj,
        _ => Map::new(),
    };

    Ok(Some(map))
}
