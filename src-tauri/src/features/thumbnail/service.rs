use crate::features::thumbnail::captions::extract_best_transcript_from_dir;
use crate::features::thumbnail::dto::{
    LocalVideoSession, TimelineTake, ValidatedYoutubeUrl, WARNING_GENERATIVE_UNAVAILABLE_FALLBACK,
    YT_DEFAULT_BLUEPRINT_COUNT, YT_LOCAL_VIDEO_EXTENSIONS, YT_MAX_BLUEPRINT_COUNT,
    YT_MAX_MANUAL_TAKES, YT_MIN_BLUEPRINT_COUNT, YtAiEditRequest, YtAiEditResult,
    YtBlueprintPlanRequest, YtCanvasAspect, YtChapter, YtExtractedFrame, YtFaceHarmonizationConfig,
    YtFacePlacement, YtFrameScanConfig, YtFrameScoringConfig, YtFrameScoringResult, YtMetadata,
    YtPrepareProgress, YtPrepareStage, YtRenderedVariant, YtSessionContext, YtThumbnailBlueprint,
    YtThumbnailQuality, YtThumbnailVariant, YtTranscript, YtVideoDownloadConfig, YtVlmLanguage,
};
use crate::features::thumbnail::face_pipeline::{
    HarmonizedFaceOutput, PreparedUserFace, ThumbnailFaceOrtSession, prepare_user_face,
};
use crate::features::thumbnail::frames::{
    extract_single_frame_at_timestamp, probe_video_file, scan_video_frames,
};
use crate::features::thumbnail::harmonize::{composite_harmonized_face_rgb, harmonize_face_rgba};
use crate::features::thumbnail::render::{
    build_generative_prompt, build_masked_generative_prompt, decode_mask_alpha_map,
    describe_mask_region, finalize_generated_variant, finalize_masked_generated_variant,
    render_blueprint_variant,
};
use crate::features::thumbnail::scoring::score_and_rank_frames;
use crate::features::thumbnail::vlm::{
    MAX_CONTEXT_SNIPPET_CHARS, build_context_snippet, build_heuristic_video_titles,
    edit_thumbnail_blueprint_with_ai, generate_video_titles_with_vlm, plan_thumbnail_blueprints,
};
use crate::features::thumbnail::yunet::YuNetFaceSession;
use crate::model::error::AppError;
use crate::model::job::JobPayload;
use crate::model::settings::{ConflictPolicy, Locale};
use crate::services::config_store::ConfigStore;
use crate::services::file_ops::{
    OutputNamingOptions, OutputPathResolution, commit_output_atomically, ensure_writable_dir,
};
use crate::services::image_ops::open_validated_reader;
use crate::services::job_queue::{JobContext, JobResultMap};
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::ModelManager;
use crate::services::model_manager::download::{DiskSpaceChecker, check_disk_space};
use crate::services::ort_runtime::{OrtRuntimeCore, OrtSessionFactory};
use crate::services::sd_runtime::{
    DEFAULT_SD_TIMEOUT_SECS, LocalSdProcessRunner, SdGenerateRequest, SdProcessRunner,
    SdRuntimeCore,
};
use crate::services::sidecar_yt::{
    CAPTION_TIMEOUT_SECS, DOWNLOAD_TIMEOUT_SECS, MAX_DOWNLOAD_FILESIZE_MB, SidecarKind,
    SidecarRunOptions, YtSessionTempDir, YtSidecarRunner, build_caption_args, build_download_args,
    build_metadata_args, map_ytdlp_stderr_to_error, parse_ytdlp_progress_line,
};
use crate::services::vlm_runtime::{VlmProcessRunner, VlmRuntimeCore};
use image::ImageFormat;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Hard upper bound (`10 MiB`) on official YouTube thumbnail downloads.
pub const MAX_OFFICIAL_THUMBNAIL_BYTES: usize = 10 * 1024 * 1024;

/// Duration threshold (`2 hours`) above which video downloads switch to bounded segment sampling.
pub const LONG_VIDEO_THRESHOLD_SECS: u64 = 7_200;

const LONG_VIDEO_MAX_SEGMENTS: usize = 8;
const LONG_VIDEO_UNIFORM_SEGMENTS: usize = 6;
const LONG_VIDEO_SEGMENT_WINDOW_SECS: u64 = 60;

const THUMBNAIL_HTTP_TIMEOUT_SECS: u64 = 20;

const WATCH_HOSTS: &[&str] = &["youtube.com", "www.youtube.com", "m.youtube.com"];
const SHORT_HOSTS: &[&str] = &["youtu.be", "www.youtu.be"];

/// Returns `true` when `candidate` is a valid 11-character YouTube video ID (`[A-Za-z0-9_-]{11}`).
pub fn is_valid_youtube_video_id(candidate: &str) -> bool {
    candidate.len() == 11
        && candidate
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Validates and normalizes standard, mobile, `youtu.be`, and Shorts YouTube URLs.
///
/// Rejects non-HTTP(S) schemes, embedded credentials, non-YouTube hosts, flag-like prefixes,
/// control characters, and malformed video IDs. Strips extra query parameters (such as
/// playlists or timestamps) into a canonical single-video URL.
pub fn validate_youtube_url(raw: &str) -> Result<ValidatedYoutubeUrl, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::ErrValidation(
            "YouTube URL must not be empty".to_string(),
        ));
    }
    if trimmed.starts_with('-')
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(AppError::ErrValidation(
            "YouTube URL contains invalid characters".to_string(),
        ));
    }

    let rest = if let Some(after) = strip_scheme_ignore_case(trimmed, "https://") {
        after
    } else if let Some(after) = strip_scheme_ignore_case(trimmed, "http://") {
        after
    } else {
        return Err(AppError::ErrValidation(
            "YouTube URL must start with https:// or http://".to_string(),
        ));
    };

    if rest.contains('\\') {
        return Err(AppError::ErrValidation(
            "YouTube URL must not contain backslashes".to_string(),
        ));
    }

    let without_fragment = rest.split('#').next().unwrap_or(rest);
    let authority_end = without_fragment
        .find(['/', '?'])
        .unwrap_or(without_fragment.len());
    let authority = &without_fragment[..authority_end];
    let path_and_query = &without_fragment[authority_end..];

    if authority.is_empty() || authority.contains('@') {
        return Err(AppError::ErrValidation(
            "YouTube URL has an invalid host authority".to_string(),
        ));
    }

    let host_raw = match authority.split_once(':') {
        Some((h, port)) if port == "443" || port == "80" => h,
        Some(_) => {
            return Err(AppError::ErrValidation(
                "YouTube URL uses an unsupported port".to_string(),
            ));
        }
        None => authority,
    };
    let host = host_raw.to_ascii_lowercase();

    let (path, query) = match path_and_query.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path_and_query, None),
    };
    let segments: Vec<&str> = path.split('/').filter(|seg| !seg.is_empty()).collect();

    if SHORT_HOSTS.contains(&host.as_str()) {
        if segments.len() != 1 || !is_valid_youtube_video_id(segments[0]) {
            return Err(AppError::ErrValidation(
                "Missing or invalid YouTube video ID in youtu.be URL".to_string(),
            ));
        }
        let video_id = segments[0].to_string();
        return Ok(ValidatedYoutubeUrl {
            normalized_url: format!("https://www.youtube.com/watch?v={video_id}"),
            video_id,
            is_shorts: false,
        });
    }

    if !WATCH_HOSTS.contains(&host.as_str()) {
        return Err(AppError::ErrValidation(
            "URL must belong to youtube.com or youtu.be".to_string(),
        ));
    }

    if segments.first().copied() == Some("shorts") {
        let Some(video_id) = segments.get(1).copied() else {
            return Err(AppError::ErrValidation(
                "Missing YouTube Shorts video ID".to_string(),
            ));
        };
        if segments.len() != 2 || !is_valid_youtube_video_id(video_id) {
            return Err(AppError::ErrValidation(
                "Invalid YouTube Shorts video ID".to_string(),
            ));
        }
        return Ok(ValidatedYoutubeUrl {
            normalized_url: format!("https://www.youtube.com/shorts/{video_id}"),
            video_id: video_id.to_string(),
            is_shorts: true,
        });
    }

    if segments.is_empty() || (segments.len() == 1 && segments[0] == "watch") {
        let video_id = query
            .and_then(|q| extract_query_param(q, "v"))
            .unwrap_or("");
        if !is_valid_youtube_video_id(video_id) {
            return Err(AppError::ErrValidation(
                "Missing or invalid 'v' video ID parameter".to_string(),
            ));
        }
        return Ok(ValidatedYoutubeUrl {
            normalized_url: format!("https://www.youtube.com/watch?v={video_id}"),
            video_id: video_id.to_string(),
            is_shorts: false,
        });
    }

    Err(AppError::ErrValidation(
        "Unsupported YouTube URL path; use a video watch, Shorts, or youtu.be link".to_string(),
    ))
}

fn strip_scheme_ignore_case<'a>(input: &'a str, scheme: &str) -> Option<&'a str> {
    let prefix = input.get(..scheme.len())?;
    if prefix.eq_ignore_ascii_case(scheme) {
        Some(&input[scheme.len()..])
    } else {
        None
    }
}

fn extract_query_param<'a>(query: &'a str, target_key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((key, value)) = pair.split_once('=')
            && key == target_key
        {
            return Some(value);
        }
    }
    None
}

const ALLOWED_THUMBNAIL_HOSTS: &[&str] = &[
    "i.ytimg.com",
    "i1.ytimg.com",
    "i2.ytimg.com",
    "i3.ytimg.com",
    "i4.ytimg.com",
    "i9.ytimg.com",
    "img.youtube.com",
];

/// Returns `true` strictly for HTTPS URLs hosted on official YouTube image CDN domains.
pub fn is_allowed_youtube_thumbnail_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }

    let Some(rest) = strip_scheme_ignore_case(trimmed, "https://") else {
        return false;
    };
    if rest.contains('\\') {
        return false;
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return false;
    }

    let host = authority.to_ascii_lowercase();
    ALLOWED_THUMBNAIL_HOSTS.contains(&host.as_str())
}

/// Parses `yt-dlp --dump-single-json` stdout into a sanitized [`YtMetadata`] DTO.
pub fn parse_ytdlp_metadata_json(
    raw_json: &str,
    fallback_video_id: &str,
) -> Result<YtMetadata, AppError> {
    let trimmed = raw_json.trim();
    if trimmed.is_empty() {
        return Err(AppError::ErrYtUnavailable(
            "yt-dlp returned empty metadata response".to_string(),
        ));
    }

    let root: Value = serde_json::from_str(trimmed).map_err(|err| {
        AppError::ErrYtUnavailable(format!("Failed to parse yt-dlp metadata JSON: {err}"))
    })?;

    let id = root
        .get("id")
        .and_then(Value::as_str)
        .filter(|candidate| is_valid_youtube_video_id(candidate))
        .unwrap_or(fallback_video_id)
        .to_string();

    let title = root
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();

    let description = root
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let duration_sec = root
        .get("duration")
        .and_then(Value::as_f64)
        .filter(|d| d.is_finite() && *d >= 0.0)
        .map(|d| d.round() as u64)
        .unwrap_or(0);

    let chapters = parse_chapters(root.get("chapters"));
    let caption_languages = collect_caption_languages(&root);
    let captions_available = !caption_languages.is_empty();
    let thumbnails = build_sanitized_thumbnails(&id, root.get("thumbnails"));

    Ok(YtMetadata {
        id,
        title,
        description,
        duration_sec,
        chapters,
        captions_available,
        caption_languages,
        thumbnails,
    })
}

fn parse_chapters(value: Option<&Value>) -> Vec<YtChapter> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };

    items
        .iter()
        .filter_map(|item| {
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty())?
                .to_string();
            let start_time_sec = item
                .get("start_time")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v >= 0.0)?;
            let end_time_sec = item
                .get("end_time")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v >= start_time_sec)
                .unwrap_or(start_time_sec);
            Some(YtChapter {
                title,
                start_time_sec,
                end_time_sec,
            })
        })
        .collect()
}

