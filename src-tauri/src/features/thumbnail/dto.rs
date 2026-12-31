use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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

/// Progress stages emitted during `M4-BE-02` media preparation (`job://progress` aligned).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YtPrepareStage {
    DownloadingVideo,
    ExtractingContext,
    ScanningFrames,
}

impl YtPrepareStage {
    /// Returns the PRD stage key matching `docs/prd/backend/ipc-commands-and-events.md`.
    pub fn stage_key(self) -> &'static str {
        match self {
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
