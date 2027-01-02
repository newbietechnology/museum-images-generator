use crate::model::provider::ExecutionProvider;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Default curated `YuNet` ONNX model ID for local frame face scoring (`FR-YT-03`).
pub const DEFAULT_YUNET_MODEL_ID: &str = "yunet-face-detection";

/// Minimum number of top candidate frames advanced to VLM / rendering (`FR-YT-03`).
pub const MIN_TOP_CANDIDATE_COUNT: usize = 8;

/// Default number of top candidate frames advanced to VLM / rendering (`FR-YT-03`).
pub const DEFAULT_TOP_CANDIDATE_COUNT: usize = 10;

/// Maximum number of top candidate frames advanced to VLM / rendering (`FR-YT-03`).
pub const MAX_TOP_CANDIDATE_COUNT: usize = 12;

/// Minimum recommended CIELAB / Reinhard color transfer blend strength (`FR-YT-06`).
pub const HARMONIZATION_MIN_STRENGTH: f32 = 0.45;

/// Default CIELAB / Reinhard color transfer blend strength preserving natural skin tones.
pub const HARMONIZATION_DEFAULT_STRENGTH: f32 = 0.55;

/// Maximum recommended CIELAB / Reinhard color transfer blend strength (`FR-YT-06`).
pub const HARMONIZATION_MAX_STRENGTH: f32 = 0.65;

/// Canonicalized YouTube URL parsed and validated by the backend URL validator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidatedYoutubeUrl {
    pub video_id: String,
    pub normalized_url: String,
    pub is_shorts: bool,
}

/// Chapter timestamp marker extracted from YouTube video metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YtChapter {
    pub title: String,
    pub start_time_sec: f64,
    pub end_time_sec: f64,
}

/// Supported official YouTube thumbnail quality tiers (`FR-YT-01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtThumbnailQuality {
    Maxres,
    Sd,
    Hq,
    Mq,
}

impl YtThumbnailQuality {
    /// Canonical quality order from highest to lowest resolution.
    pub const ALL_ORDERED: [Self; 4] = [Self::Maxres, Self::Sd, Self::Hq, Self::Mq];

    /// Parses a quality string (`maxres`, `sd`, `hq`, `mq`) case-insensitively.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "maxres" | "maxresdefault" => Some(Self::Maxres),
            "sd" | "sddefault" => Some(Self::Sd),
            "hq" | "hqdefault" => Some(Self::Hq),
            "mq" | "mqdefault" => Some(Self::Mq),
            _ => None,
        }
    }

    /// Returns the canonical lowercase identifier for filenames and IPC contracts.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Maxres => "maxres",
            Self::Sd => "sd",
            Self::Hq => "hq",
            Self::Mq => "mq",
        }
    }

    /// Returns the standard `i.ytimg.com` asset filename for this quality tier.
    pub fn ytimg_filename(self) -> &'static str {
        match self {
            Self::Maxres => "maxresdefault.jpg",
            Self::Sd => "sddefault.jpg",
            Self::Hq => "hqdefault.jpg",
            Self::Mq => "mqdefault.jpg",
        }
    }

    /// Returns the nominal pixel dimensions `(width, height)` for this quality tier.
    pub fn default_dimensions(self) -> (u32, u32) {
        match self {
            Self::Maxres => (1280, 720),
            Self::Sd => (640, 480),
            Self::Hq => (480, 360),
            Self::Mq => (320, 180),
        }
    }
}

/// Official YouTube thumbnail variant returned inside [`YtMetadata`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YtThumbnailVariant {
    pub quality: YtThumbnailQuality,
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Video metadata returned by `yt_fetch_metadata` (`FR-YT-01`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YtMetadata {
    pub id: String,
    pub title: String,
    pub description: String,
    pub duration_sec: u64,
    pub chapters: Vec<YtChapter>,
    pub captions_available: bool,
    pub caption_languages: Vec<String>,
    pub thumbnails: Vec<YtThumbnailVariant>,
}

/// Source of the extracted video transcript (`FR-YT-01`, `FR-YT-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtTranscriptSource {
    Captions,
    None,
}

impl YtTranscriptSource {
    /// Returns the canonical snake_case source tag emitted in job results.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Captions => "captions",
            Self::None => "none",
        }
    }
}