fn collect_caption_languages(root: &Value) -> Vec<String> {
    let mut langs = BTreeSet::new();
    for field in ["subtitles", "automatic_captions"] {
        if let Some(map) = root.get(field).and_then(Value::as_object) {
            for (lang, tracks) in map {
                let has_tracks = tracks.as_array().is_some_and(|arr| !arr.is_empty());
                let trimmed_lang = lang.trim();
                if has_tracks && !trimmed_lang.is_empty() {
                    langs.insert(trimmed_lang.to_string());
                }
            }
        }
    }
    langs.into_iter().collect()
}

fn classify_thumbnail_quality(url: &str) -> Option<YtThumbnailQuality> {
    let path_only = url.split(['?', '#']).next().unwrap_or(url);
    let file_name = path_only
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if file_name.starts_with("maxresdefault.") {
        Some(YtThumbnailQuality::Maxres)
    } else if file_name.starts_with("sddefault.") {
        Some(YtThumbnailQuality::Sd)
    } else if file_name.starts_with("hqdefault.") {
        Some(YtThumbnailQuality::Hq)
    } else if file_name.starts_with("mqdefault.") {
        Some(YtThumbnailQuality::Mq)
    } else {
        None
    }
}

fn build_sanitized_thumbnails(
    video_id: &str,
    raw_thumbnails: Option<&Value>,
) -> Vec<YtThumbnailVariant> {
    let mut matched: HashMap<YtThumbnailQuality, YtThumbnailVariant> = HashMap::new();

    if let Some(items) = raw_thumbnails.and_then(Value::as_array) {
        for item in items {
            let Some(url) = item.get("url").and_then(Value::as_str) else {
                continue;
            };
            if !is_allowed_youtube_thumbnail_url(url) {
                continue;
            }
            let Some(quality) = classify_thumbnail_quality(url) else {
                continue;
            };

            let width = item
                .get("width")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let height = item
                .get("height")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok());
            let is_jpg = url.to_ascii_lowercase().contains(".jpg");

            let should_replace = match matched.get(&quality) {
                None => true,
                Some(existing) => is_jpg && !existing.url.to_ascii_lowercase().contains(".jpg"),
            };

            if should_replace {
                matched.insert(
                    quality,
                    YtThumbnailVariant {
                        quality,
                        url: url.to_string(),
                        width,
                        height,
                    },
                );
            }
        }
    }

    YtThumbnailQuality::ALL_ORDERED
        .into_iter()
        .map(|quality| {
            matched.remove(&quality).unwrap_or_else(|| {
                let (default_w, default_h) = quality.default_dimensions();
                YtThumbnailVariant {
                    quality,
                    url: format!(
                        "https://i.ytimg.com/vi/{video_id}/{}",
                        quality.ytimg_filename()
                    ),
                    width: Some(default_w),
                    height: Some(default_h),
                }
            })
        })
        .collect()
}

/// Validates `raw_url` and fetches video metadata (including chapters, captions availability,
/// and official thumbnail URLs) via the managed `yt-dlp` sidecar runner.
pub async fn fetch_metadata(
    runner: &dyn YtSidecarRunner,
    raw_url: &str,
) -> Result<YtMetadata, AppError> {
    let validated = validate_youtube_url(raw_url)?;
    let args = build_metadata_args(&validated.normalized_url);
    let output = runner.run_ytdlp(&args).await?;

    if output.exit_code != 0 {
        return Err(map_ytdlp_stderr_to_error(&output.stderr));
    }

    parse_ytdlp_metadata_json(&output.stdout, &validated.video_id)
}

/// Raw image bytes downloaded for an official YouTube thumbnail.
#[derive(Debug, Clone)]
pub struct DownloadedThumbnail {
    pub bytes: Vec<u8>,
}

/// Injectable async downloader for official YouTube thumbnail images so tests run 100% offline.
pub trait OfficialThumbnailDownloader: Send + Sync {
    fn fetch_bytes<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<DownloadedThumbnail, AppError>> + Send + 'a>>;
}

/// Production `reqwest`-backed official thumbnail downloader restricted strictly to YouTube CDN.
pub struct ReqwestThumbnailDownloader {
    client: reqwest::Client,
}

impl ReqwestThumbnailDownloader {
    /// Builds a bounded HTTPS client for fetching official YouTube thumbnails.
    ///
    /// Re-validates every redirect target against [`is_allowed_youtube_thumbnail_url`]
    /// to prevent SSRF via redirect to non-YouTube hosts.
    pub fn new() -> Result<Self, AppError> {
        let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 3 {
                attempt.error("Too many redirects while fetching YouTube thumbnail")
            } else if is_allowed_youtube_thumbnail_url(attempt.url().as_str()) {
                attempt.follow()
            } else {
                attempt.error("Redirect to non-YouTube thumbnail host blocked")
            }
        });

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(THUMBNAIL_HTTP_TIMEOUT_SECS))
            .redirect(redirect_policy)
            .build()
            .map_err(|err| {
                AppError::ErrYtUnavailable(format!("Failed to initialize HTTP client: {err}"))
            })?;
        Ok(Self { client })
    }
}

impl OfficialThumbnailDownloader for ReqwestThumbnailDownloader {
    fn fetch_bytes<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<DownloadedThumbnail, AppError>> + Send + 'a>> {
        let url_owned = url.to_string();
        let client = self.client.clone();

        Box::pin(async move {
            if !is_allowed_youtube_thumbnail_url(&url_owned) {
                return Err(AppError::ErrValidation(
                    "Refusing to download thumbnail from non-YouTube host".to_string(),
                ));
            }

            let mut response = client.get(&url_owned).send().await.map_err(|err| {
                if err.is_redirect() {
                    AppError::ErrValidation(
                        "Refusing thumbnail redirect to non-YouTube host".to_string(),
                    )
                } else {
                    AppError::ErrNetworkOffline
                }
            })?;

            let status = response.status();
            if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::GONE {
                return Err(AppError::ErrYtUnavailable(
                    "Requested official thumbnail quality is not available for this video"
                        .to_string(),
                ));
            }
            if !status.is_success() {
                return Err(AppError::ErrYtUnavailable(format!(
                    "YouTube thumbnail host returned HTTP {}",
                    status.as_u16()
                )));
            }

            if let Some(len) = response.content_length()
                && len > MAX_OFFICIAL_THUMBNAIL_BYTES as u64
            {
                return Err(AppError::ErrValidation(
                    "Official thumbnail exceeded maximum allowed size (10 MiB)".to_string(),
                ));
            }

            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| AppError::ErrNetworkOffline)?
            {
                if bytes.len().saturating_add(chunk.len()) > MAX_OFFICIAL_THUMBNAIL_BYTES {
                    return Err(AppError::ErrValidation(
                        "Official thumbnail exceeded maximum allowed size (10 MiB)".to_string(),
                    ));
                }
                bytes.extend_from_slice(&chunk);
            }

            Ok(DownloadedThumbnail { bytes })
        })
    }
}

/// Downloads an official YouTube thumbnail (`maxres`, `sd`, `hq`, `mq`) without downloading
/// the video and saves it atomically into `output_dir` with `AutoRename` conflict protection.
pub async fn download_official_thumbnail(
    downloader: &dyn OfficialThumbnailDownloader,
    raw_url: &str,
    quality: &str,
    output_dir: &Path,
) -> Result<PathBuf, AppError> {
    let validated = validate_youtube_url(raw_url)?;
    let parsed_quality = YtThumbnailQuality::parse(quality).ok_or_else(|| {
        AppError::ErrValidation(format!(
            "Unsupported thumbnail quality '{quality}'. Use maxres, sd, hq, or mq"
        ))
    })?;

    ensure_writable_dir(output_dir)?;

    let thumb_url = format!(
        "https://i.ytimg.com/vi/{}/{}",
        validated.video_id,
        parsed_quality.ytimg_filename()
    );
    let downloaded = downloader.fetch_bytes(&thumb_url).await?;

    if downloaded.bytes.is_empty() {
        return Err(AppError::ErrImageDecode(
            "Downloaded official thumbnail was empty".to_string(),
        ));
    }
    if downloaded.bytes.len() > MAX_OFFICIAL_THUMBNAIL_BYTES {
        return Err(AppError::ErrValidation(
            "Official thumbnail exceeded maximum allowed size (10 MiB)".to_string(),
        ));
    }

    let extension = match image::guess_format(&downloaded.bytes) {
        Ok(ImageFormat::Jpeg) => "jpg",
        Ok(ImageFormat::Png) => "png",
        Ok(ImageFormat::WebP) => "webp",
        _ => {
            return Err(AppError::ErrImageDecode(
                "Downloaded official thumbnail is not a valid JPEG, PNG, or WebP image".to_string(),
            ));
        }
    };

    let virtual_source = output_dir.join(".yt-thumbnail-source").join(format!(
        "{}_{}.{extension}",
        validated.video_id,
        parsed_quality.as_str()
    ));
    let output_dir_owned = output_dir.to_path_buf();
    let bytes = downloaded.bytes;

    let saved = tokio::task::spawn_blocking(move || {
        let naming = OutputNamingOptions {
            output_dir: Some(&output_dir_owned),
            suffix_pattern: "",
            target_extension: Some(extension),
            conflict_policy: ConflictPolicy::AutoRename,
        };
        commit_output_atomically(&virtual_source, &naming, &bytes)
    })
    .await
    .map_err(|err| {
        AppError::ErrOutputNotWritable(format!("Thumbnail save task failed: {err}"))
    })??;

    match saved {
        OutputPathResolution::Write(path) => Ok(path),
        OutputPathResolution::Skip(path) => Ok(path),
    }
}

/// Computes bounded `yt-dlp --download-sections` windows for very long videos (`> 2h`)
/// so disk usage and LGPL `ffmpeg` frame extraction stay predictable (`FR-YT-02`).
///
/// Returns an empty vector for videos `<= 2h` (full controlled `<= 720p` download).
pub fn compute_long_video_segments(duration_sec: u64, chapters: &[YtChapter]) -> Vec<String> {
    if duration_sec <= LONG_VIDEO_THRESHOLD_SECS {
        return Vec::new();
    }

    let mut anchors: Vec<u64> = Vec::new();
    if !chapters.is_empty() {
        let mut sorted_starts: Vec<u64> = chapters
            .iter()
            .map(|c| (c.start_time_sec.max(0.0).floor() as u64).min(duration_sec.saturating_sub(1)))
            .collect();
        sorted_starts.sort_unstable();
        sorted_starts.dedup();
        let count = sorted_starts.len().min(LONG_VIDEO_MAX_SEGMENTS);
        for idx in 0..count {
            let chapter_idx = if count == 1 {
                0
            } else {
                idx * (sorted_starts.len() - 1) / (count - 1)
            };
            let start = sorted_starts[chapter_idx];
            if anchors
                .last()
                .is_none_or(|&prev| start >= prev.saturating_add(LONG_VIDEO_SEGMENT_WINDOW_SECS))
            {
                anchors.push(start);
            }
        }
    } else {
        let usable_start = duration_sec / 20;
        let usable_end = duration_sec
            .saturating_sub(duration_sec / 10)
            .max(usable_start + 1);
        let span = usable_end.saturating_sub(usable_start);
        for idx in 0..LONG_VIDEO_UNIFORM_SEGMENTS {
            let offset = if LONG_VIDEO_UNIFORM_SEGMENTS <= 1 {
                0
            } else {
                span * (idx as u64) / ((LONG_VIDEO_UNIFORM_SEGMENTS - 1) as u64)
            };
            let start = usable_start
                .saturating_add(offset)
                .min(duration_sec.saturating_sub(1));
            if anchors
                .last()
                .is_none_or(|&prev| start >= prev.saturating_add(LONG_VIDEO_SEGMENT_WINDOW_SECS))
            {
                anchors.push(start);
            }
        }
    }

    anchors
        .into_iter()
        .filter_map(|start| {
            let end = start
                .saturating_add(LONG_VIDEO_SEGMENT_WINDOW_SECS)
                .min(duration_sec);
            (end > start).then(|| format!("*{start}-{end}"))
        })
        .collect()
}

