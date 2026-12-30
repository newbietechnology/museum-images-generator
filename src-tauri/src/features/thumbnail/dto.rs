use serde::{Deserialize, Serialize};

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
