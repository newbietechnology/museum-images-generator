use crate::features::compress::codecs::{ExtractedMetadata, encode_image};
use crate::features::compress::dto::{
    CompressOptions, MAX_COMPRESS_QUALITY, MIN_COMPRESS_QUALITY, ResolvedCompressFormat,
};
use crate::model::error::AppError;
use image::DynamicImage;

/// Maximum number of encoding iterations permitted by `FR-CMP-06` target file size binary search.
pub const MAX_TARGET_SIZE_ITERATIONS: usize = 5;

/// Outcome of encoding an image toward a target byte budget (`FR-CMP-06`).
#[derive(Debug, Clone)]
pub struct TargetSizeEncodeOutcome {
    /// Final encoded image bytes (highest quality under target, or minimum achievable bytes).
    pub bytes: Vec<u8>,
    /// Quality value (`1..=100`) selected for lossy formats, or `None` for lossless/PNG encodes.
    pub quality_used: Option<u8>,
    /// Number of codec encode iterations performed (`1..=MAX_TARGET_SIZE_ITERATIONS`).
    pub iterations: usize,
    /// `true` when `bytes.len() as u64 <= target_bytes`.
    pub target_met: bool,
}

/// Encodes `image` toward `target_bytes` using bounded binary search over lossy quality
/// (`1..=100`, at most [`MAX_TARGET_SIZE_ITERATIONS`] encodes per `FR-CMP-06`).
///
/// - For lossless modes or PNG (which has no lossy quality slider), performs a single encode and
///   reports whether the result fits within `target_bytes`.
/// - For lossy JPEG, WebP, and AVIF targets, searches for the highest quality whose encoded output
///   is `<= target_bytes`. If no candidate fits by the final iteration, probes `MIN_COMPRESS_QUALITY`
///   (`1`) so the caller receives the minimum achievable byte size alongside `target_met = false`.
pub fn encode_to_target_size(
    image: &DynamicImage,
    format: ResolvedCompressFormat,
    options: &CompressOptions,
    metadata: &ExtractedMetadata,
    source_png_bytes: Option<&[u8]>,
    target_bytes: u64,
) -> Result<TargetSizeEncodeOutcome, AppError> {
    if format == ResolvedCompressFormat::Png || options.effective_lossless() {
        let bytes = encode_image(image, format, options, metadata, source_png_bytes)?;
        let target_met = (bytes.len() as u64) <= target_bytes;
        return Ok(TargetSizeEncodeOutcome {
            bytes,
            quality_used: None,
            iterations: 1,
            target_met,
        });
    }

    let mut low = MIN_COMPRESS_QUALITY;
    let mut high = MAX_COMPRESS_QUALITY;
    let mut best_under_target: Option<(u8, Vec<u8>)> = None;
    let mut smallest_overall: Option<(u8, Vec<u8>)> = None;
    let mut tried_min_quality = false;
    let mut iterations = 0usize;

    for iter_idx in 0..MAX_TARGET_SIZE_ITERATIONS {
        if low > high {
            break;
        }

        let candidate_quality = if iter_idx == MAX_TARGET_SIZE_ITERATIONS - 1
            && best_under_target.is_none()
            && !tried_min_quality
        {
            MIN_COMPRESS_QUALITY
        } else {
            low + (high - low) / 2
        };

        if candidate_quality == MIN_COMPRESS_QUALITY {
            tried_min_quality = true;
        }

        let mut trial_options = options.clone();
        trial_options.quality = Some(candidate_quality);
        trial_options.lossless = Some(false);

        let encoded = encode_image(image, format, &trial_options, metadata, source_png_bytes)?;
        iterations += 1;
        let encoded_len = encoded.len() as u64;

        let is_smaller_than_smallest = match &smallest_overall {
            Some((_, prev)) => encoded.len() < prev.len(),
            None => true,
        };

        if encoded_len <= target_bytes {
            let should_update_best = match &best_under_target {
                Some((best_q, _)) => candidate_quality > *best_q,
                None => true,
            };
            if is_smaller_than_smallest {
                smallest_overall = Some((candidate_quality, encoded.clone()));
            }
            if should_update_best {
                best_under_target = Some((candidate_quality, encoded));
            }
            if candidate_quality == MAX_COMPRESS_QUALITY {
                break;
            }
            low = candidate_quality.saturating_add(1);
        } else {
            if is_smaller_than_smallest {
                smallest_overall = Some((candidate_quality, encoded));
            }
            if candidate_quality == MIN_COMPRESS_QUALITY {
                break;
            }
            high = candidate_quality.saturating_sub(1);
        }
    }

    if let Some((quality, bytes)) = best_under_target {
        return Ok(TargetSizeEncodeOutcome {
            bytes,
            quality_used: Some(quality),
            iterations,
            target_met: true,
        });
    }

    if let Some((quality, bytes)) = smallest_overall {
        return Ok(TargetSizeEncodeOutcome {
            bytes,
            quality_used: Some(quality),
            iterations,
            target_met: false,
        });
    }

    Err(AppError::ErrValidation(
        "Target file size search produced no encoded output".to_string(),
    ))
}
