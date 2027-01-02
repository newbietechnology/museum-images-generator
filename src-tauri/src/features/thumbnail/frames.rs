use crate::features::thumbnail::dto::{YtExtractedFrame, YtFrameScanConfig, YtFrameScanPlan};
use crate::model::error::AppError;
use crate::services::sidecar_yt::{
    FFMPEG_SCAN_TIMEOUT_SECS, SidecarKind, SidecarRunOptions, YtSidecarRunner,
    verify_ffmpeg_lgpl_banner,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const FFMPEG_VERSION_TIMEOUT_SECS: u64 = 10;
const FFMPEG_PROBE_TIMEOUT_SECS: u64 = 20;
const FFMPEG_SINGLE_FRAME_TIMEOUT_SECS: u64 = 30;

/// Metadata probed from a local video file using bundled LGPL `ffmpeg -hide_banner -i`.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalVideoProbe {
    pub duration_sec: f64,
    pub width: u32,
    pub height: u32,
    pub codec: String,
}

/// Parses duration, pixel dimensions, and primary video codec from `ffmpeg -hide_banner -i` stderr.
pub fn parse_ffmpeg_probe_output(stderr: &str) -> Result<LocalVideoProbe, AppError> {
    let mut duration_sec: Option<f64> = None;
    let mut width: Option<u32> = None;
    let mut height: Option<u32> = None;
    let mut codec: Option<String> = None;

    for line in stderr.lines() {
        let trimmed = line.trim();
        if duration_sec.is_none()
            && let Some((_, rest)) = trimmed.split_once("Duration:")
        {
            let token = rest.split(',').next().map(str::trim).unwrap_or("");
            if let Some(secs) = parse_hms_duration(token) {
                duration_sec = Some(secs);
            }
        }
        if codec.is_none()
            && let Some((_, rest)) = trimmed.split_once("Video:")
        {
            let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
            if let Some(first) = parts.first() {
                let raw_codec = first
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
                if !raw_codec.is_empty() {
                    codec = Some(raw_codec.to_ascii_lowercase());
                }
            }
            for part in &parts {
                if let Some((w, h)) = parse_dimensions_token(part) {
                    width = Some(w);
                    height = Some(h);
                    break;
                }
            }
        }
    }

    let (Some(w), Some(h), Some(codec_name)) = (width, height, codec) else {
        return Err(AppError::ErrValidation(
            "Unsupported or unreadable video file: no valid video stream found".to_string(),
        ));
    };

    Ok(LocalVideoProbe {
        duration_sec: duration_sec.unwrap_or(0.0).max(0.0),
        width: w,
        height: h,
        codec: codec_name,
    })
}

fn parse_hms_duration(token: &str) -> Option<f64> {
    if token.is_empty() || token.eq_ignore_ascii_case("N/A") {
        return None;
    }
    let mut parts = token.split(':');
    let hours: f64 = parts.next()?.trim().parse().ok()?;
    let mins: f64 = parts.next()?.trim().parse().ok()?;
    let secs: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || !hours.is_finite() || !mins.is_finite() || !secs.is_finite() {
        return None;
    }
    if hours < 0.0 || mins < 0.0 || secs < 0.0 {
        return None;
    }
    Some(hours * 3600.0 + mins * 60.0 + secs)
}

fn parse_dimensions_token(part: &str) -> Option<(u32, u32)> {
    let token = part.split_whitespace().next()?;
    let (w_str, h_str) = token.split_once('x')?;
    if !w_str.bytes().all(|b| b.is_ascii_digit()) || !h_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let w: u32 = w_str.parse().ok()?;
    let h: u32 = h_str.parse().ok()?;
    if (16..=16_384).contains(&w) && (16..=16_384).contains(&h) {
        Some((w, h))
    } else {
        None
    }
}