/// Single timestamped caption cue extracted from WebVTT or SRT subtitles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YtTranscriptCue {
    pub start_sec: f64,
    pub end_sec: f64,
    pub text: String,
}

/// Clean, bounded transcript extracted from downloaded YouTube captions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YtTranscript {
    pub language: Option<String>,
    pub source: YtTranscriptSource,
    pub cues: Vec<YtTranscriptCue>,
    pub full_text: String,
}

impl YtTranscript {
    /// Returns an empty transcript for videos without available captions.
    pub fn empty() -> Self {
        Self {
            language: None,
            source: YtTranscriptSource::None,
            cues: Vec::new(),
            full_text: String::new(),
        }
    }
}

/// Maximum manual timeline frame captures ("takes") allowed per Step 1 `Video Edit` session.
pub const YT_MAX_MANUAL_TAKES: usize = 6;

/// Supported local video file extensions for Step 1 `Video Edit` Drag & Drop / Browse.
pub const YT_LOCAL_VIDEO_EXTENSIONS: [&str; 4] = ["mp4", "mkv", "webm", "mov"];

/// Staged local video session returned by `yt_prepare_local_video` (`FR-YT-01`, `FR-YT-02`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalVideoSession {
    pub session_id: String,
    pub staged_video_path: String,
    pub duration_sec: f64,
    pub width: u32,
    pub height: u32,
    pub codec: String,
    pub file_name: String,
}

/// Manual frame capture ("take") created in Step 1 `Video Edit` (`1..=6` per session).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineTake {
    pub take_id: String,
    pub timestamp_sec: f64,
    pub preview_path: String,
}

/// Progress stages emitted during `M4-BE-02` / `M4-BE-03` media preparation (`job://progress` aligned).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtPrepareStage {
    StagingVideo,
    DownloadingVideo,
    ExtractingContext,
    ScanningFrames,
}

impl YtPrepareStage {
    /// Returns the PRD stage key matching `docs/prd/backend/ipc-commands-and-events.md`.
    pub fn stage_key(self) -> &'static str {
        match self {
            Self::StagingVideo => "staging_video",
            Self::DownloadingVideo => "downloading_video",
            Self::ExtractingContext => "extracting_context",
            Self::ScanningFrames => "scanning_frames",
        }
    }
}

/// Live progress update emitted while downloading media, extracting captions, and scanning frames.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct YtPrepareProgress {
    pub stage: YtPrepareStage,
    pub progress: f32,
    pub stage_progress: f32,
}

/// Candidate video frame extracted by LGPL `ffmpeg` into the isolated UUID temp session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YtExtractedFrame {
    pub index: usize,
    pub path: PathBuf,
    pub timestamp_sec: f64,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub is_manual_take: bool,
}

/// Configuration for controlled `<= 720p` video & captions download (`FR-YT-02`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YtVideoDownloadConfig {
    pub max_height: u32,
    pub max_filesize_mb: u64,
    pub delete_video_after_scan: bool,
    pub preferred_languages: Vec<String>,
}

impl Default for YtVideoDownloadConfig {
    fn default() -> Self {
        Self {
            max_height: 720,
            max_filesize_mb: 512,
            delete_video_after_scan: true,
            preferred_languages: vec!["id".to_string(), "en".to_string()],
        }
    }
}

/// Configuration for LGPL `ffmpeg` scene-change + interval candidate frame scanning.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct YtFrameScanConfig {
    pub target_min_frames: usize,
    pub target_max_frames: usize,
    pub scene_threshold: f32,
    pub min_scene_gap_sec: f64,
    pub max_frame_width: u32,
}

impl Default for YtFrameScanConfig {
    fn default() -> Self {
        Self {
            target_min_frames: 20,
            target_max_frames: 40,
            scene_threshold: 0.30,
            min_scene_gap_sec: 1.0,
            max_frame_width: 1280,
        }
    }
}

/// Concrete adaptive sampling parameters fed into the LGPL `ffmpeg` filtergraph.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct YtFrameScanPlan {
    pub interval_sec: f64,
    pub max_frames: usize,
    pub scene_threshold: f32,
    pub min_scene_gap_sec: f64,
    pub max_frame_width: u32,
}

