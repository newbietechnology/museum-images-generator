use crate::features::compress::codecs::{ExtractedMetadata, encode_image, resize_if_needed};
use crate::features::compress::dto::{
    CompressBatchResult, CompressFormat, CompressItemResult, CompressMemoryResult, CompressOptions,
    CompressWarning, DEFAULT_COMPRESS_SUFFIX, ResolvedCompressFormat, compute_savings,
};
use crate::features::compress::target_size::encode_to_target_size;
use crate::model::error::AppError;
use crate::model::job::JobPayload;
use crate::model::settings::OutputConfig;
use crate::services::file_ops::{
    OutputNamingOptions, OutputPathResolution, commit_output_atomically, ensure_writable_dir,
    expand_batch_inputs, resolve_mirrored_output_dir,
};
use crate::services::image_ops::{
    is_animated_gif, open_validated_reader, supported_format_name, validate_dimensions,
    validate_input_path,
};
use crate::services::job_queue::{JobContext, JobResultMap};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Compresses a single image in memory without writing to disk.
///
/// Useful for live single-image byte-reduction estimation and as the core step of [`compress_image`].
pub fn compress_to_memory(
    input_path: &Path,
    options: &CompressOptions,
) -> Result<CompressMemoryResult, AppError> {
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
    if supported_format_name(source_format).is_none() {
        return Err(AppError::ErrImageDecode(
            "Unsupported or unrecognized image format".to_string(),
        ));
    }

    let mut warnings = Vec::new();
    if source_format == ImageFormat::Gif && is_animated_gif(input_path) {
        warnings.push(CompressWarning::AnimatedGifFirstFrameOnly);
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

    let target_format =
        resolve_target_format(options.format, source_format, decoded.color().has_alpha());

    if options.effective_lossless()
        && matches!(
            target_format,
            ResolvedCompressFormat::Jpeg | ResolvedCompressFormat::Avif
        )
    {
        warnings.push(CompressWarning::LosslessNotSupportedForFormat);
    }

    let preserve_exif_in_output = !options.strip_metadata
        && metadata.exif.is_some()
        && matches!(
            target_format,
            ResolvedCompressFormat::Jpeg | ResolvedCompressFormat::Png
        );

    if orientation != Orientation::NoTransforms && !preserve_exif_in_output {
        decoded.apply_orientation(orientation);
    }

    let (working_image, resized) = resize_if_needed(&decoded, options.max_dimension);
    let output_width = working_image.width();
    let output_height = working_image.height();

    let can_pass_source_png = source_format == ImageFormat::Png
        && target_format == ResolvedCompressFormat::Png
        && !resized
        && orientation == Orientation::NoTransforms;

    let source_png_bytes = if can_pass_source_png {
        Some(fs::read(input_path).map_err(|err| {
            AppError::ErrImageDecode(format!("Failed to read source PNG bytes: {err}"))
        })?)
    } else {
        None
    };

    let target_bytes_limit = options
        .target_size_kb
        .map(|kb| u64::from(kb).saturating_mul(1024));

    let (encoded_bytes, target_quality_used) = if let Some(target_bytes) = target_bytes_limit {
        let outcome = encode_to_target_size(
            &working_image,
            target_format,
            options,
            &metadata,
            source_png_bytes.as_deref(),
            target_bytes,
        )?;
        if !outcome.target_met {
            warnings.push(CompressWarning::TargetSizeUnreachable);
        }
        (outcome.bytes, outcome.quality_used)
    } else {
        let bytes = encode_image(
            &working_image,
            target_format,
            options,
            &metadata,
            source_png_bytes.as_deref(),
        )?;
        (bytes, None)
    };

    let same_format = source_matches_target(source_format, target_format);
    let output_is_larger = (encoded_bytes.len() as u64) > original_size_bytes;
    let original_within_target =
        target_bytes_limit.is_none_or(|limit| original_size_bytes <= limit);

    let can_keep_original = output_is_larger
        && options.keep_original_if_smaller
        && original_within_target
        && same_format
        && !resized
        && (!options.strip_metadata || metadata.exif.is_none());

    let (final_bytes, kept_original) = if can_keep_original {
        warnings.push(CompressWarning::OutputLargerThanOriginal);
        let original_bytes = match source_png_bytes {
            Some(bytes) => bytes,
            None => fs::read(input_path).map_err(|err| {
                AppError::ErrImageDecode(format!("Failed to read original image bytes: {err}"))
            })?,
        };
        (original_bytes, true)
    } else {
        if output_is_larger {
            warnings.push(CompressWarning::OutputLargerThanOriginal);
        }
        (encoded_bytes, false)
    };

    let compressed_size_bytes = final_bytes.len() as u64;
    let (bytes_saved, percent_saved) = compute_savings(original_size_bytes, compressed_size_bytes);

    Ok(CompressMemoryResult {
        bytes: final_bytes,
        format: target_format,
        width: output_width,
        height: output_height,
        original_size_bytes,
        compressed_size_bytes,
        bytes_saved,
        percent_saved,
        kept_original,
        target_quality_used,
        warnings,
    })
}

/// Compresses a single image file and atomically commits the result to disk using `file_ops`
/// overwrite protection and collision policies.
pub fn compress_image(
    input_path: &Path,
    output_dir: Option<&Path>,
    options: &CompressOptions,
    default_output_config: &OutputConfig,
) -> Result<CompressItemResult, AppError> {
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

    let default_suffix = if default_output_config.filename_suffix.is_empty() {
        DEFAULT_COMPRESS_SUFFIX
    } else {
        default_output_config.filename_suffix.as_str()
    };
    let suffix_pattern = options.suffix_pattern.as_deref().unwrap_or(default_suffix);
    let conflict_policy = options
        .conflict_policy
        .unwrap_or(default_output_config.conflict_policy);

    let compressed = compress_to_memory(input_path, options)?;

    let naming = OutputNamingOptions {
        output_dir: effective_output_dir,
        suffix_pattern,
        target_extension: Some(compressed.format.extension()),
        conflict_policy,
    };

    match commit_output_atomically(input_path, &naming, &compressed.bytes)? {
        OutputPathResolution::Skip(existing_path) => Ok(CompressItemResult {
            input_path: input_path.to_string_lossy().into_owned(),
            output_path: existing_path.to_string_lossy().into_owned(),
            format: compressed.format,
            width: compressed.width,
            height: compressed.height,
            original_size_bytes: compressed.original_size_bytes,
            compressed_size_bytes: 0,
            bytes_saved: 0,
            percent_saved: 0.0,
            kept_original: false,
            skipped: true,
            target_quality_used: compressed.target_quality_used,
            warnings: compressed.warnings,
        }),
        OutputPathResolution::Write(target_path) => Ok(CompressItemResult {
            input_path: input_path.to_string_lossy().into_owned(),
            output_path: target_path.to_string_lossy().into_owned(),
            format: compressed.format,
            width: compressed.width,
            height: compressed.height,
            original_size_bytes: compressed.original_size_bytes,
            compressed_size_bytes: compressed.compressed_size_bytes,
            bytes_saved: compressed.bytes_saved,
            percent_saved: compressed.percent_saved,
            kept_original: compressed.kept_original,
            skipped: false,
            target_quality_used: compressed.target_quality_used,
            warnings: compressed.warnings,
        }),
    }
}

/// Executes a `JobKind::Compress` job on the shared `JobQueue` Tokio/Rayon pool with
/// per-item cancellation and structured `CompressBatchResult` telemetry.
pub fn run_compress_job(
    ctx: JobContext,
    payload: JobPayload,
    default_output_config: OutputConfig,
) -> Result<JobResultMap, AppError> {
    if payload.inputs.is_empty() {
        return Err(AppError::ErrValidation(
            "Compress job requires at least one input file".to_string(),
        ));
    }

    let options: CompressOptions = serde_json::from_value(Value::Object(payload.options))
        .map_err(|err| AppError::ErrValidation(format!("Invalid compress options: {err}")))?;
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
        compress_image(
            &item.source_path,
            item_output_dir.as_deref(),
            &options,
            &default_output_config,
        )
    })?;

    let batch_result = CompressBatchResult::from_items(items);
    let value = serde_json::to_value(batch_result).map_err(|err| {
        AppError::ErrValidation(format!("Failed to serialize compress batch result: {err}"))
    })?;

    let map: Map<String, Value> = match value {
        Value::Object(obj) => obj,
        _ => Map::new(),
    };

    Ok(Some(map))
}

