use serde::{Deserialize, Serialize};

/// Tauri event name emitted for live runtime extension pack download progress updates.
pub const RUNTIME_DOWNLOAD_PROGRESS_EVENT: &str = "runtime://download-progress";

/// Supported update channels for downloadable runtime extension packs (`FR-SET-09`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeChannel {
    #[default]
    Stable,
    Beta,
}

impl RuntimeChannel {
    /// Returns the canonical snake_case identifier used in manifests and settings.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }

    /// Parses a snake_case runtime channel string.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "stable" => Some(Self::Stable),
            "beta" => Some(Self::Beta),
            _ => None,
        }
    }
}

/// Supported local AI model format categories executed by runtime extension packs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeFormat {
    #[default]
    Gguf,
    Whisper,
    StableDiffusion,
}

impl RuntimeFormat {
    /// Returns the canonical lowercase key for this runtime format.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gguf => "gguf",
            Self::Whisper => "whisper",
            Self::StableDiffusion => "stable_diffusion",
        }
    }

    /// Parses a snake_case runtime format identifier.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "gguf" => Some(Self::Gguf),
            "whisper" => Some(Self::Whisper),
            "stable_diffusion" => Some(Self::StableDiffusion),
            _ => None,
        }
    }
}

/// Hardware acceleration backend provided by a `llama.cpp` runtime extension pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeBackendType {
    Cpu,
    Rocm,
    Vulkan,
    Cuda,
}

impl RuntimeBackendType {
    /// Returns the canonical snake_case identifier for this backend.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Rocm => "rocm",
            Self::Vulkan => "vulkan",
            Self::Cuda => "cuda",
        }
    }
}

/// Host compatibility classification for a runtime extension pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeCompatibility {
    Compatible,
    NonCompatible,
}

/// Installation lifecycle state reported per runtime pack by `list_runtimes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeInstallStatus {
    NotInstalled,
    Downloading,
    Verifying,
    Extracting,
    Installed,
    UpdateAvailable,
}

/// Single curated runtime extension pack entry in `runtime_manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeManifestEntry {
    pub id: String,
    pub name: String,
    pub format: RuntimeFormat,
    pub backend_type: RuntimeBackendType,
    pub channel: RuntimeChannel,
    pub version: String,
    pub description: String,
    pub release_notes: String,
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub license: String,
    pub archive_filename: String,
    pub entrypoint_binary: String,
    #[serde(default)]
    pub required_simd: Vec<String>,
    #[serde(default)]
    pub min_vram_mb: u64,
}

impl RuntimeManifestEntry {
    /// Returns the temporary `.part` download filename for resumable transfers.
    pub fn part_filename(&self) -> String {
        format!("{}-{}.part", self.id, self.version)
    }
}

/// Top-level runtime extension pack manifest (`src-tauri/resources/runtime_manifest.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeManifest {
    pub manifest_version: u32,
    pub updated_at: String,
    pub runtimes: Vec<RuntimeManifestEntry>,
}

/// Origin tier from which the active runtime manifest was resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeManifestSource {
    Embedded,
    Cache,
    Remote,
}

/// Frontend-facing catalog + installation snapshot returned by `list_runtimes` / `install_runtime`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimePackInfo {
    pub id: String,
    pub name: String,
    pub format: RuntimeFormat,
    pub backend_type: RuntimeBackendType,
    pub channel: RuntimeChannel,
    pub version: String,
    pub installed_version: Option<String>,
    pub description: String,
    pub release_notes: String,
    pub compatibility: RuntimeCompatibility,
    pub compatibility_reason: Option<String>,
    pub status: RuntimeInstallStatus,
    pub size_bytes: u64,
    pub license: String,
    pub installed_path: Option<String>,
    pub entrypoint_path: Option<String>,
    pub is_active: bool,
}

/// Update availability record returned by `check_runtime_updates`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeUpdateInfo {
    pub runtime_id: String,
    pub name: String,
    pub backend_type: RuntimeBackendType,
    pub channel: RuntimeChannel,
    pub installed_version: Option<String>,
    pub latest_version: String,
    pub update_available: bool,
    pub release_notes: String,
    pub size_bytes: u64,
    pub compatibility: RuntimeCompatibility,
}

/// Status values emitted in `runtime://download-progress` events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeDownloadStatus {
    Downloading,
    Verifying,
    Extracting,
    Completed,
    Failed,
    Cancelled,
}

/// Event payload emitted on `runtime://download-progress`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeDownloadProgressEvent {
    pub runtime_id: String,
    pub version: String,
    pub status: RuntimeDownloadStatus,
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    pub error_code: Option<String>,
}