/// Five facial landmarks predicted by `YuNet` (`right_eye`, `left_eye`, `nose`,
/// `right_mouth`, `left_mouth`) in source frame pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct YtFaceLandmarks {
    pub right_eye: [f32; 2],
    pub left_eye: [f32; 2],
    pub nose: [f32; 2],
    pub right_mouth: [f32; 2],
    pub left_mouth: [f32; 2],
}

/// Single detected face bounding box and landmarks in source frame coordinates (`FR-YT-03`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct YtFaceBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub confidence: f32,
    pub landmarks: YtFaceLandmarks,
}

/// Pure-CPU visual quality heuristics computed for a candidate video frame (`FR-YT-03`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct YtFrameHeuristicMetrics {
    pub laplacian_variance: f32,
    pub sharpness_score: f32,
    pub mean_luminance: f32,
    pub luminance_std: f32,
    pub exposure_score: f32,
    pub contrast_score: f32,
    pub rejected_as_transition: bool,
}

/// Ranked candidate video frame combining local sharpness/exposure heuristics and `YuNet` face score.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YtScoredFrame {
    pub index: usize,
    pub path: PathBuf,
    pub timestamp_sec: f64,
    pub width: u32,
    pub height: u32,
    pub heuristics: YtFrameHeuristicMetrics,
    pub faces: Vec<YtFaceBox>,
    pub face_score: f32,
    pub composite_score: f32,
    #[serde(default)]
    pub is_manual_take: bool,
}

/// Configuration controlling local heuristic & `YuNet` frame scoring (`FR-YT-03`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YtFrameScoringConfig {
    pub top_k: usize,
    pub yunet_model_id: Option<String>,
    pub yunet_score_threshold: f32,
    pub yunet_nms_iou_threshold: f32,
    pub min_sharpness_score: f32,
    pub min_exposure_score: f32,
}

impl Default for YtFrameScoringConfig {
    fn default() -> Self {
        Self {
            top_k: DEFAULT_TOP_CANDIDATE_COUNT,
            yunet_model_id: None,
            yunet_score_threshold: 0.6,
            yunet_nms_iou_threshold: 0.3,
            min_sharpness_score: 0.12,
            min_exposure_score: 0.20,
        }
    }
}

/// Non-fatal warnings emitted during candidate frame scoring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtScoringWarning {
    YuNetModelMissing,
    YuNetCpuFallback,
    YuNetRuntimeFallback,
    AllFramesFlaggedAsTransition,
}

/// Aggregate result returned by candidate frame scoring (`FR-YT-03`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YtFrameScoringResult {
    pub candidates: Vec<YtScoredFrame>,
    pub total_evaluated: usize,
    pub filtered_transition_count: usize,
    pub yunet_used: bool,
    pub yunet_provider: Option<ExecutionProvider>,
    pub warnings: Vec<YtScoringWarning>,
}

/// Target canvas aspect ratio for YouTube Thumbnail rendering & composition (`FR-YT-06`, `FR-YT-07`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtCanvasAspect {
    Landscape16x9,
    Portrait9x16,
}

impl YtCanvasAspect {
    /// Returns the exact required pixel dimensions `(width, height)`.
    pub fn dimensions(self) -> (u32, u32) {
        match self {
            Self::Landscape16x9 => (1280, 720),
            Self::Portrait9x16 => (720, 1280),
        }
    }
}

/// Horizontal placement anchor for an integrated user face cutout on the thumbnail canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtFacePlacement {
    Left,
    Right,
    Center,
}

/// Deterministic Rust CIELAB / Reinhard harmonization and blending parameters (`FR-YT-06`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct YtFaceHarmonizationConfig {
    /// Color & luminance transfer blend strength, clamped to `[0.45, 0.65]` to protect skin tones.
    pub color_strength: f32,
    /// Directional silhouette rim-light intensity (`0.0..=0.5`).
    pub rim_light_strength: f32,
    /// Soft alpha edge feather radius in pixels (`0..=2`).
    pub edge_feather_px: u8,
    /// Target height of the composited face cutout as a fraction of canvas height (`0.40..=0.95`).
    pub height_fraction: f32,
}

impl Default for YtFaceHarmonizationConfig {
    fn default() -> Self {
        Self {
            color_strength: HARMONIZATION_DEFAULT_STRENGTH,
            rim_light_strength: 0.22,
            edge_feather_px: 1,
            height_fraction: 0.78,
        }
    }
}

