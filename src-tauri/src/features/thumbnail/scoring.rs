use crate::features::thumbnail::dto::{
    DEFAULT_YUNET_MODEL_ID, MAX_TOP_CANDIDATE_COUNT, YtExtractedFrame, YtFaceBox,
    YtFrameHeuristicMetrics, YtFrameScoringConfig, YtFrameScoringResult, YtScoredFrame,
    YtScoringWarning,
};
use crate::features::thumbnail::yunet::{YuNetFaceSession, compute_face_framing_score};
use crate::model::catalog::ModelFeature;
use crate::model::error::AppError;
use crate::model::provider::ExecutionProvider;
use crate::services::config_store::ConfigStore;
use crate::services::image_ops::open_validated_reader;
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::ModelManager;
use crate::services::ort_runtime::{OrtRuntimeCore, OrtSessionFactory};
use image::DynamicImage;
use image::imageops::{FilterType, resize};
use tokio_util::sync::CancellationToken;

/// Maximum analysis width for deterministic CPU heuristic scoring (keeps per-frame latency < 5 ms).
const HEURISTIC_MAX_WIDTH: u32 = 640;

/// Normalization scale for 8-bit discrete Laplacian variance (`1 - exp(-var / k)`).
const LAPLACIAN_NORM_SCALE: f32 = 500.0;

/// RAII guard ensuring the `YuNet` ONNX session is immediately evicted after frame scoring
/// so `< 0.1 GB` VRAM is released before Stage 2 VLM execution (`hardware-and-budgets.md`).
struct YuNetUnloadGuard<'a, F: OrtSessionFactory> {
    runtime: &'a OrtRuntimeCore<F>,
    model_id: Option<String>,
}

impl<F: OrtSessionFactory> Drop for YuNetUnloadGuard<'_, F> {
    fn drop(&mut self) {
        if let Some(ref model_id) = self.model_id {
            self.runtime.unload_model(model_id);
        }
    }
}

/// Computes pure-CPU Laplacian sharpness, exposure, and contrast heuristics for `image` (`FR-YT-03`).
pub fn compute_frame_heuristics(image: &DynamicImage) -> Result<YtFrameHeuristicMetrics, AppError> {
    compute_frame_heuristics_with_thresholds(image, 0.12, 0.20)
}

fn compute_frame_heuristics_with_thresholds(
    image: &DynamicImage,
    min_sharpness_score: f32,
    min_exposure_score: f32,
) -> Result<YtFrameHeuristicMetrics, AppError> {
    let (src_w, src_h) = (image.width(), image.height());
    if src_w == 0 || src_h == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot score a zero-sized video frame".to_string(),
        ));
    }

    let luma_img = if src_w > HEURISTIC_MAX_WIDTH {
        let ratio = (HEURISTIC_MAX_WIDTH as f32) / (src_w as f32);
        let new_h = ((src_h as f32) * ratio).round().max(1.0) as u32;
        resize(
            &image.to_luma8(),
            HEURISTIC_MAX_WIDTH,
            new_h,
            FilterType::Triangle,
        )
    } else {
        image.to_luma8()
    };

    let w = luma_img.width() as usize;
    let h = luma_img.height() as usize;
    let pixels = luma_img.as_raw();
    let count = pixels.len().max(1) as f64;

    let mut sum = 0.0_f64;
    let mut sum_sq = 0.0_f64;
    for &p in pixels {
        let norm = f64::from(p) / 255.0;
        sum += norm;
        sum_sq += norm * norm;
    }
    let mean_luma = (sum / count) as f32;
    let var_luma = ((sum_sq / count) - (sum / count).powi(2)).max(0.0);
    let luma_std = var_luma.sqrt() as f32;

    // 3x3 discrete Laplacian variance on interior pixels: 4*c - up - down - left - right.
    let laplacian_variance = if w >= 3 && h >= 3 {
        let mut lap_sum = 0.0_f64;
        let mut lap_sq_sum = 0.0_f64;
        let interior_count = ((w - 2) * (h - 2)) as f64;
        for y in 1..(h - 1) {
            let row = y * w;
            let up = (y - 1) * w;
            let down = (y + 1) * w;
            for x in 1..(w - 1) {
                let c = i32::from(pixels[row + x]);
                let lap = f64::from(
                    4 * c
                        - i32::from(pixels[up + x])
                        - i32::from(pixels[down + x])
                        - i32::from(pixels[row + x - 1])
                        - i32::from(pixels[row + x + 1]),
                );
                lap_sum += lap;
                lap_sq_sum += lap * lap;
            }
        }
        let lap_mean = lap_sum / interior_count;
        ((lap_sq_sum / interior_count) - lap_mean * lap_mean).max(0.0) as f32
    } else {
        0.0
    };

    let sharpness_score =
        (1.0 - (-laplacian_variance / LAPLACIAN_NORM_SCALE).exp()).clamp(0.0, 1.0);

    // Balanced mid-key window [0.30, 0.72] scores 1.0; dark/blown-out transition frames drop to 0.
    let exposure_score = if (0.30..=0.72).contains(&mean_luma) {
        1.0
    } else if mean_luma < 0.30 {
        ((mean_luma - 0.08) / 0.22).clamp(0.0, 1.0)
    } else {
        ((0.95 - mean_luma) / 0.23).clamp(0.0, 1.0)
    };

    let contrast_score = (luma_std / 0.22).clamp(0.0, 1.0);

    let rejected_as_transition = !(0.12..=0.90).contains(&mean_luma)
        || exposure_score < min_exposure_score
        || sharpness_score < min_sharpness_score;

    Ok(YtFrameHeuristicMetrics {
        laplacian_variance,
        sharpness_score,
        mean_luminance: mean_luma,
        luminance_std: luma_std,
        exposure_score,
        contrast_score,
        rejected_as_transition,
    })
}