async fn verify_lgpl_ffmpeg(
    runner: &dyn YtSidecarRunner,
    cancel: &CancellationToken,
) -> Result<(), AppError> {
    let version_args = vec!["-version".to_string()];
    let version_out = runner
        .run_sidecar(
            SidecarKind::Ffmpeg,
            &version_args,
            SidecarRunOptions {
                timeout: Duration::from_secs(FFMPEG_VERSION_TIMEOUT_SECS),
                cancel: cancel.clone(),
                on_line: None,
            },
        )
        .await?;
    if version_out.exit_code != 0 {
        return Err(AppError::ErrValidation(
            "Failed to verify LGPL ffmpeg sidecar version banner".to_string(),
        ));
    }
    verify_ffmpeg_lgpl_banner(&version_out.stdout)
}

/// Probes a local video file via bundled LGPL `ffmpeg` (no `ffprobe` sidecar needed) to confirm
/// stream readability and extract duration, resolution, and codec (`FR-YT-01`, `FR-YT-02`).
pub async fn probe_video_file(
    runner: &dyn YtSidecarRunner,
    video_path: &Path,
    cancel: CancellationToken,
) -> Result<LocalVideoProbe, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    verify_lgpl_ffmpeg(runner, &cancel).await?;

    let args = vec![
        "-hide_banner".to_string(),
        "-i".to_string(),
        video_path.to_string_lossy().into_owned(),
    ];
    let out = runner
        .run_sidecar(
            SidecarKind::Ffmpeg,
            &args,
            SidecarRunOptions {
                timeout: Duration::from_secs(FFMPEG_PROBE_TIMEOUT_SECS),
                cancel,
                on_line: None,
            },
        )
        .await?;

    // `ffmpeg -i <file>` without an output exits non-zero even on valid files; parse stderr directly.
    parse_ffmpeg_probe_output(&out.stderr)
}

/// Extracts a single high-quality JPEG frame at `timestamp_sec` via bundled LGPL `ffmpeg`
/// for Step 1 `Video Edit` timeline takes (`1..=6`) and marks it as `is_manual_take: true`.
pub async fn extract_single_frame_at_timestamp(
    runner: &dyn YtSidecarRunner,
    video_path: &Path,
    output_path: &Path,
    timestamp_sec: f64,
    index: usize,
    cancel: CancellationToken,
) -> Result<YtExtractedFrame, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    if !timestamp_sec.is_finite() || timestamp_sec < 0.0 {
        return Err(AppError::ErrValidation(
            "Timeline take timestamp must be a non-negative finite number".to_string(),
        ));
    }
    verify_lgpl_ffmpeg(runner, &cancel).await?;

    let ts_str = format!("{timestamp_sec:.3}");
    let args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-ss".to_string(),
        ts_str,
        "-i".to_string(),
        video_path.to_string_lossy().into_owned(),
        "-frames:v".to_string(),
        "1".to_string(),
        "-vf".to_string(),
        "scale='min(1280,iw)':-2".to_string(),
        "-q:v".to_string(),
        "2".to_string(),
        "-y".to_string(),
        output_path.to_string_lossy().into_owned(),
    ];

    let out = runner
        .run_sidecar(
            SidecarKind::Ffmpeg,
            &args,
            SidecarRunOptions {
                timeout: Duration::from_secs(FFMPEG_SINGLE_FRAME_TIMEOUT_SECS),
                cancel: cancel.clone(),
                on_line: None,
            },
        )
        .await?;

    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    if out.exit_code != 0 || !output_path.is_file() {
        let summary = out
            .stderr
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("ffmpeg failed to capture timeline frame");
        return Err(AppError::ErrImageDecode(format!(
            "Failed capturing timeline take at {timestamp_sec:.2}s: {summary}"
        )));
    }

    let out_owned = output_path.to_path_buf();
    let (width, height) = tokio::task::spawn_blocking(move || image::image_dimensions(&out_owned))
        .await
        .map_err(|err| AppError::ErrImageDecode(format!("Frame probe task failed: {err}")))?
        .map_err(|err| {
            AppError::ErrImageDecode(format!(
                "Captured timeline frame is not a valid image: {err}"
            ))
        })?;

    Ok(YtExtractedFrame {
        index,
        path: output_path.to_path_buf(),
        timestamp_sec,
        width,
        height,
        is_manual_take: true,
    })
}