/// Non-fatal warnings emitted during user face cutout, upscale, and harmonization (`FR-YT-06`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtFaceWarning {
    CutoutModelMissingFallback,
    EmptyCutoutMaskFallback,
    CutoutCpuFallback,
    UpscaleModelMissingFallback,
    UpscaleCpuFallback,
}

/// Placement bounding rectangle of the harmonized user face cutout on the rendered canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct YtFaceBlendRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Diagnostic metadata describing how the user face photo was cut out and optionally upscaled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YtFaceCutoutMetadata {
    pub source_width: u32,
    pub source_height: u32,
    pub cutout_width: u32,
    pub cutout_height: u32,
    pub cutout_model_id: Option<String>,
    pub cutout_provider: Option<ExecutionProvider>,
    pub used_oval_fallback: bool,
    pub upscaled_via_onnx: bool,
    pub upscale_model_id: Option<String>,
    pub upscale_provider: Option<ExecutionProvider>,
}

/// Minimum number of thumbnail concepts generated per `/thumbnail` run (`FR-YT-04`).
pub const YT_MIN_BLUEPRINT_COUNT: usize = 1;

/// Maximum number of thumbnail concepts generated per `/thumbnail` run (`FR-YT-04`).
pub const YT_MAX_BLUEPRINT_COUNT: usize = 10;

/// Default number of thumbnail concepts generated per `/thumbnail` run (`FR-YT-04`).
pub const YT_DEFAULT_BLUEPRINT_COUNT: usize = 5;

/// Strict YouTube thumbnail file size ceiling (`2 MiB = 2,097,152` bytes, `FR-YT-07`).
pub const YT_MAX_EXPORT_BYTES: usize = 2 * 1024 * 1024;

/// Warning emitted when no local VLM model/runtime is installed and heuristic planning ran (`FR-YT-04`).
pub const WARNING_VLM_MISSING_HEURISTIC_FALLBACK: &str = "vlm_missing_heuristic_fallback";

/// Warning emitted when optional `P1` `FLUX.2-klein-4B` generative mode is requested without installed pack (`FR-YT-05`).
pub const WARNING_GENERATIVE_UNAVAILABLE_FALLBACK: &str = "generative_mode_unavailable_fallback";

/// Supported bilingual headline & video-title output languages (`FR-YT-04`, `FR-YT-07`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtVlmLanguage {
    Id,
    #[default]
    En,
}

impl YtVlmLanguage {
    /// Parses `"id"` / `"en"` (or locale prefixes like `"id-ID"` / `"en-US"`), defaulting to `En`.
    pub fn parse(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower == "id"
            || lower.starts_with("id-")
            || lower.starts_with("id_")
            || lower == "indonesian"
        {
            Self::Id
        } else {
            Self::En
        }
    }

    /// Returns the canonical ISO 639-1 code (`"id"` or `"en"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::En => "en",
        }
    }

    /// Returns the natural language name for VLM prompts.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Id => "Indonesian",
            Self::En => "English",
        }
    }
}

/// Blueprint layout template identifier emitted by VLM prompts (`inference-pipelines.md` §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtBlueprintTemplateId {
    #[default]
    BoldLeft,
    BoldRight,
    SplitReaction,
    CenterDrama,
}

impl YtBlueprintTemplateId {
    pub const ALL: [Self; 4] = [
        Self::BoldLeft,
        Self::BoldRight,
        Self::SplitReaction,
        Self::CenterDrama,
    ];

    /// Parses a VLM or frontend template ID string with tolerant normalization.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "bold_left" | "classic_hook" => Some(Self::BoldLeft),
            "bold_right" | "minimal_bold" => Some(Self::BoldRight),
            "split_reaction" | "face_reaction" => Some(Self::SplitReaction),
            "center_drama" | "shorts_spotlight" => Some(Self::CenterDrama),
            _ => None,
        }
    }

    /// Maps the VLM blueprint template to the canonical frontend `ThumbnailTemplateId`.
    pub fn frontend_template_id(self, aspect: YtCanvasAspect) -> &'static str {
        if aspect == YtCanvasAspect::Portrait9x16 {
            return "shorts_spotlight";
        }
        match self {
            Self::BoldLeft => "classic_hook",
            Self::BoldRight => "minimal_bold",
            Self::SplitReaction => "face_reaction",
            Self::CenterDrama => "classic_hook",
        }
    }
}