/// Prepared YouTube media session owning the RAII [`YtSessionTempDir`] cleanup guard.
///
/// Dropping this handle automatically deletes `$APPCACHE/yt_sessions/<uuid>/` and all
/// extracted frames and temporary files.
#[derive(Debug)]
pub struct YtPreparedSession {
    session: YtSessionTempDir,
    pub metadata: YtMetadata,
    pub transcript: YtTranscript,
    pub frames: Vec<YtExtractedFrame>,
}

impl YtPreparedSession {
    /// Returns the UUID v4 session identifier.
    pub fn session_id(&self) -> &str {
        self.session.session_id()
    }

    /// Returns the isolated temp session root directory (`$APPCACHE/yt_sessions/<uuid>`).
    pub fn session_root_dir(&self) -> &Path {
        self.session.root_dir()
    }

    /// Returns the directory containing the extracted candidate JPEG frames.
    pub fn frames_dir(&self) -> PathBuf {
        self.session.frames_dir()
    }

    /// Explicitly cleans up the session directory immediately, returning bytes freed.
    pub fn cleanup(self) -> Result<u64, AppError> {
        self.session.cleanup()
    }
}

/// Callback receiving monotonic preparation progress updates across `downloading_video`,
/// `extracting_context`, and `scanning_frames`.
pub type YtPrepareProgressCallback = Arc<dyn Fn(YtPrepareProgress) + Send + Sync>;

/// Options controlling video download, frame scanning, cancellation, and progress reporting
/// for [`prepare_video_session`].
#[derive(Clone, Default)]
pub struct YtPrepareOptions {
    pub download: YtVideoDownloadConfig,
    pub scan: YtFrameScanConfig,
    pub manual_take_timestamps: Vec<f64>,
    pub cancel: CancellationToken,
    pub on_progress: Option<YtPrepareProgressCallback>,
}

/// Returns `true` when `path` has a supported Step 1 `Video Edit` local video extension
/// (`.mp4`, `.mkv`, `.webm`, `.mov`).
pub fn is_supported_local_video_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            YT_LOCAL_VIDEO_EXTENSIONS
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
}

/// Validates and normalizes Step 1 `Video Edit` timeline take timestamps (capped at `6`,
/// finite and non-negative).
pub fn validate_manual_take_timestamps(raw: &[f64]) -> Result<Vec<f64>, AppError> {
    if raw.len() > YT_MAX_MANUAL_TAKES {
        return Err(AppError::ErrValidation(format!(
            "At most {YT_MAX_MANUAL_TAKES} timeline takes are allowed (received {})",
            raw.len()
        )));
    }
    let mut validated = Vec::with_capacity(raw.len());
    for &ts in raw {
        if !ts.is_finite() || ts < 0.0 {
            return Err(AppError::ErrValidation(
                "Manual timeline take timestamps must be finite non-negative numbers".to_string(),
            ));
        }
        validated.push(ts);
    }
    Ok(validated)
}

/// Extracts up to `YT_MAX_MANUAL_TAKES` priority frames at user-requested timestamps via LGPL `ffmpeg`.
async fn extract_manual_take_frames(
    runner: &dyn YtSidecarRunner,
    video_path: &Path,
    frames_dir: &Path,
    timestamps: &[f64],
    duration_sec: f64,
    cancel: &CancellationToken,
) -> Result<Vec<YtExtractedFrame>, AppError> {
    let valid_ts = validate_manual_take_timestamps(timestamps)?;
    let mut takes = Vec::with_capacity(valid_ts.len());
    for (idx, &raw_ts) in valid_ts.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }
        let clamped_ts = if duration_sec > 0.0 {
            raw_ts.min((duration_sec - 0.05).max(0.0))
        } else {
            raw_ts
        };
        let out_path = frames_dir.join(format!("manual_take_{:02}.jpg", idx + 1));
        match extract_single_frame_at_timestamp(
            runner,
            video_path,
            &out_path,
            clamped_ts,
            idx,
            cancel.clone(),
        )
        .await
        {
            Ok(frame) => takes.push(frame),
            Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
            Err(err) => {
                log_backend(
                    LogLevel::Warn,
                    "features::thumbnail::service",
                    Some("/thumbnail"),
                    &format!("Skipping manual take at {clamped_ts:.2}s due to decode error: {err}"),
                );
            }
        }
    }
    Ok(takes)
}

fn merge_priority_and_scanned_frames(
    mut priority: Vec<YtExtractedFrame>,
    mut scanned: Vec<YtExtractedFrame>,
) -> Vec<YtExtractedFrame> {
    let offset = priority.len();
    for (i, frame) in priority.iter_mut().enumerate() {
        frame.index = i;
        frame.is_manual_take = true;
    }
    for (i, frame) in scanned.iter_mut().enumerate() {
        frame.index = offset + i;
        frame.is_manual_take = false;
    }
    priority.extend(scanned);
    priority
}

/// Orchestrates `M4-BE-02` media ingestion inside an isolated RAII UUID temp session:
/// 1. Validates URL, cancellation state, and free disk space under `cache_root`.
/// 2. Fetches video metadata (`yt-dlp --dump-single-json`) and computes `> 2h` segments if needed.
/// 3. Downloads `<= 720p` video + captions into `$APPCACHE/yt_sessions/<uuid>/media/`.
/// 4. Parses clean VTT/SRT captions (falling back gracefully to empty transcript if absent).
/// 5. Scans candidate frames with LGPL-verified `ffmpeg` into `frames/`.
/// 6. Deletes the downloaded raw video file immediately when `delete_video_after_scan` is set.
pub async fn prepare_video_session(
    runner: &dyn YtSidecarRunner,
    disk_checker: &dyn DiskSpaceChecker,
    cache_root: &Path,
    raw_url: &str,
    options: YtPrepareOptions,
) -> Result<YtPreparedSession, AppError> {
    let YtPrepareOptions {
        download: download_cfg,
        scan: scan_cfg,
        manual_take_timestamps,
        cancel,
        on_progress,
    } = options;
    let validated_manual_ts = validate_manual_take_timestamps(&manual_take_timestamps)?;
    let validated = validate_youtube_url(raw_url)?;
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let required_bytes = download_cfg
        .max_filesize_mb
        .clamp(32, MAX_DOWNLOAD_FILESIZE_MB)
        .saturating_mul(1024 * 1024);
    check_disk_space(disk_checker, cache_root, required_bytes)?;

    let metadata = fetch_metadata(runner, &validated.normalized_url).await?;
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    // RAII guard: any early `?`, cancel, error, or panic unwind cleans the UUID dir automatically.
    let session = YtSessionTempDir::create(cache_root)?;
    let media_dir = session.media_dir();
    let frames_dir = session.frames_dir();

    let last_overall = Arc::new(Mutex::new(0.0f32));
    let emit_progress = {
        let on_progress = on_progress.clone();
        let last_overall = Arc::clone(&last_overall);
        Arc::new(move |stage: YtPrepareStage, stage_progress: f32| {
            let clamped_stage = stage_progress.clamp(0.0, 1.0);
            let mapped = match stage {
                YtPrepareStage::StagingVideo => clamped_stage * 0.35,
                YtPrepareStage::DownloadingVideo => clamped_stage * 0.55,
                YtPrepareStage::ExtractingContext => 0.55 + clamped_stage * 0.10,
                YtPrepareStage::ScanningFrames => 0.65 + clamped_stage * 0.35,
            };
            let monotonic = if let Ok(mut guard) = last_overall.lock() {
                if mapped > *guard {
                    *guard = mapped;
                }
                *guard
            } else {
                mapped
            };
            if let Some(cb) = &on_progress {
                cb(YtPrepareProgress {
                    stage,
                    progress: monotonic,
                    stage_progress: clamped_stage,
                });
            }
        })
    };

    emit_progress(YtPrepareStage::DownloadingVideo, 0.0);

    let segments = compute_long_video_segments(metadata.duration_sec, &metadata.chapters);
    let ffmpeg_dir = runner.ffmpeg_binary_dir();
    let dl_args = build_download_args(
        &validated.normalized_url,
        &media_dir,
        &segments,
        download_cfg.max_height,
        download_cfg.max_filesize_mb,
        ffmpeg_dir.as_deref(),
    );

    let emit_dl = Arc::clone(&emit_progress);
    let dl_out = runner
        .run_sidecar(
            SidecarKind::YtDlp,
            &dl_args,
            SidecarRunOptions {
                timeout: Duration::from_secs(DOWNLOAD_TIMEOUT_SECS),
                cancel: cancel.clone(),
                on_line: Some(Arc::new(move |line: &str| {
                    if let Some(frac) = parse_ytdlp_progress_line(line) {
                        emit_dl(YtPrepareStage::DownloadingVideo, frac);
                    }
                })),
            },
        )
        .await?;

    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    if dl_out.exit_code != 0 {
        return Err(map_ytdlp_stderr_to_error(&dl_out.stderr));
    }
    emit_progress(YtPrepareStage::DownloadingVideo, 1.0);

    let video_path = find_downloaded_video_file(&media_dir)?;

    emit_progress(YtPrepareStage::ExtractingContext, 0.0);
    if metadata.captions_available
        && let Some(sub_lang) = select_single_caption_language(
            &metadata.caption_languages,
            &download_cfg.preferred_languages,
        )
    {
        let cap_args = build_caption_args(&validated.normalized_url, &media_dir, &sub_lang);
        match runner
            .run_sidecar(
                SidecarKind::YtDlp,
                &cap_args,
                SidecarRunOptions {
                    timeout: Duration::from_secs(CAPTION_TIMEOUT_SECS),
                    cancel: cancel.clone(),
                    on_line: None,
                },
            )
            .await
        {
            Ok(out) if out.exit_code == 0 => {}
            Ok(out) => {
                let mapped = map_ytdlp_stderr_to_error(&out.stderr);
                log_backend(
                    LogLevel::Warn,
                    "features::thumbnail::service",
                    Some("/thumbnail"),
                    &format!(
                        "Caption fetch for lang='{sub_lang}' failed (exit={}); continuing without transcript: {mapped}",
                        out.exit_code
                    ),
                );
            }
            Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
            Err(err) => {
                log_backend(
                    LogLevel::Warn,
                    "features::thumbnail::service",
                    Some("/thumbnail"),
                    &format!(
                        "Caption fetch for lang='{sub_lang}' errored; continuing without transcript: {err}"
                    ),
                );
            }
        }
        if cancel.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }
    }

    let media_dir_for_captions = media_dir.clone();
    let preferred_langs = download_cfg.preferred_languages.clone();
    let transcript = tokio::task::spawn_blocking(move || {
        extract_best_transcript_from_dir(&media_dir_for_captions, &preferred_langs)
    })
    .await
    .map_err(|err| {
        AppError::ErrYtUnavailable(format!("Caption extraction task failed: {err}"))
    })??;
    emit_progress(YtPrepareStage::ExtractingContext, 1.0);

    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    emit_progress(YtPrepareStage::ScanningFrames, 0.0);
    let effective_duration_sec = if segments.is_empty() {
        metadata.duration_sec
    } else {
        (segments.len() as u64).saturating_mul(LONG_VIDEO_SEGMENT_WINDOW_SECS)
    };
    let emit_scan = Arc::clone(&emit_progress);
    let priority_takes = if validated_manual_ts.is_empty() {
        Vec::new()
    } else {
        extract_manual_take_frames(
            runner,
            &video_path,
            &frames_dir,
            &validated_manual_ts,
            effective_duration_sec as f64,
            &cancel,
        )
        .await?
    };
    let scanned_frames = scan_video_frames(
        runner,
        &video_path,
        &frames_dir,
        effective_duration_sec,
        &scan_cfg,
        cancel.clone(),
        Some(Arc::new(move |frac: f32| {
            emit_scan(YtPrepareStage::ScanningFrames, frac.min(0.95));
        })),
    )
    .await?;
    let frames = merge_priority_and_scanned_frames(priority_takes, scanned_frames);

    if download_cfg.delete_video_after_scan {
        let _ = session.delete_video_files()?;
    }
    emit_progress(YtPrepareStage::ScanningFrames, 1.0);

    Ok(YtPreparedSession {
        session,
        metadata,
        transcript,
        frames,
    })
}