/// Combines sharpness, exposure/contrast balance, and optional `YuNet` face framing score
/// into a single `[0.0, 1.0]` composite ranking score.
pub fn combine_frame_score(
    heuristics: &YtFrameHeuristicMetrics,
    face_score: f32,
    yunet_enabled: bool,
) -> f32 {
    let exposure_contrast = 0.60 * heuristics.exposure_score + 0.40 * heuristics.contrast_score;
    let raw = if yunet_enabled {
        0.40 * heuristics.sharpness_score + 0.25 * exposure_contrast + 0.35 * face_score
    } else {
        0.60 * heuristics.sharpness_score + 0.40 * exposure_contrast
    };
    raw.clamp(0.0, 1.0)
}

fn resolve_installed_yunet_model_id(
    config_store: &ConfigStore,
    model_manager: &ModelManager,
    explicit_override: Option<&str>,
) -> Option<String> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(explicit) = explicit_override.map(str::trim).filter(|s| !s.is_empty()) {
        candidates.push(explicit.to_string());
    }
    if let Ok(settings) = config_store.get()
        && let Some(configured) = settings
            .default_models
            .get(ModelFeature::YtFaceScoring.as_str())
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
            .filter(|m| m.feature == ModelFeature::YtFaceScoring && m.default)
        {
            candidates.push(entry.id.clone());
        }
        for entry in resolved
            .manifest
            .models
            .iter()
            .filter(|m| m.feature == ModelFeature::YtFaceScoring && !m.default)
        {
            candidates.push(entry.id.clone());
        }
    }
    candidates.push(DEFAULT_YUNET_MODEL_ID.to_string());

    candidates
        .into_iter()
        .find(|id| model_manager.resolve_installed_model_path(id).is_ok())
}

fn push_unique_warning(warnings: &mut Vec<YtScoringWarning>, warning: YtScoringWarning) {
    if !warnings.contains(&warning) {
        warnings.push(warning);
    }
}