/// Computes deterministic adaptive sampling parameters for LGPL `ffmpeg` frame extraction
/// so short, standard, and long videos all yield a bounded `20–40` candidate set.
pub fn compute_frame_scan_plan(duration_sec: u64, config: &YtFrameScanConfig) -> YtFrameScanPlan {
    let max_frames = config.target_max_frames.clamp(1, 60);
    let min_frames = config.target_min_frames.clamp(1, max_frames);
    let baseline_slots = ((min_frames + max_frames) / 2).max(1) as f64;

    let interval_sec = if duration_sec == 0 {
        5.0
    } else {
        ((duration_sec as f64) / baseline_slots).max(1.0)
    };

    let min_scene_gap_sec = config.min_scene_gap_sec.clamp(0.5, interval_sec);
    let scene_threshold = config.scene_threshold.clamp(0.05, 0.95);
    let max_frame_width = config.max_frame_width.clamp(320, 1920);

    YtFrameScanPlan {
        interval_sec,
        max_frames,
        scene_threshold,
        min_scene_gap_sec,
        max_frame_width,
    }
}

/// Builds the LGPL `ffmpeg` argument vector for combined scene-change + interval candidate
/// frame extraction with `showinfo` timestamp reporting and `-progress pipe:1`.
pub fn build_ffmpeg_scan_args(
    video_path: &Path,
    frames_dir: &Path,
    plan: &YtFrameScanPlan,
) -> Vec<String> {
    let filtergraph = format!(
        "select='isnan(prev_selected_t)+gte(t-prev_selected_t,{interval:.3})+(gt(scene,{scene:.3})*gte(t-prev_selected_t,{gap:.3}))',scale='min({width},iw)':-2,showinfo",
        interval = plan.interval_sec,
        scene = plan.scene_threshold,
        gap = plan.min_scene_gap_sec,
        width = plan.max_frame_width,
    );
    let output_pattern = frames_dir
        .join("frame_%04d.jpg")
        .to_string_lossy()
        .into_owned();

    vec![
        "-hide_banner".to_string(),
        "-nostats".to_string(),
        "-loglevel".to_string(),
        "info".to_string(),
        "-i".to_string(),
        video_path.to_string_lossy().into_owned(),
        "-vf".to_string(),
        filtergraph,
        "-fps_mode".to_string(),
        "vfr".to_string(),
        "-frames:v".to_string(),
        plan.max_frames.to_string(),
        "-q:v".to_string(),
        "2".to_string(),
        "-progress".to_string(),
        "pipe:1".to_string(),
        output_pattern,
    ]
}

/// Extracts `pts_time` (in seconds) from an `ffmpeg` `showinfo` filter log line.
pub fn parse_ffmpeg_showinfo_pts_time(line: &str) -> Option<f64> {
    let (_, after) = line.split_once("pts_time:")?;
    let token = after.split_whitespace().next()?;
    let secs: f64 = token.parse().ok()?;
    if secs.is_finite() && secs >= 0.0 {
        Some(secs)
    } else {
        None
    }
}

/// Extracts elapsed media timestamp (in seconds) from an `ffmpeg -progress pipe:1` line.
pub fn parse_ffmpeg_progress_out_time_sec(line: &str) -> Option<f64> {
    let trimmed = line.trim();
    let raw = trimmed
        .strip_prefix("out_time_us=")
        .or_else(|| trimmed.strip_prefix("out_time_ms="))?;
    let micros: i64 = raw.trim().parse().ok()?;
    if micros < 0 {
        return None;
    }
    Some((micros as f64) / 1_000_000.0)
}