fn resolve_target_format(
    requested: CompressFormat,
    source_format: ImageFormat,
    has_alpha: bool,
) -> ResolvedCompressFormat {
    match requested {
        CompressFormat::Jpeg => ResolvedCompressFormat::Jpeg,
        CompressFormat::Png => ResolvedCompressFormat::Png,
        CompressFormat::Webp => ResolvedCompressFormat::Webp,
        CompressFormat::Avif => ResolvedCompressFormat::Avif,
        CompressFormat::Auto => match source_format {
            ImageFormat::Jpeg => ResolvedCompressFormat::Jpeg,
            ImageFormat::Png => ResolvedCompressFormat::Png,
            ImageFormat::WebP => ResolvedCompressFormat::Webp,
            ImageFormat::Avif => ResolvedCompressFormat::Avif,
            _ if has_alpha => ResolvedCompressFormat::Png,
            _ => ResolvedCompressFormat::Jpeg,
        },
    }
}

fn source_matches_target(source: ImageFormat, target: ResolvedCompressFormat) -> bool {
    matches!(
        (source, target),
        (ImageFormat::Jpeg, ResolvedCompressFormat::Jpeg)
            | (ImageFormat::Png, ResolvedCompressFormat::Png)
            | (ImageFormat::WebP, ResolvedCompressFormat::Webp)
            | (ImageFormat::Avif, ResolvedCompressFormat::Avif)
    )
}