fn select_single_caption_language(available: &[String], preferred: &[String]) -> Option<String> {
    let valid: Vec<&str> = available
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|lang| {
            !lang.is_empty()
                && !lang.starts_with('-')
                && lang
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .collect();
    if valid.is_empty() {
        return None;
    }

    for pref in preferred {
        let pref_trimmed = pref.trim();
        if pref_trimmed.is_empty() {
            continue;
        }
        if let Some(&exact) = valid
            .iter()
            .find(|&&lang| lang.eq_ignore_ascii_case(pref_trimmed))
        {
            return Some(exact.to_string());
        }
        let pref_lower = pref_trimmed.to_ascii_lowercase();
        if let Some(&prefixed) = valid.iter().find(|&&lang| {
            let lower = lang.to_ascii_lowercase();
            lower.starts_with(&format!("{pref_lower}-"))
                || lower.starts_with(&format!("{pref_lower}_"))
        }) {
            return Some(prefixed.to_string());
        }
    }

    Some(valid[0].to_string())
}

fn find_downloaded_video_file(media_dir: &Path) -> Result<PathBuf, AppError> {
    let entries = fs::read_dir(media_dir).map_err(|err| {
        AppError::ErrYtUnavailable(format!("Failed reading downloaded media directory: {err}"))
    })?;

    let mut candidates: Vec<(u8, PathBuf)> = Vec::new();
    for entry_res in entries {
        let entry = entry_res.map_err(|err| {
            AppError::ErrYtUnavailable(format!("Failed inspecting downloaded media entry: {err}"))
        })?;
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() == 0 {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(
            ext.as_str(),
            "vtt" | "srt" | "part" | "ytdl" | "json" | "txt" | "jpg" | "webp" | "png"
        ) {
            continue;
        }
        let priority = match ext.as_str() {
            "mp4" => 0,
            "mkv" => 1,
            "webm" => 2,
            "mov" | "m4v" | "avi" => 3,
            _ => 4,
        };
        candidates.push((priority, path));
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidates
        .into_iter()
        .next()
        .map(|(_, path)| path)
        .ok_or_else(|| {
            AppError::ErrYtUnavailable(
                "yt-dlp completed without producing a playable video file".to_string(),
            )
        })
}

/// Shared backend services required by `M4-AI-01` local ONNX frame scoring and user face
/// preparation (`FR-YT-03`, `FR-YT-06`).
pub struct YtAiContext<'a, F: OrtSessionFactory> {
    pub config_store: &'a ConfigStore,
    pub model_manager: &'a ModelManager,
    pub ort_runtime: &'a OrtRuntimeCore<F>,
}

/// Scores and ranks candidate frames extracted by `M4-BE-02` using local Laplacian sharpness,
/// exposure/contrast balance, and optional `YuNet` ONNX face detection, immediately releasing
/// `YuNet` from VRAM afterward (`FR-YT-03`).
pub fn score_session_frames<F>(
    ctx: &YtAiContext<'_, F>,
    frames: &[YtExtractedFrame],
    config: &YtFrameScoringConfig,
    cancel: &CancellationToken,
    on_progress: Option<&(dyn Fn(f32) + Send + Sync)>,
) -> Result<YtFrameScoringResult, AppError>
where
    F: OrtSessionFactory,
    F::Session: YuNetFaceSession,
{
    let started = Instant::now();
    let result = score_and_rank_frames(
        frames,
        config,
        ctx.config_store,
        ctx.model_manager,
        ctx.ort_runtime,
        cancel,
        on_progress,
    )?;
    log_backend(
        LogLevel::Info,
        "features::thumbnail::service",
        Some("/thumbnail"),
        &format!(
            "score_session_frames evaluated={} kept={} filtered={} yunet_used={} warnings={} scoring_ms={}",
            result.total_evaluated,
            result.candidates.len(),
            result.filtered_transition_count,
            result.yunet_used,
            result.warnings.len(),
            started.elapsed().as_millis()
        ),
    );
    Ok(result)
}

/// Prepares an optional user-uploaded face photo (`JPEG`/`PNG`/`WebP`) via local `BiRefNet-lite`
/// cutout (or feathered oval fallback) and conditional `RealPLKSR`/`realesr-general-x4v3` upscale
/// (`FR-YT-06`).
pub fn prepare_user_face_cutout<F>(
    ctx: &YtAiContext<'_, F>,
    face_path: &Path,
    target_aspect: YtCanvasAspect,
    cancel: &CancellationToken,
) -> Result<PreparedUserFace, AppError>
where
    F: OrtSessionFactory,
    F::Session: ThumbnailFaceOrtSession,
{
    let started = Instant::now();
    let prepared = prepare_user_face(
        face_path,
        target_aspect,
        ctx.config_store,
        ctx.model_manager,
        ctx.ort_runtime,
        cancel,
    )?;
    log_backend(
        LogLevel::Info,
        "features::thumbnail::service",
        Some("/thumbnail"),
        &format!(
            "prepare_user_face_cutout src={}x{} out={}x{} oval_fallback={} upscaled_onnx={} warnings={} prepare_ms={}",
            prepared.metadata.source_width,
            prepared.metadata.source_height,
            prepared.metadata.cutout_width,
            prepared.metadata.cutout_height,
            prepared.metadata.used_oval_fallback,
            prepared.metadata.upscaled_via_onnx,
            prepared.warnings.len(),
            started.elapsed().as_millis()
        ),
    );
    Ok(prepared)
}

/// Harmonizes a prepared user face cutout against a target video frame using deterministic
/// `0 GB` VRAM Rust CIELAB color/exposure matching, directional rim-light, and edge-decontaminated
/// alpha blending, returning both the standalone harmonized RGBA layer and composited canvas (`FR-YT-06`).
pub fn harmonize_user_face_for_frame(
    prepared: &PreparedUserFace,
    frame_path: &Path,
    aspect: YtCanvasAspect,
    placement: YtFacePlacement,
    config: &YtFaceHarmonizationConfig,
) -> Result<HarmonizedFaceOutput, AppError> {
    let started = Instant::now();
    let bg_dynamic = open_validated_reader(frame_path)?.decode().map_err(|err| {
        AppError::ErrImageDecode(format!(
            "Failed to decode target frame '{}': {err}",
            frame_path.display()
        ))
    })?;
    let bg_rgb = bg_dynamic.to_rgb8();
    let harmonized_rgba = harmonize_face_rgba(&prepared.cutout_rgba, &bg_rgb, placement, config)?;
    let (composited_rgb, blend_rect) = composite_harmonized_face_rgb(
        &bg_rgb,
        &harmonized_rgba,
        aspect,
        placement,
        config.height_fraction,
    )?;
    log_backend(
        LogLevel::Info,
        "features::thumbnail::service",
        Some("/thumbnail"),
        &format!(
            "harmonize_user_face_for_frame canvas={}x{} rect={}x{}@{},{} harmonize_ms={}",
            composited_rgb.width(),
            composited_rgb.height(),
            blend_rect.width,
            blend_rect.height,
            blend_rect.x,
            blend_rect.y,
            started.elapsed().as_millis()
        ),
    );
    Ok(HarmonizedFaceOutput {
        harmonized_rgba,
        composited_rgb,
        blend_rect,
        warnings: prepared.warnings.clone(),
    })
}

/// Returns `true` when `session_id` is a safe single path segment (alphanumeric, `-`, `_`).
pub fn is_safe_session_id(session_id: &str) -> bool {
    let trimmed = session_id.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 128
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Default cap on retained in-memory thumbnail session metadata entries (FIFO eviction).
pub const DEFAULT_YT_SESSION_CAPACITY: usize = 16;

/// Subdirectory under `$APPCACHE` storing rendered thumbnail variant previews for `result` & `Edit`.
pub const YT_RENDERED_PREVIEWS_SUBDIR: &str = "yt_previews";

/// Active staged video session (local file or Step 1 YouTube preview) held in [`YtSessionStore`]
/// until consumed by `JobKind::YtAnalyze`, explicitly discarded, or dropped on app shutdown.
#[derive(Debug)]
pub struct StagedLocalVideoEntry {
    pub session: YtSessionTempDir,
    pub staged_video_path: PathBuf,
    pub source_url: Option<String>,
    pub metadata: YtMetadata,
    pub duration_sec: f64,
    pub width: u32,
    pub height: u32,
    pub codec: String,
    pub takes: Vec<TimelineTake>,
}

/// Snapshot metadata returned from [`YtSessionStore`] when validating timeline take capture.
#[derive(Debug, Clone)]
pub struct StagedSessionSnapshot {
    pub staged_video_path: PathBuf,
    pub frames_dir: PathBuf,
    pub duration_sec: f64,
    pub take_count: usize,
}

struct YtSessionStoreInner {
    capacity: usize,
    order: VecDeque<String>,
    sessions: HashMap<String, YtSessionContext>,
    staged_order: VecDeque<String>,
    staged: HashMap<String, StagedLocalVideoEntry>,
    preview_seq: u64,
    active_preview_cancel: Option<(u64, CancellationToken)>,
}

/// Bounded in-memory registry of active `/thumbnail` session metadata & blueprints (zero temp
/// videos retained post-generation) plus RAII-guarded staged video sessions for Step 1.
#[derive(Clone)]
pub struct YtSessionStore {
    inner: Arc<Mutex<YtSessionStoreInner>>,
}

impl Default for YtSessionStore {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_YT_SESSION_CAPACITY)
    }
}

impl YtSessionStore {
    /// Creates a bounded session store retaining at most `capacity` recent sessions.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(YtSessionStoreInner {
                capacity: capacity.max(1),
                order: VecDeque::new(),
                sessions: HashMap::new(),
                staged_order: VecDeque::new(),
                staged: HashMap::new(),
                preview_seq: 0,
                active_preview_cancel: None,
            })),
        }
    }

    /// Starts a new cancellable Step 1 preview download, cancelling any prior in-flight download.
    pub fn begin_preview_download(&self) -> (u64, CancellationToken) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((_, prev_token)) = guard.active_preview_cancel.take() {
            prev_token.cancel();
        }
        guard.preview_seq = guard.preview_seq.saturating_add(1);
        let seq = guard.preview_seq;
        let token = CancellationToken::new();
        guard.active_preview_cancel = Some((seq, token.clone()));
        (seq, token)
    }

    /// Cancels any active Step 1 YouTube preview download, returning `true` if one was active.
    pub fn cancel_preview_download(&self) -> bool {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((_, token)) = guard.active_preview_cancel.take() {
            token.cancel();
            true
        } else {
            false
        }
    }

    /// Clears the active preview download token if it still matches `seq`.
    pub fn finish_preview_download(&self, seq: u64) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard
            .active_preview_cancel
            .as_ref()
            .is_some_and(|(active_seq, _)| *active_seq == seq)
        {
            guard.active_preview_cancel = None;
        }
    }

    /// Registers an active Step 1 staged video session, evicting the oldest FIFO beyond 4 entries.
    pub fn insert_staged(&self, entry: StagedLocalVideoEntry) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let id = entry.session.session_id().to_string();
        if guard.staged.contains_key(&id) {
            guard.staged_order.retain(|existing| existing != &id);
        } else {
            while guard.staged.len() >= 4 {
                if let Some(oldest_key) = guard.staged_order.pop_front() {
                    // Dropping the removed StagedLocalVideoEntry triggers YtSessionTempDir::drop cleanup.
                    guard.staged.remove(&oldest_key);
                } else {
                    break;
                }
            }
        }
        guard.staged_order.push_back(id.clone());
        guard.staged.insert(id, entry);
    }

    /// Returns a lightweight snapshot of a staged local video session for take capture.
    pub fn get_staged_snapshot(&self, session_id: &str) -> Option<StagedSessionSnapshot> {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .staged
            .get(session_id.trim())
            .map(|entry| StagedSessionSnapshot {
                staged_video_path: entry.staged_video_path.clone(),
                frames_dir: entry.session.frames_dir(),
                duration_sec: entry.duration_sec,
                take_count: entry.takes.len(),
            })
    }

    /// Atomically appends a captured take while enforcing the `YT_MAX_MANUAL_TAKES` cap.
    pub fn add_staged_take(
        &self,
        session_id: &str,
        take: TimelineTake,
    ) -> Result<TimelineTake, AppError> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry = guard.staged.get_mut(session_id.trim()).ok_or_else(|| {
            AppError::ErrValidation(format!(
                "Staged video session '{session_id}' was not found or has expired"
            ))
        })?;
        if entry.takes.len() >= YT_MAX_MANUAL_TAKES {
            return Err(AppError::ErrValidation(format!(
                "Maximum {YT_MAX_MANUAL_TAKES} timeline takes reached"
            )));
        }
        entry.takes.push(take.clone());
        Ok(take)
    }

    /// Removes a captured timeline take from a staged session and returns its preview path.
    pub fn remove_staged_take(&self, session_id: &str, take_id: &str) -> Option<String> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry = guard.staged.get_mut(session_id.trim())?;
        let pos = entry.takes.iter().position(|t| t.take_id == take_id)?;
        Some(entry.takes.remove(pos).preview_path)
    }

    /// Moves ownership of a staged session (and its RAII [`YtSessionTempDir`]) out of the store
    /// into `JobKind::YtAnalyze` so completion/cancel/error/drop deletes all temp artifacts.
    pub fn take_staged(&self, session_id: &str) -> Option<StagedLocalVideoEntry> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let trimmed = session_id.trim();
        guard.staged_order.retain(|existing| existing != trimmed);
        guard.staged.remove(trimmed)
    }

    /// Inserts or updates a lightweight [`YtSessionContext`], evicting the oldest entry if full.
    pub fn insert_context(
        &self,
        session_id: impl Into<String>,
        metadata: YtMetadata,
        context_snippet: String,
        language: YtVlmLanguage,
        has_custom_face: bool,
    ) {
        self.insert_full(YtSessionContext {
            session_id: session_id.into(),
            metadata,
            context_snippet,
            language,
            has_custom_face,
            blueprints: Vec::new(),
        });
    }

    /// Inserts a complete [`YtSessionContext`] including generated blueprints.
    pub fn insert_full(&self, ctx: YtSessionContext) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let id = ctx.session_id.clone();
        if guard.sessions.contains_key(&id) {
            guard.order.retain(|existing| existing != &id);
        } else {
            while guard.sessions.len() >= guard.capacity {
                if let Some(evicted) = guard.order.pop_front() {
                    guard.sessions.remove(&evicted);
                } else {
                    break;
                }
            }
        }
        guard.order.push_back(id.clone());
        guard.sessions.insert(id, ctx);
    }

    /// Looks up a stored session context by `session_id`.
    pub fn get(&self, session_id: &str) -> Option<YtSessionContext> {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.sessions.get(session_id.trim()).cloned()
    }
}