/// Verifies the `ffmpeg` sidecar is strictly LGPL-compliant, scans candidate frames into
/// `frames_dir` with cooperative cancellation and progress callbacks, and validates output JPEGs.
pub async fn scan_video_frames(
    runner: &dyn YtSidecarRunner,
    video_path: &Path,
    frames_dir: &Path,
    duration_sec: u64,
    config: &YtFrameScanConfig,
    cancel: CancellationToken,
    on_progress: Option<Arc<dyn Fn(f32) + Send + Sync>>,
) -> Result<Vec<YtExtractedFrame>, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    verify_lgpl_ffmpeg(runner, &cancel).await?;

    let plan = compute_frame_scan_plan(duration_sec, config);
    let args = build_ffmpeg_scan_args(video_path, frames_dir, &plan);
    let timestamps = Arc::new(Mutex::new(Vec::<f64>::new()));
    let timestamps_cb = Arc::clone(&timestamps);
    let duration_f64 = (duration_sec as f64).max(1.0);

    let line_cb = Arc::new(move |line: &str| {
        if let Some(pts) = parse_ffmpeg_showinfo_pts_time(line)
            && let Ok(mut guard) = timestamps_cb.lock()
        {
            guard.push(pts);
        }
        if let Some(progress_cb) = &on_progress
            && let Some(out_secs) = parse_ffmpeg_progress_out_time_sec(line)
        {
            progress_cb(((out_secs / duration_f64) as f32).clamp(0.0, 1.0));
        }
    });

    let output = runner
        .run_sidecar(
            SidecarKind::Ffmpeg,
            &args,
            SidecarRunOptions {
                timeout: Duration::from_secs(FFMPEG_SCAN_TIMEOUT_SECS),
                cancel: cancel.clone(),
                on_line: Some(line_cb),
            },
        )
        .await?;

    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    if output.exit_code != 0 {
        let summary = output
            .stderr
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("ffmpeg exited with non-zero status");
        return Err(AppError::ErrImageDecode(format!(
            "Failed scanning candidate video frames: {summary}"
        )));
    }

    let captured_timestamps = timestamps
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    let frames_dir_owned = frames_dir.to_path_buf();
    let interval_fallback = plan.interval_sec;

    tokio::task::spawn_blocking(move || {
        collect_scanned_frames(&frames_dir_owned, &captured_timestamps, interval_fallback)
    })
    .await
    .map_err(|err| AppError::ErrImageDecode(format!("Frame collection task failed: {err}")))?
}

fn collect_scanned_frames(
    frames_dir: &Path,
    captured_timestamps: &[f64],
    interval_fallback: f64,
) -> Result<Vec<YtExtractedFrame>, AppError> {
    let entries = fs::read_dir(frames_dir).map_err(|err| {
        AppError::ErrOutputNotWritable(format!("Failed reading scanned frames directory: {err}"))
    })?;

    let mut frame_paths: Vec<PathBuf> = Vec::new();
    for entry_res in entries {
        let entry = entry_res.map_err(|err| {
            AppError::ErrOutputNotWritable(format!("Failed inspecting scanned frame entry: {err}"))
        })?;
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() == 0 {
            continue;
        }
        let is_jpg = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
        if is_jpg {
            frame_paths.push(path);
        }
    }

    frame_paths.sort();

    let mut frames = Vec::with_capacity(frame_paths.len());
    for (index, path) in frame_paths.into_iter().enumerate() {
        let (width, height) = image::image_dimensions(&path).map_err(|err| {
            AppError::ErrImageDecode(format!(
                "Scanned frame '{}' is not a valid image: {err}",
                path.display()
            ))
        })?;
        let timestamp_sec = captured_timestamps
            .get(index)
            .copied()
            .unwrap_or((index as f64) * interval_fallback);
        frames.push(YtExtractedFrame {
            index,
            path,
            timestamp_sec,
            width,
            height,
            is_manual_take: false,
        });
    }

    if frames.is_empty() {
        return Err(AppError::ErrImageDecode(
            "ffmpeg extracted zero candidate frames from the downloaded video".to_string(),
        ));
    }

    Ok(frames)
}
