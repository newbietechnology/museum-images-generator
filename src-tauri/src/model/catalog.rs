use serde::{Deserialize, Serialize};

/// Tauri event name emitted for live model download progress updates.
pub const MODEL_DOWNLOAD_PROGRESS_EVENT: &str = "model://download-progress";

/// Tauri event name emitted when the active model manifest is loaded or refreshed.
pub const MODEL_MANIFEST_UPDATED_EVENT: &str = "model://manifest-updated";

/// Supported AI feature slots mapped to curated local models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelFeature {
    RemoveBg,
    Upscale,
    EraseObject,
    YtFaceScoring,
    YtContextVlm,
    YtGenerative,
}

impl ModelFeature {
    /// Returns the canonical snake_case key used in `manifest.json` and `settings.json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RemoveBg => "remove_bg",
            Self::Upscale => "upscale",
            Self::EraseObject => "erase_object",
            Self::YtFaceScoring => "yt_face_scoring",
            Self::YtContextVlm => "yt_context_vlm",
            Self::YtGenerative => "yt_generative",
        }
    }

    /// Parses a snake_case feature slot identifier.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "remove_bg" => Some(Self::RemoveBg),
            "upscale" => Some(Self::Upscale),
            "erase_object" => Some(Self::EraseObject),
            "yt_face_scoring" => Some(Self::YtFaceScoring),
            "yt_context_vlm" => Some(Self::YtContextVlm),
            "yt_generative" => Some(Self::YtGenerative),
            _ => None,
        }
    }
}

/// Supported local AI model weight container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelFormat {
    Onnx,
    Gguf,
}

impl ModelFormat {
    /// Returns the canonical lowercase file extension for this model format.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Onnx => "onnx",
            Self::Gguf => "gguf",
        }
    }
}

/// Companion weight file required alongside a primary manifest model (e.g., FLUX.2 `--llm` / `--vae`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCompanionFile {
    pub filename: String,
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
}

impl ModelCompanionFile {
    /// Returns the temporary `.part` download filename for resumable transfers.
    pub fn part_filename(&self) -> String {
        format!("{}.part", self.filename)
    }
}

/// Single curated model entry stored in `model_manifest.json` and `manifest_cache.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelManifestEntry {
    pub id: String,
    pub name: String,
    pub feature: ModelFeature,
    pub version: String,
    pub format: ModelFormat,
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub license: String,
    pub default: bool,
    pub min_ram_mb: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub companions: Vec<ModelCompanionFile>,
}

impl ModelManifestEntry {
    /// Returns the deterministic filename inside `model_storage_dir` for this model.
    pub fn filename(&self) -> String {
        format!("{}.{}", self.id, self.format.extension())
    }

    /// Returns the temporary `.part` download filename for resumable transfers.
    pub fn part_filename(&self) -> String {
        format!("{}.part", self.filename())
    }

    /// Returns combined primary + companion download size in bytes.
    pub fn total_size_bytes(&self) -> u64 {
        self.companions.iter().fold(self.size_bytes, |acc, comp| {
            acc.saturating_add(comp.size_bytes)
        })
    }

    /// Returns primary filename followed by all declared companion filenames.
    pub fn all_filenames(&self) -> Vec<String> {
        let mut names = Vec::with_capacity(1 + self.companions.len());
        names.push(self.filename());
        for comp in &self.companions {
            names.push(comp.filename.clone());
        }
        names
    }
}

/// Top-level model catalog manifest schema (`src-tauri/resources/model_manifest.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelManifest {
    pub manifest_version: u32,
    pub updated_at: String,
    pub models: Vec<ModelManifestEntry>,
}

/// Origin tier from which the active manifest was resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelManifestSource {
    Embedded,
    Cache,
    Remote,
}

/// Installation lifecycle status reported per model by `list_models`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelInstallStatus {
    NotInstalled,
    Downloading,
    Verifying,
    Installed,
    UpdateAvailable,
}

/// Frontend-facing catalog + installation snapshot returned by `list_models`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub feature: ModelFeature,
    pub version: String,
    pub format: ModelFormat,
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub license: String,
    pub default: bool,
    pub is_active_default: bool,
    pub min_ram_mb: u64,
    pub status: ModelInstallStatus,
    pub installed_path: Option<String>,
    pub bytes_on_disk: u64,
}

/// Status values emitted in `model://download-progress` events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelDownloadStatus {
    Downloading,
    Verifying,
    Completed,
    Failed,
    Cancelled,
}

/// Event payload emitted on `model://download-progress`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelDownloadProgressEvent {
    pub model_id: String,
    pub status: ModelDownloadStatus,
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    pub error_code: Option<String>,
}

/// Event payload emitted on `model://manifest-updated`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelManifestUpdatedEvent {
    pub manifest_version: u32,
    pub updated_at: String,
    pub source: ModelManifestSource,
    pub model_count: usize,
}