/// Validates a local video file (`.mp4`, `.mkv`, `.webm`, `.mov`), copies it read-only into an
/// isolated `$APPCACHE/yt_sessions/<uuid>/media/` session (never modifying or deleting the user's
/// original file), probes its metadata via LGPL `ffmpeg`, and registers the RAII session in `store`.
pub async fn prepare_local_video(
    runner: &dyn YtSidecarRunner,
    disk_checker: &dyn DiskSpaceChecker,
    cache_root: &Path,
    store: &YtSessionStore,
    source_path: &Path,
    cancel: &CancellationToken,
) -> Result<LocalVideoSession, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    let raw_str = source_path.to_string_lossy();
    if raw_str.trim().is_empty() || raw_str.contains('\0') {
        return Err(AppError::ErrValidation(
            "Local video file path must not be empty".to_string(),
        ));
    }
    if !is_supported_local_video_extension(source_path) {
        return Err(AppError::ErrValidation(
            "Unsupported local video format. Use MP4, MKV, WebM, or MOV.".to_string(),
        ));
    }

    let meta = fs::symlink_metadata(source_path).map_err(|err| {
        AppError::ErrValidation(format!("Local video file could not be read: {err}"))
    })?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() == 0 {
        return Err(AppError::ErrValidation(
            "Local video path must point to a non-empty regular video file".to_string(),
        ));
    }

    let required_bytes = meta.len().saturating_add(64 * 1024 * 1024);
    check_disk_space(disk_checker, cache_root, required_bytes)?;

    // RAII guard: any probe/copy failure deletes the isolated UUID temp folder automatically.
    let session = YtSessionTempDir::create(cache_root)?;
    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_else(|| "mp4".to_string());
    let staged_video_path = session.media_dir().join(format!("local_source.{ext}"));
    let src_owned = source_path.to_path_buf();
    let dst_owned = staged_video_path.clone();

    tokio::task::spawn_blocking(move || fs::copy(&src_owned, &dst_owned))
        .await
        .map_err(|err| AppError::ErrOutputNotWritable(format!("Video staging task failed: {err}")))?
        .map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed staging local video into isolated session cache: {err}"
            ))
        })?;

    let probe = probe_video_file(runner, &staged_video_path, cancel.clone()).await?;
    let file_name = source_path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| format!("video.{ext}"));
    let title = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Local Video")
        .to_string();

    let session_id = session.session_id().to_string();
    let staged_str = staged_video_path.to_string_lossy().into_owned();
    let metadata = YtMetadata {
        id: format!("local-{session_id}"),
        title,
        description: String::new(),
        duration_sec: probe.duration_sec.round().max(0.0) as u64,
        chapters: Vec::new(),
        captions_available: false,
        caption_languages: Vec::new(),
        thumbnails: Vec::new(),
    };

    store.insert_staged(StagedLocalVideoEntry {
        session,
        staged_video_path,
        source_url: None,
        metadata,
        duration_sec: probe.duration_sec,
        width: probe.width,
        height: probe.height,
        codec: probe.codec.clone(),
        takes: Vec::new(),
    });

    Ok(LocalVideoSession {
        session_id,
        staged_video_path: staged_str,
        duration_sec: probe.duration_sec,
        width: probe.width,
        height: probe.height,
        codec: probe.codec,
        file_name,
    })
}

/// Downloads a controlled `<= 720p` YouTube video-only stream (captions strictly decoupled so
/// `HTTP 429` never aborts preview download) into `$APPCACHE/yt_sessions/<uuid>/media/`, probes
/// it via bundled LGPL `ffmpeg`, and registers the RAII-guarded staged session in `store`.
pub async fn prepare_youtube_video_preview(
    runner: &dyn YtSidecarRunner,
    disk_checker: &dyn DiskSpaceChecker,
    cache_root: &Path,
    store: &YtSessionStore,
    raw_url: &str,
    cancel: &CancellationToken,
    on_progress: Option<Arc<dyn Fn(f32) + Send + Sync>>,
) -> Result<LocalVideoSession, AppError> {
    let validated = validate_youtube_url(raw_url)?;
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let download_cfg = YtVideoDownloadConfig::default();
    let required_bytes = download_cfg
        .max_filesize_mb
        .clamp(32, MAX_DOWNLOAD_FILESIZE_MB)
        .saturating_mul(1024 * 1024);
    check_disk_space(disk_checker, cache_root, required_bytes)?;

    let metadata = fetch_metadata(runner, &validated.normalized_url).await?;
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    // RAII guard: any download/probe failure or cancel deletes the UUID dir automatically.
    let session = YtSessionTempDir::create(cache_root)?;
    let media_dir = session.media_dir();

    if let Some(cb) = &on_progress {
        cb(0.0);
    }

    let segments = compute_long_video_segments(metadata.duration_sec, &metadata.chapters);
    let ffmpeg_dir = runner.ffmpeg_binary_dir();
    let dl_args = build_download_args(
        &validated.normalized_url,
        &media_dir,
        &segments,
        download_cfg.max_height,
        download_cfg.max_filesize_mb,
        ffmpeg_dir.as_deref(),
    );

    let dl_progress_cb = on_progress.clone();
    let dl_out = runner
        .run_sidecar(
            SidecarKind::YtDlp,
            &dl_args,
            SidecarRunOptions {
                timeout: Duration::from_secs(DOWNLOAD_TIMEOUT_SECS),
                cancel: cancel.clone(),
                on_line: dl_progress_cb.map(|cb| {
                    Arc::new(move |line: &str| {
                        if let Some(frac) = parse_ytdlp_progress_line(line) {
                            cb(frac.clamp(0.0, 0.95));
                        }
                    }) as Arc<dyn Fn(&str) + Send + Sync>
                }),
            },
        )
        .await?;

    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    if dl_out.exit_code != 0 {
        return Err(map_ytdlp_stderr_to_error(&dl_out.stderr));
    }

    let staged_video_path = find_downloaded_video_file(&media_dir)?;
    let (duration_sec, width, height, codec) =
        match probe_video_file(runner, &staged_video_path, cancel.clone()).await {
            Ok(probe) => (
                if probe.duration_sec > 0.0 {
                    probe.duration_sec
                } else {
                    metadata.duration_sec as f64
                },
                probe.width,
                probe.height,
                probe.codec,
            ),
            Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
            Err(_) => (metadata.duration_sec as f64, 1280, 720, "mp4".to_string()),
        };

    if let Some(cb) = &on_progress {
        cb(1.0);
    }

    let session_id = session.session_id().to_string();
    let staged_str = staged_video_path.to_string_lossy().into_owned();
    let file_name = metadata.title.clone();

    store.insert_staged(StagedLocalVideoEntry {
        session,
        staged_video_path,
        source_url: Some(validated.normalized_url),
        metadata,
        duration_sec,
        width,
        height,
        codec: codec.clone(),
        takes: Vec::new(),
    });

    Ok(LocalVideoSession {
        session_id,
        staged_video_path: staged_str,
        duration_sec,
        width,
        height,
        codec,
        file_name,
    })
}

/// Captures a timeline frame preview ("take") inside a staged Step 1 session via LGPL `ffmpeg`,
/// enforcing the backend `YT_MAX_MANUAL_TAKES` (`6`) limit.
pub async fn capture_timeline_take(
    runner: &dyn YtSidecarRunner,
    store: &YtSessionStore,
    session_id: &str,
    timestamp_sec: f64,
    cancel: &CancellationToken,
) -> Result<TimelineTake, AppError> {
    if !is_safe_session_id(session_id) {
        return Err(AppError::ErrValidation(
            "session_id contains invalid path characters".to_string(),
        ));
    }
    if !timestamp_sec.is_finite() || timestamp_sec < 0.0 {
        return Err(AppError::ErrValidation(
            "Timeline take timestamp must be a finite non-negative number".to_string(),
        ));
    }

    let snapshot = store.get_staged_snapshot(session_id).ok_or_else(|| {
        AppError::ErrValidation(format!(
            "Staged video session '{session_id}' was not found or has expired"
        ))
    })?;
    if snapshot.take_count >= YT_MAX_MANUAL_TAKES {
        return Err(AppError::ErrValidation(format!(
            "Maximum {YT_MAX_MANUAL_TAKES} timeline takes reached"
        )));
    }

    let clamped_ts = if snapshot.duration_sec > 0.0 {
        timestamp_sec.min((snapshot.duration_sec - 0.05).max(0.0))
    } else {
        timestamp_sec
    };
    let take_id = Uuid::new_v4().simple().to_string();
    let preview_path = snapshot.frames_dir.join(format!("take_{take_id}.jpg"));

    let _extracted = extract_single_frame_at_timestamp(
        runner,
        &snapshot.staged_video_path,
        &preview_path,
        clamped_ts,
        snapshot.take_count,
        cancel.clone(),
    )
    .await?;

    let take = TimelineTake {
        take_id,
        timestamp_sec: clamped_ts,
        preview_path: preview_path.to_string_lossy().into_owned(),
    };

    match store.add_staged_take(session_id, take) {
        Ok(stored) => Ok(stored),
        Err(err) => {
            let _ = fs::remove_file(&preview_path);
            Err(err)
        }
    }
}