/// Color grade preset applied deterministically during Rust thumbnail rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtColorGrade {
    #[default]
    Vibrant,
    CinematicWarm,
    HighContrast,
    CoolTech,
}

impl YtColorGrade {
    pub const ALL: [Self; 4] = [
        Self::Vibrant,
        Self::CinematicWarm,
        Self::HighContrast,
        Self::CoolTech,
    ];

    /// Parses a color grade string with tolerant normalization.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "vibrant" => Some(Self::Vibrant),
            "cinematic_warm" | "warm" | "cinematic" => Some(Self::CinematicWarm),
            "high_contrast" | "contrast" | "dramatic" => Some(Self::HighContrast),
            "cool_tech" | "cool" | "tech" => Some(Self::CoolTech),
            _ => None,
        }
    }
}

/// Optional face placement emitted by the VLM blueprint (`left | right | none`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtBlueprintFacePlacement {
    Left,
    Right,
    #[default]
    None,
}

impl YtBlueprintFacePlacement {
    /// Parses `"left"`, `"right"`, `"center"`, or `"none"`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "none" | "" => Some(Self::None),
            _ => None,
        }
    }

    /// Converts to [`YtFacePlacement`] when a user face should be composited.
    pub fn to_face_placement(self) -> Option<YtFacePlacement> {
        match self {
            Self::Left => Some(YtFacePlacement::Left),
            Self::Right => Some(YtFacePlacement::Right),
            Self::None => None,
        }
    }
}

/// Structured Thumbnail Blueprint produced by the local GGUF VLM (`FR-YT-04`, `FR-YT-07`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YtThumbnailBlueprint {
    pub frame_index: usize,
    pub headline: String,
    pub template_id: YtBlueprintTemplateId,
    pub face_placement: YtBlueprintFacePlacement,
    pub color_grade: YtColorGrade,
    pub accent_hex: String,
}

/// Request payload for multi-output (`1`–`10`) VLM Thumbnail Blueprint planning (`FR-YT-04`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YtBlueprintPlanRequest {
    pub metadata: YtMetadata,
    pub transcript: YtTranscript,
    pub candidates: Vec<YtScoredFrame>,
    pub custom_instructions: String,
    pub output_count: usize,
    pub language: YtVlmLanguage,
    pub has_custom_face: bool,
    pub model_id: Option<String>,
}

/// Output produced by [`plan_thumbnail_blueprints`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YtBlueprintPlanResult {
    pub concepts: Vec<YtThumbnailBlueprint>,
    pub model_id: Option<String>,
    pub used_vlm: bool,
    pub used_cpu_fallback: bool,
    pub warnings: Vec<String>,
}

/// Request payload for `Edit With AI` blueprint refinement (`FR-YT-07`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YtAiEditRequest {
    pub session_id: String,
    pub blueprint: YtThumbnailBlueprint,
    pub preview_path: Option<PathBuf>,
    pub instruction: String,
    pub aspect_ratio: YtCanvasAspect,
    pub language: YtVlmLanguage,
    pub has_custom_face: bool,
    pub model_id: Option<String>,
}

/// Result produced by `Edit With AI` (`FR-YT-07`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YtAiEditResult {
    pub blueprint: YtThumbnailBlueprint,
    pub output_path: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    pub model_id: String,
    pub used_cpu_fallback: bool,
}

/// Rendered thumbnail variant serialized into `JobKind::YtAnalyze` completion results
/// (matching frontend `parseThumbnailJobResult` in `src/lib/utils/thumbnail.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct YtRenderedVariant {
    pub id: String,
    pub index: usize,
    pub title: String,
    pub headline: String,
    pub output_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_layer_path: Option<String>,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    pub aspect_ratio: String,
    pub template_id: String,
    pub blueprint: YtThumbnailBlueprint,
}

/// Lightweight in-memory context retained per `/thumbnail` session (zero temp videos stored)
/// to serve `Edit With AI` and `yt_generate_video_titles` after temp video cleanup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YtSessionContext {
    pub session_id: String,
    pub metadata: YtMetadata,
    pub context_snippet: String,
    pub language: YtVlmLanguage,
    pub has_custom_face: bool,
    pub blueprints: Vec<YtThumbnailBlueprint>,
}