/// Evaluates extracted candidate frames with local sharpness/exposure heuristics and optional
/// `YuNet` ONNX face detection, immediately unloads `YuNet` after scoring, and returns the
/// top ranked candidates (`FR-YT-03`).
pub fn score_and_rank_frames<F>(
    frames: &[YtExtractedFrame],
    config: &YtFrameScoringConfig,
    config_store: &ConfigStore,
    model_manager: &ModelManager,
    ort_runtime: &OrtRuntimeCore<F>,
    cancel: &CancellationToken,
    on_progress: Option<&(dyn Fn(f32) + Send + Sync)>,
) -> Result<YtFrameScoringResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: YuNetFaceSession,
{
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    if frames.is_empty() {
        return Err(AppError::ErrValidation(
            "Cannot score an empty candidate frame list".to_string(),
        ));
    }

    let mut warnings: Vec<YtScoringWarning> = Vec::new();
    let yunet_model_id = resolve_installed_yunet_model_id(
        config_store,
        model_manager,
        config.yunet_model_id.as_deref(),
    );
    if yunet_model_id.is_none() {
        push_unique_warning(&mut warnings, YtScoringWarning::YuNetModelMissing);
    }

    // RAII drop guard guarantees YuNet session is evicted even on cancellation or error.
    let _unload_guard = YuNetUnloadGuard {
        runtime: ort_runtime,
        model_id: yunet_model_id.clone(),
    };

    let mut yunet_active = yunet_model_id.is_some();
    let mut yunet_used = false;
    let mut yunet_provider: Option<ExecutionProvider> = None;

    let total = frames.len();
    let mut scored: Vec<YtScoredFrame> = Vec::with_capacity(total);
    let mut filtered_transition_count = 0usize;

    if let Some(cb) = on_progress {
        cb(0.0);
    }

    for (pos, frame) in frames.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }

        let decoded = open_validated_reader(&frame.path)?
            .decode()
            .map_err(|err| {
                AppError::ErrImageDecode(format!(
                    "Failed to decode candidate frame '{}': {err}",
                    frame.path.display()
                ))
            })?;

        let heuristics = compute_frame_heuristics_with_thresholds(
            &decoded,
            config.min_sharpness_score,
            config.min_exposure_score,
        )?;
        if heuristics.rejected_as_transition && !frame.is_manual_take {
            filtered_transition_count += 1;
        }

        let mut faces: Vec<YtFaceBox> = Vec::new();
        let mut face_score = 0.0_f32;

        // Skip YuNet inference on rejected pitch-black/white auto-scanned transition frames to save compute.
        if yunet_active
            && (frame.is_manual_take || !heuristics.rejected_as_transition)
            && let Some(ref model_id) = yunet_model_id
        {
            match ort_runtime.run_session(model_id, |session| {
                session.detect_faces(
                    &decoded,
                    config.yunet_score_threshold,
                    config.yunet_nms_iou_threshold,
                )
            }) {
                Ok(outcome) => {
                    yunet_used = true;
                    yunet_provider = Some(outcome.active_provider.as_execution_provider());
                    if outcome.fallback_to_cpu {
                        push_unique_warning(&mut warnings, YtScoringWarning::YuNetCpuFallback);
                    }
                    face_score = compute_face_framing_score(
                        &outcome.output,
                        decoded.width(),
                        decoded.height(),
                    );
                    faces = outcome.output;
                }
                Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
                Err(err) => {
                    // Graceful degradation: log reason and continue remaining frames with heuristics.
                    log_backend(
                        LogLevel::Warn,
                        "features::thumbnail::scoring",
                        Some("/thumbnail"),
                        &format!(
                            "YuNet face scoring failed on frame {} ({}); falling back to heuristic scoring",
                            frame.index,
                            err.code()
                        ),
                    );
                    yunet_active = false;
                    push_unique_warning(&mut warnings, YtScoringWarning::YuNetRuntimeFallback);
                }
            }
        }

        scored.push(YtScoredFrame {
            index: frame.index,
            path: frame.path.clone(),
            timestamp_sec: frame.timestamp_sec,
            width: decoded.width(),
            height: decoded.height(),
            heuristics,
            faces,
            face_score,
            composite_score: 0.0,
            is_manual_take: frame.is_manual_take,
        });

        if let Some(cb) = on_progress {
            cb(((pos + 1) as f32 / total as f32).clamp(0.0, 1.0));
        }
    }

    // Score every frame with ONE consistent weighting formula (avoiding mixed formulas if YuNet
    // failed mid-batch or if transition frames appeared before the first clean frame).
    let consistent_yunet = yunet_used && yunet_active;
    for item in &mut scored {
        let effective_face = if consistent_yunet {
            item.face_score
        } else {
            0.0
        };
        item.composite_score =
            combine_frame_score(&item.heuristics, effective_face, consistent_yunet);
    }

    let manual_count = scored.iter().filter(|f| f.is_manual_take).count();
    let all_transitions = manual_count == 0 && filtered_transition_count == total;
    if all_transitions {
        push_unique_warning(
            &mut warnings,
            YtScoringWarning::AllFramesFlaggedAsTransition,
        );
    }

    // Prioritize user-captured timeline takes (`1..=6`) strictly ahead of auto-scanned frames,
    // then clean auto-scanned candidates ahead of transition frames by descending composite score.
    scored.sort_by(|a, b| {
        b.is_manual_take
            .cmp(&a.is_manual_take)
            .then_with(|| {
                let a_rejected = !a.is_manual_take && a.heuristics.rejected_as_transition;
                let b_rejected = !b.is_manual_take && b.heuristics.rejected_as_transition;
                a_rejected.cmp(&b_rejected)
            })
            .then_with(|| b.composite_score.total_cmp(&a.composite_score))
            .then_with(|| a.index.cmp(&b.index))
    });

    let target_k = config.top_k.clamp(1, MAX_TOP_CANDIDATE_COUNT).min(total);
    let clean_count = total.saturating_sub(filtered_transition_count);
    let keep_count = if clean_count > 0 {
        clean_count.max(manual_count).min(target_k)
    } else {
        // Review Focus #1: never return an empty list when all frames are dark/blurry.
        target_k
    };
    scored.truncate(keep_count);

    Ok(YtFrameScoringResult {
        candidates: scored,
        total_evaluated: total,
        filtered_transition_count,
        yunet_used,
        yunet_provider,
        warnings,
    })
}