/// Removes a captured timeline take from a staged session and deletes its preview JPEG.
pub fn remove_timeline_take(
    store: &YtSessionStore,
    session_id: &str,
    take_id: &str,
) -> Result<bool, AppError> {
    if !is_safe_session_id(session_id) || !is_safe_session_id(take_id) {
        return Err(AppError::ErrValidation(
            "Invalid session_id or take_id".to_string(),
        ));
    }
    if let Some(preview_path) = store.remove_staged_take(session_id, take_id) {
        let _ = fs::remove_file(preview_path);
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Immediately discards a staged Step 1 session and deletes `$APPCACHE/yt_sessions/<uuid>/`.
pub fn discard_staged_session(store: &YtSessionStore, session_id: &str) -> Result<u64, AppError> {
    if !is_safe_session_id(session_id) {
        return Err(AppError::ErrValidation(
            "session_id contains invalid path characters".to_string(),
        ));
    }
    if let Some(entry) = store.take_staged(session_id) {
        entry.session.cleanup()
    } else {
        Ok(0)
    }
}

/// Prepares a staged local video entry for `process 4`, extracting/reusing priority manual
/// timeline takes (`1..=6`), scanning automatic frames, and deleting the cached video file
/// immediately after scanning (while RAII `Drop` cleans up the entire session dir).
pub async fn prepare_local_video_session(
    runner: &dyn YtSidecarRunner,
    staged: StagedLocalVideoEntry,
    manual_take_timestamps: &[f64],
    scan_cfg: &YtFrameScanConfig,
    cancel: CancellationToken,
    on_progress: Option<YtPrepareProgressCallback>,
) -> Result<YtPreparedSession, AppError> {
    let StagedLocalVideoEntry {
        session,
        staged_video_path,
        source_url,
        metadata,
        duration_sec,
        takes,
        ..
    } = staged;

    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let valid_ts = validate_manual_take_timestamps(manual_take_timestamps)?;
    let media_dir = session.media_dir();
    let frames_dir = session.frames_dir();

    let emit = |stage: YtPrepareStage, stage_progress: f32, overall: f32| {
        if let Some(cb) = &on_progress {
            cb(YtPrepareProgress {
                stage,
                progress: overall.clamp(0.0, 1.0),
                stage_progress: stage_progress.clamp(0.0, 1.0),
            });
        }
    };

    emit(YtPrepareStage::StagingVideo, 1.0, 0.25);

    // For staged YouTube previews, fetch captions separately (best-effort, non-fatal on HTTP 429).
    let transcript = if let Some(ref normalized_url) = source_url {
        emit(YtPrepareStage::ExtractingContext, 0.0, 0.30);
        let preferred_langs = YtVideoDownloadConfig::default().preferred_languages;
        if metadata.captions_available
            && let Some(sub_lang) =
                select_single_caption_language(&metadata.caption_languages, &preferred_langs)
        {
            let cap_args = build_caption_args(normalized_url, &media_dir, &sub_lang);
            match runner
                .run_sidecar(
                    SidecarKind::YtDlp,
                    &cap_args,
                    SidecarRunOptions {
                        timeout: Duration::from_secs(CAPTION_TIMEOUT_SECS),
                        cancel: cancel.clone(),
                        on_line: None,
                    },
                )
                .await
            {
                Ok(out) if out.exit_code == 0 => {}
                Ok(out) => {
                    let mapped = map_ytdlp_stderr_to_error(&out.stderr);
                    log_backend(
                        LogLevel::Warn,
                        "features::thumbnail::service",
                        Some("/thumbnail"),
                        &format!(
                            "Caption fetch for staged session lang='{sub_lang}' failed (exit={}); continuing without transcript: {mapped}",
                            out.exit_code
                        ),
                    );
                }
                Err(AppError::ErrCancelled) => return Err(AppError::ErrCancelled),
                Err(err) => {
                    log_backend(
                        LogLevel::Warn,
                        "features::thumbnail::service",
                        Some("/thumbnail"),
                        &format!(
                            "Caption fetch for staged session lang='{sub_lang}' errored; continuing without transcript: {err}"
                        ),
                    );
                }
            }
            if cancel.is_cancelled() {
                return Err(AppError::ErrCancelled);
            }
        }
        let media_dir_for_captions = media_dir.clone();
        let extracted = tokio::task::spawn_blocking(move || {
            extract_best_transcript_from_dir(&media_dir_for_captions, &preferred_langs)
        })
        .await
        .map_err(|err| {
            AppError::ErrYtUnavailable(format!("Caption extraction task failed: {err}"))
        })??;
        emit(YtPrepareStage::ExtractingContext, 1.0, 0.40);
        extracted
    } else {
        YtTranscript::empty()
    };

    emit(YtPrepareStage::ScanningFrames, 0.0, 0.40);

    // Reuse already-captured take JPEGs when timestamps match; extract any missing ones via ffmpeg.
    let mut priority_frames: Vec<YtExtractedFrame> = Vec::with_capacity(valid_ts.len());
    let mut missing_ts: Vec<f64> = Vec::new();
    for &ts in &valid_ts {
        if let Some(existing) = takes
            .iter()
            .find(|t| (t.timestamp_sec - ts).abs() < 0.05 && Path::new(&t.preview_path).is_file())
        {
            let p = PathBuf::from(&existing.preview_path);
            if let Ok((width, height)) = image::image_dimensions(&p) {
                priority_frames.push(YtExtractedFrame {
                    index: priority_frames.len(),
                    path: p,
                    timestamp_sec: existing.timestamp_sec,
                    width,
                    height,
                    is_manual_take: true,
                });
                continue;
            }
        }
        missing_ts.push(ts);
    }

    if !missing_ts.is_empty() {
        let extracted = extract_manual_take_frames(
            runner,
            &staged_video_path,
            &frames_dir,
            &missing_ts,
            duration_sec,
            &cancel,
        )
        .await?;
        priority_frames.extend(extracted);
    }

    let on_progress_scan = on_progress.clone();
    let scanned_frames = scan_video_frames(
        runner,
        &staged_video_path,
        &frames_dir,
        duration_sec.round().max(1.0) as u64,
        scan_cfg,
        cancel.clone(),
        Some(Arc::new(move |frac: f32| {
            if let Some(cb) = &on_progress_scan {
                let stage_p = frac.clamp(0.0, 0.95);
                cb(YtPrepareProgress {
                    stage: YtPrepareStage::ScanningFrames,
                    progress: 0.40 + stage_p * 0.60,
                    stage_progress: stage_p,
                });
            }
        })),
    )
    .await?;

    let frames = merge_priority_and_scanned_frames(priority_frames, scanned_frames);

    // Delete the cached local video copy immediately after frame extraction.
    let _ = session.delete_video_files()?;
    emit(YtPrepareStage::ScanningFrames, 1.0, 1.0);

    Ok(YtPreparedSession {
        session,
        metadata,
        transcript,
        frames,
    })
}

/// Generates 3–5 YouTube video title candidates for a tracked `/thumbnail` session (`FR-YT-07`).
pub async fn generate_video_titles_for_session<R: VlmProcessRunner>(
    store: &YtSessionStore,
    vlm: &VlmRuntimeCore<R>,
    session_id: &str,
    thumbnail_headline: &str,
    language: &str,
    cancel: &CancellationToken,
) -> Result<Vec<String>, AppError> {
    let trimmed_id = session_id.trim();
    if trimmed_id.is_empty() {
        return Err(AppError::ErrValidation(
            "session_id must not be empty".to_string(),
        ));
    }

    let ctx = store.get(trimmed_id).ok_or_else(|| {
        AppError::ErrValidation(format!(
            "Thumbnail session '{trimmed_id}' was not found or has expired"
        ))
    })?;

    let lang = if language.trim().is_empty() {
        ctx.language
    } else {
        YtVlmLanguage::parse(language)
    };

    if !vlm.is_available(None) {
        log_backend(
            LogLevel::Info,
            "features::thumbnail::service",
            Some("/thumbnail"),
            "No local VLM installed; returning deterministic heuristic video title suggestions",
        );
        return Ok(build_heuristic_video_titles(
            &ctx.metadata,
            thumbnail_headline,
            lang,
        ));
    }

    match generate_video_titles_with_vlm(
        vlm,
        &ctx.metadata.title,
        &ctx.context_snippet,
        thumbnail_headline,
        lang,
        None,
        cancel,
    )
    .await
    {
        Ok(titles) => Ok(titles),
        Err(AppError::ErrModelMissing(_)) => Ok(build_heuristic_video_titles(
            &ctx.metadata,
            thumbnail_headline,
            lang,
        )),
        Err(err) => Err(err),
    }
}

/// Runtime dependencies bundled for executing `JobKind::YtAnalyze` (full pipeline + `Edit With AI`).
pub struct YtJobDeps<S, F, R, D, G = LocalSdProcessRunner>
where
    S: YtSidecarRunner,
    F: OrtSessionFactory,
    R: VlmProcessRunner,
    D: DiskSpaceChecker,
    G: SdProcessRunner,
{
    pub cache_dir: PathBuf,
    pub sidecar_runner: Arc<S>,
    pub disk_checker: Arc<D>,
    pub config_store: ConfigStore,
    pub model_manager: ModelManager,
    pub ort_runtime: OrtRuntimeCore<F>,
    pub vlm_runtime: VlmRuntimeCore<R>,
    pub sd_runtime: Option<SdRuntimeCore<G>>,
    pub session_store: YtSessionStore,
}

struct TempPathGuard {
    path: PathBuf,
}

impl Drop for TempPathGuard {
    fn drop(&mut self) {
        if self.path.is_dir() {
            let _ = fs::remove_dir_all(&self.path);
        } else {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Executes a `JobKind::YtAnalyze` background job (either full video analysis + VLM/heuristic
/// planning + rendering, or `options.mode == "ai_edit"` refinement) on the shared job queue.
pub fn run_yt_analyze_job<S, F, R, D, G>(
    ctx: JobContext,
    payload: JobPayload,
    deps: YtJobDeps<S, F, R, D, G>,
) -> Result<JobResultMap, AppError>
where
    S: YtSidecarRunner + 'static,
    F: OrtSessionFactory + 'static,
    F::Session: YuNetFaceSession + ThumbnailFaceOrtSession,
    R: VlmProcessRunner + 'static,
    D: DiskSpaceChecker + 'static,
    G: SdProcessRunner + 'static,
{
    let mode = payload
        .options
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("analyze");

    let handle = tokio::runtime::Handle::try_current().map_err(|err| {
        AppError::ErrValidation(format!("Missing Tokio runtime for yt_analyze job: {err}"))
    })?;

    if mode == "ai_edit" {
        return handle.block_on(run_yt_ai_edit_async(ctx, payload, deps));
    }

    handle.block_on(run_yt_full_analyze_async(ctx, payload, deps))
}

fn ensure_clean_vram_before_sd<S, F, R, D, G>(
    deps: &YtJobDeps<S, F, R, D, G>,
) -> Result<(), AppError>
where
    S: YtSidecarRunner,
    F: OrtSessionFactory,
    R: VlmProcessRunner,
    D: DiskSpaceChecker,
    G: SdProcessRunner,
{
    if deps.vlm_runtime.active_sessions() > 0 {
        return Err(AppError::ErrGpuExecution(
            "Cannot start FLUX.2-klein-4B while a VLM session is still active".to_string(),
        ));
    }
    let unloaded = deps.ort_runtime.unload_all();
    let remaining = deps.ort_runtime.cached_session_count();
    if remaining > 0 {
        return Err(AppError::ErrGpuExecution(format!(
            "Cannot start FLUX.2-klein-4B while {remaining} active ONNX session(s) remain resident in VRAM"
        )));
    }
    if unloaded > 0 {
        log_backend(
            LogLevel::Info,
            "features::thumbnail::service",
            Some("/thumbnail"),
            &format!("Cleared {unloaded} cached ORT session(s) before FLUX.2-klein-4B render"),
        );
    }
    Ok(())
}

async fn run_yt_ai_edit_async<S, F, R, D, G>(
    ctx: JobContext,
    payload: JobPayload,
    deps: YtJobDeps<S, F, R, D, G>,
) -> Result<JobResultMap, AppError>
where
    S: YtSidecarRunner,
    F: OrtSessionFactory,
    F::Session: ThumbnailFaceOrtSession,
    R: VlmProcessRunner,
    D: DiskSpaceChecker,
    G: SdProcessRunner,
{
    let cancel = ctx.token();
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    ctx.report_progress(0.15, "ai_editing", None, 0, 1);

    let session_id = payload
        .options
        .get("session_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if !session_id.is_empty() && !is_safe_session_id(&session_id) {
        return Err(AppError::ErrValidation(
            "Edit With AI session_id contains invalid path characters".to_string(),
        ));
    }
    let instruction = payload
        .options
        .get("instruction")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let blueprint_val = payload.options.get("blueprint").cloned().ok_or_else(|| {
        AppError::ErrValidation("ai_edit mode requires a 'blueprint' object".to_string())
    })?;
    let blueprint: YtThumbnailBlueprint = serde_json::from_value(blueprint_val).map_err(|err| {
        AppError::ErrValidation(format!("Invalid 'blueprint' payload for ai_edit: {err}"))
    })?;

    let aspect_ratio = match payload.options.get("aspect_ratio").and_then(Value::as_str) {
        Some("9:16") => YtCanvasAspect::Portrait9x16,
        _ => YtCanvasAspect::Landscape16x9,
    };
    let preview_path = payload
        .options
        .get("preview_path")
        .and_then(Value::as_str)
        .map(PathBuf::from);
    let source_frame_path = payload
        .options
        .get("source_frame_path")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .or_else(|| preview_path.clone());
    let has_custom_face = payload
        .options
        .get("has_custom_face")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mask_png_base64 = payload
        .options
        .get("mask_png_base64")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mask_bounds = payload
        .options
        .get("mask_bounds")
        .and_then(Value::as_object)
        .and_then(|obj| {
            Some((
                obj.get("x")?.as_f64()?,
                obj.get("y")?.as_f64()?,
                obj.get("width")?.as_f64()?,
                obj.get("height")?.as_f64()?,
            ))
        });
    let has_mask = mask_png_base64.is_some();
    let generative_requested = payload
        .options
        .get("generative_mode")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || has_mask;
    let sd_model_id = payload
        .options
        .get("sd_model_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let vlm_model_id = payload
        .options
        .get("model_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let settings = deps.config_store.get().unwrap_or_default();
    let language = payload
        .options
        .get("language")
        .and_then(Value::as_str)
        .map(YtVlmLanguage::parse)
        .unwrap_or_else(|| match settings.locale {
            Locale::Id => YtVlmLanguage::Id,
            Locale::En => YtVlmLanguage::En,
        });

    let session_ctx = if session_id.is_empty() {
        None
    } else {
        deps.session_store.get(&session_id)
    };
    let context_snippet = session_ctx.as_ref().map(|s| s.context_snippet.as_str());
    let sd_available = generative_requested
        && deps
            .sd_runtime
            .as_ref()
            .is_some_and(|sd| sd.is_available(sd_model_id.as_deref()));

    let mut edit_res: YtAiEditResult = if deps.vlm_runtime.is_available(vlm_model_id.as_deref()) {
        edit_thumbnail_blueprint_with_ai(
            &deps.vlm_runtime,
            &YtAiEditRequest {
                session_id: session_id.clone(),
                blueprint,
                preview_path,
                instruction: instruction.clone(),
                aspect_ratio,
                language,
                has_custom_face,
                model_id: vlm_model_id,
            },
            context_snippet,
            &cancel,
        )
        .await?
    } else if sd_available {
        if !source_frame_path.as_ref().is_some_and(|p| p.is_file()) {
            return Err(AppError::ErrValidation(
                "Edit With AI generative mode requires a valid preview or source frame image"
                    .to_string(),
            ));
        }
        let (width, height) = aspect_ratio.dimensions();
        YtAiEditResult {
            blueprint,
            output_path: None,
            width,
            height,
            size_bytes: 0,
            model_id: sd_model_id
                .clone()
                .unwrap_or_else(|| "flux2-klein-4b".to_string()),
            used_cpu_fallback: false,
        }
    } else if has_mask {
        return Err(AppError::ErrModelMissing("flux2-klein-4b".to_string()));
    } else {
        return Err(AppError::ErrModelMissing("yt_context_vlm".to_string()));
    };

    ctx.report_progress(0.75, "rendering_variants", None, 0, 1);

    let mut used_generative_mode = false;
    let mut warnings: Vec<String> = Vec::new();
    let preview_dir =
        deps.cache_dir
            .join(YT_RENDERED_PREVIEWS_SUBDIR)
            .join(if session_id.is_empty() {
                Uuid::new_v4().to_string()
            } else {
                session_id.clone()
            });

    if let Some(frame_path) = source_frame_path.filter(|p| p.is_file()) {
        fs::create_dir_all(&preview_dir).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to create thumbnail preview dir '{}': {err}",
                preview_dir.display()
            ))
        })?;
        let out_path = preview_dir.join(format!("ai_edit_{}.jpg", Uuid::new_v4()));

        if generative_requested {
            if let Some(sd) = deps
                .sd_runtime
                .as_ref()
                .filter(|sd| sd.is_available(sd_model_id.as_deref()))
            {
                let (tw, th) = aspect_ratio.dimensions();
                if let Some(ref mask_b64) = mask_png_base64 {
                    // Fail fast on empty or corrupt mask before spawning stable-diffusion.cpp.
                    let _ = decode_mask_alpha_map(mask_b64, tw, th)?;
                }

                // Sequential <= 6 GB VRAM guard: VLM idle and all ORT sessions evicted.
                ensure_clean_vram_before_sd(&deps)?;

                let raw_temp_dir = deps.cache_dir.join(format!(".sd_edit_{}", Uuid::new_v4()));
                fs::create_dir_all(&raw_temp_dir).map_err(|err| {
                    AppError::ErrOutputNotWritable(format!(
                        "Failed creating temporary diffusion dir '{}': {err}",
                        raw_temp_dir.display()
                    ))
                })?;
                let _temp_guard = TempPathGuard {
                    path: raw_temp_dir.clone(),
                };
                let raw_gen_path = raw_temp_dir.join("ai_edit_raw.png");
                let video_title = session_ctx
                    .as_ref()
                    .map(|s| s.metadata.title.as_str())
                    .unwrap_or(&edit_res.blueprint.headline);
                let prompt = if mask_png_base64.is_some() {
                    let region_hint =
                        mask_bounds.map(|(x, y, w, h)| describe_mask_region(x, y, w, h, tw, th));
                    build_masked_generative_prompt(
                        &edit_res.blueprint,
                        video_title,
                        &instruction,
                        aspect_ratio,
                        region_hint.as_deref(),
                    )
                } else {
                    build_generative_prompt(
                        &edit_res.blueprint,
                        video_title,
                        &instruction,
                        aspect_ratio,
                    )
                };
                let gen_out = sd
                    .generate(
                        &SdGenerateRequest {
                            model_id: sd_model_id.clone(),
                            prompt,
                            negative_prompt: "text, letters, watermark, logo, blurry".to_string(),
                            reference_images: vec![frame_path.clone()],
                            target_width: tw,
                            target_height: th,
                            output_path: raw_gen_path,
                            seed: None,
                            timeout: Duration::from_secs(DEFAULT_SD_TIMEOUT_SECS),
                        },
                        &cancel,
                    )
                    .await?;
                let rendered = if let Some(ref mask_b64) = mask_png_base64 {
                    finalize_masked_generated_variant(
                        &frame_path,
                        &gen_out.output_path,
                        mask_b64,
                        &edit_res.blueprint,
                        aspect_ratio,
                        &out_path,
                        0,
                    )?
                } else {
                    finalize_generated_variant(
                        &gen_out.output_path,
                        &edit_res.blueprint,
                        aspect_ratio,
                        &out_path,
                        0,
                    )?
                };
                edit_res.output_path = Some(out_path.clone());
                edit_res.size_bytes = rendered.size_bytes;
                edit_res.model_id = gen_out.model_id;
                edit_res.used_cpu_fallback =
                    edit_res.used_cpu_fallback || gen_out.used_cpu_fallback;
                used_generative_mode = true;
            } else {
                warnings.push(WARNING_GENERATIVE_UNAVAILABLE_FALLBACK.to_string());
            }
        }

        if !used_generative_mode {
            let rendered = render_blueprint_variant(
                &frame_path,
                &edit_res.blueprint,
                aspect_ratio,
                None,
                &YtFaceHarmonizationConfig::default(),
                &out_path,
                0,
            )?;
            edit_res.output_path = Some(out_path);
            edit_res.size_bytes = rendered.size_bytes;
        }
    }

    let mut result_map = Map::new();
    result_map.insert(
        "blueprint".to_string(),
        serde_json::to_value(&edit_res.blueprint).unwrap_or(Value::Null),
    );
    if let Some(ref p) = edit_res.output_path {
        result_map.insert(
            "output_path".to_string(),
            Value::String(p.to_string_lossy().into_owned()),
        );
    }
    result_map.insert("width".to_string(), Value::from(edit_res.width));
    result_map.insert("height".to_string(), Value::from(edit_res.height));
    result_map.insert("size_bytes".to_string(), Value::from(edit_res.size_bytes));
    result_map.insert("model_id".to_string(), Value::String(edit_res.model_id));
    result_map.insert(
        "used_cpu_fallback".to_string(),
        Value::Bool(edit_res.used_cpu_fallback),
    );
    result_map.insert(
        "used_generative_mode".to_string(),
        Value::Bool(used_generative_mode),
    );
    result_map.insert(
        "warnings".to_string(),
        Value::Array(warnings.into_iter().map(Value::String).collect()),
    );

    Ok(Some(result_map))
}

async fn run_yt_full_analyze_async<S, F, R, D, G>(
    ctx: JobContext,
    payload: JobPayload,
    deps: YtJobDeps<S, F, R, D, G>,
) -> Result<JobResultMap, AppError>
where
    S: YtSidecarRunner,
    F: OrtSessionFactory,
    F::Session: YuNetFaceSession + ThumbnailFaceOrtSession,
    R: VlmProcessRunner,
    D: DiskSpaceChecker,
    G: SdProcessRunner,
{
    let cancel = ctx.token();
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let raw_session_id = payload
        .options
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let raw_local_video_path = payload
        .options
        .get("local_video_path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let manual_take_timestamps = parse_manual_takes_option(&payload.options)?;

    let is_local_video = raw_local_video_path.is_some()
        || raw_session_id
            .as_deref()
            .is_some_and(|id| deps.session_store.get_staged_snapshot(id).is_some());

    let raw_url = payload
        .options
        .get("url")
        .and_then(Value::as_str)
        .or_else(|| payload.inputs.first().map(String::as_str))
        .unwrap_or("")
        .trim()
        .to_string();
    if !is_local_video {
        let _validated = validate_youtube_url(&raw_url)?;
    }

    let face_path = payload
        .options
        .get("face_path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let custom_instructions = payload
        .options
        .get("instructions")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let output_count = payload
        .options
        .get("output_count")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(YT_MIN_BLUEPRINT_COUNT, YT_MAX_BLUEPRINT_COUNT))
        .unwrap_or(YT_DEFAULT_BLUEPRINT_COUNT);
    let generative_requested = payload
        .options
        .get("generative_mode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let sd_model_id = payload
        .options
        .get("sd_model_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let settings = deps.config_store.get().unwrap_or_default();
    let language = payload
        .options
        .get("language")
        .and_then(Value::as_str)
        .map(YtVlmLanguage::parse)
        .unwrap_or_else(|| match settings.locale {
            Locale::Id => YtVlmLanguage::Id,
            Locale::En => YtVlmLanguage::En,
        });

    let ctx_for_prepare = ctx.clone();
    let on_prepare: YtPrepareProgressCallback = Arc::new(move |progress: YtPrepareProgress| {
        let scaled = (progress.progress * 0.45).clamp(0.0, 0.45);
        ctx_for_prepare.report_progress(scaled, progress.stage.stage_key(), None, 0, output_count);
    });

    let prepared = if is_local_video {
        let staged_entry = if let Some(sid) = raw_session_id.as_deref()
            && let Some(existing) = deps.session_store.take_staged(sid)
        {
            existing
        } else if let Some(ref local_path) = raw_local_video_path {
            ctx.report_progress(0.05, "staging_video", None, 0, output_count);
            let staged = prepare_local_video(
                deps.sidecar_runner.as_ref(),
                deps.disk_checker.as_ref(),
                &deps.cache_dir,
                &deps.session_store,
                local_path,
                &cancel,
            )
            .await?;
            deps.session_store
                .take_staged(&staged.session_id)
                .ok_or_else(|| {
                    AppError::ErrOutputNotWritable(
                        "Staged local video session could not be retrieved".to_string(),
                    )
                })?
        } else {
            return Err(AppError::ErrValidation(
                "Staged local video session expired; please re-select your video file".to_string(),
            ));
        };

        prepare_local_video_session(
            deps.sidecar_runner.as_ref(),
            staged_entry,
            &manual_take_timestamps,
            &YtFrameScanConfig::default(),
            cancel.clone(),
            Some(on_prepare),
        )
        .await?
    } else {
        // Always delete temporary downloaded video immediately after LGPL ffmpeg frame scanning.
        let download_cfg = YtVideoDownloadConfig {
            delete_video_after_scan: true,
            ..YtVideoDownloadConfig::default()
        };

        prepare_video_session(
            deps.sidecar_runner.as_ref(),
            deps.disk_checker.as_ref(),
            &deps.cache_dir,
            &raw_url,
            YtPrepareOptions {
                download: download_cfg,
                manual_take_timestamps,
                cancel: cancel.clone(),
                on_progress: Some(on_prepare),
                ..YtPrepareOptions::default()
            },
        )
        .await?
    };

    let session_id = prepared.session_id().to_string();
    let mut warnings: Vec<String> = Vec::new();

    // Ensure downloaded raw video files are deleted before entering AI scoring/planning stages.
    if let Err(err) = prepared.session.delete_video_files() {
        log_backend(
            LogLevel::Warn,
            "features::thumbnail::service",
            Some("/thumbnail"),
            &format!("Early temp video deletion warning (will retry on session Drop): {err}"),
        );
    }

    // Stage 1: Local heuristic + YuNet ONNX frame scoring (immediately unloads YuNet).
    ctx.report_progress(0.48, "scoring_frames", None, 0, output_count);
    let ai_ctx = YtAiContext {
        config_store: &deps.config_store,
        model_manager: &deps.model_manager,
        ort_runtime: &deps.ort_runtime,
    };
    let scoring = score_session_frames(
        &ai_ctx,
        &prepared.frames,
        &YtFrameScoringConfig::default(),
        &cancel,
        None,
    )?;

    // Stage 2: Local llama.cpp VLM multi-output blueprint planning (or heuristic fallback when absent).
    ctx.report_progress(0.60, "analyzing_vlm", None, 0, output_count);
    let plan = plan_thumbnail_blueprints(
        &deps.vlm_runtime,
        &YtBlueprintPlanRequest {
            metadata: prepared.metadata.clone(),
            transcript: prepared.transcript.clone(),
            candidates: scoring.candidates.clone(),
            custom_instructions: custom_instructions.clone(),
            output_count,
            language,
            has_custom_face: face_path.is_some(),
            model_id: payload
                .options
                .get("model_id")
                .and_then(Value::as_str)
                .map(str::to_string),
        },
        &cancel,
    )
    .await?;
    warnings.extend(plan.warnings.clone());

    // Stage 3: Optional user face cutout + upscale (after VLM has unloaded).
    let prepared_face = if let Some(ref face) = face_path {
        ctx.report_progress(0.75, "harmonizing_face", None, 0, output_count);
        Some(prepare_user_face_cutout(
            &ai_ctx,
            face,
            YtCanvasAspect::Landscape16x9,
            &cancel,
        )?)
    } else {
        None
    };

    // Stage 4: Deterministic Rust CIELAB rendering OR optional P1 FLUX.2-klein-4B generative mode.
    let preview_dir = deps
        .cache_dir
        .join(YT_RENDERED_PREVIEWS_SUBDIR)
        .join(&session_id);
    fs::create_dir_all(&preview_dir).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to create rendered preview dir '{}': {err}",
            preview_dir.display()
        ))
    })?;

    let mut used_generative_mode = false;
    let active_sd = if generative_requested {
        match deps
            .sd_runtime
            .as_ref()
            .filter(|sd| sd.is_available(sd_model_id.as_deref()))
        {
            Some(sd) => {
                // Mandatory <= 6 GB VRAM sequential guard before entering generative loop.
                ensure_clean_vram_before_sd(&deps)?;
                used_generative_mode = true;
                Some(sd)
            }
            None => {
                log_backend(
                    LogLevel::Warn,
                    "features::thumbnail::service",
                    Some("/thumbnail"),
                    "Generative mode requested but FLUX.2-klein-4B / stable-diffusion.cpp is not installed; falling back to deterministic renderer",
                );
                warnings.push(WARNING_GENERATIVE_UNAVAILABLE_FALLBACK.to_string());
                None
            }
        }
    } else {
        None
    };

    let harmonization_cfg = YtFaceHarmonizationConfig::default();
    let mut rendered_items: Vec<YtRenderedVariant> = Vec::with_capacity(plan.concepts.len());
    for (idx, blueprint) in plan.concepts.iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }
        let frac = 0.80 + 0.19 * ((idx as f32) / (plan.concepts.len().max(1) as f32));
        ctx.report_progress(frac, "rendering_variants", None, idx, plan.concepts.len());

        let frame = scoring
            .candidates
            .get(blueprint.frame_index)
            .or_else(|| scoring.candidates.first())
            .ok_or_else(|| {
                AppError::ErrYtUnavailable(
                    "No candidate frames available for rendering".to_string(),
                )
            })?;
        let out_path = preview_dir.join(format!("variant_{:02}.jpg", idx + 1));

        let variant = if let Some(sd) = active_sd {
            // Re-verify sequential <= 6 GB VRAM envelope before each variant generation pass.
            ensure_clean_vram_before_sd(&deps)?;
            let sd_temp_dir = deps
                .cache_dir
                .join(format!(".sd_var_{}_{}", session_id, idx));
            fs::create_dir_all(&sd_temp_dir).map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed creating temporary diffusion dir '{}': {err}",
                    sd_temp_dir.display()
                ))
            })?;
            let _sd_temp_guard = TempPathGuard {
                path: sd_temp_dir.clone(),
            };

            let mut refs = vec![frame.path.clone()];
            if let (Some(face), Some(placement)) = (
                prepared_face.as_ref(),
                blueprint.face_placement.to_face_placement(),
            ) {
                match open_validated_reader(&frame.path)
                    .and_then(|r| {
                        r.decode()
                            .map_err(|e| AppError::ErrImageDecode(e.to_string()))
                    })
                    .and_then(|d| {
                        harmonize_face_rgba(
                            &face.cutout_rgba,
                            &d.to_rgb8(),
                            placement,
                            &harmonization_cfg,
                        )
                    }) {
                    Ok(harmonized) => {
                        let face_ref_path = sd_temp_dir.join("harmonized_face.png");
                        if let Err(err) = harmonized.save(&face_ref_path) {
                            log_backend(
                                LogLevel::Warn,
                                "features::thumbnail::service",
                                Some("/thumbnail"),
                                &format!("Failed writing harmonized face reference PNG: {err}"),
                            );
                        } else {
                            refs.push(face_ref_path);
                        }
                    }
                    Err(err) => {
                        log_backend(
                            LogLevel::Warn,
                            "features::thumbnail::service",
                            Some("/thumbnail"),
                            &format!("Skipping face reference image for FLUX variant {idx}: {err}"),
                        );
                    }
                }
            }

            let raw_gen_path = sd_temp_dir.join("generated_raw.png");
            let prompt = build_generative_prompt(
                blueprint,
                &prepared.metadata.title,
                &custom_instructions,
                YtCanvasAspect::Landscape16x9,
            );
            let gen_out = sd
                .generate(
                    &SdGenerateRequest {
                        model_id: sd_model_id.clone(),
                        prompt,
                        negative_prompt: "text, letters, watermark, logo, blurry".to_string(),
                        reference_images: refs,
                        target_width: 1280,
                        target_height: 720,
                        output_path: raw_gen_path,
                        seed: Some((idx as i64) + 1),
                        timeout: Duration::from_secs(DEFAULT_SD_TIMEOUT_SECS),
                    },
                    &cancel,
                )
                .await?;
            finalize_generated_variant(
                &gen_out.output_path,
                blueprint,
                YtCanvasAspect::Landscape16x9,
                &out_path,
                idx,
            )?
        } else {
            render_blueprint_variant(
                &frame.path,
                blueprint,
                YtCanvasAspect::Landscape16x9,
                prepared_face.as_ref(),
                &harmonization_cfg,
                &out_path,
                idx,
            )?
        };
        rendered_items.push(variant);
    }

    let transcript_source = prepared.transcript.source.as_str().to_string();
    let snippet = build_context_snippet(
        &prepared.metadata,
        &prepared.transcript,
        MAX_CONTEXT_SNIPPET_CHARS,
    );
    deps.session_store.insert_full(YtSessionContext {
        session_id: session_id.clone(),
        metadata: prepared.metadata.clone(),
        context_snippet: snippet,
        language,
        has_custom_face: face_path.is_some(),
        blueprints: plan.concepts.clone(),
    });

    // Drop/clean up temp video & extracted frames immediately now that variants are rendered.
    let _ = prepared.cleanup();

    let mut result_map = Map::new();
    result_map.insert("session_id".to_string(), Value::String(session_id));
    result_map.insert(
        "items".to_string(),
        serde_json::to_value(&rendered_items).unwrap_or(Value::Array(Vec::new())),
    );
    result_map.insert("used_vlm_fallback".to_string(), Value::Bool(!plan.used_vlm));
    result_map.insert(
        "used_generative_mode".to_string(),
        Value::Bool(used_generative_mode),
    );
    result_map.insert(
        "transcript_source".to_string(),
        Value::String(transcript_source),
    );
    result_map.insert(
        "warnings".to_string(),
        Value::Array(warnings.into_iter().map(Value::String).collect()),
    );
    Ok(Some(result_map))
}

/// Extracts and validates optional `options.manual_take_timestamps` (`Vec<f64>`, capped at `6`).
pub fn parse_manual_takes_option(options: &Map<String, Value>) -> Result<Vec<f64>, AppError> {
    let Some(raw_val) = options.get("manual_take_timestamps") else {
        return Ok(Vec::new());
    };
    let arr = raw_val.as_array().ok_or_else(|| {
        AppError::ErrValidation("manual_take_timestamps must be an array of numbers".to_string())
    })?;
    let mut parsed = Vec::with_capacity(arr.len());
    for entry in arr {
        let ts = entry.as_f64().ok_or_else(|| {
            AppError::ErrValidation(
                "Each manual_take_timestamps entry must be a finite number".to_string(),
            )
        })?;
        parsed.push(ts);
    }
    validate_manual_take_timestamps(&parsed)
}
