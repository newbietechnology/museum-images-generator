use crate::model::error::AppError;
use crate::model::provider::ExecutionProvider;
use crate::model::settings::ConflictPolicy;
use crate::utils::path::{MAX_FILENAME_SUFFIX_LEN, is_valid_filename_suffix};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::fmt;

/// Curated catalog model ID for the default `realesr-general-x4v3` (BSD-3-Clause) model.
pub const REALESR_GENERAL_X4V3_MODEL_ID: &str = "realesr-general-x4v3";

/// Curated catalog model ID for the quality `RealESRGAN_x4plus` (BSD-3-Clause) model.
pub const REALESRGAN_X4PLUS_MODEL_ID: &str = "realesrgan-x4plus";

/// Curated catalog model ID for the P1 `RealESRGAN_x4plus_anime_6B` (BSD-3-Clause) model.
pub const REALESRGAN_X4PLUS_ANIME_6B_MODEL_ID: &str = "realesrgan-x4plus-anime-6b";

/// Fallback model ID used when no default `upscale` model is configured.
pub const DEFAULT_UPSCALE_MODEL_ID: &str = REALESR_GENERAL_X4V3_MODEL_ID;

/// Native spatial scale factor of all Real-ESRGAN x4 models (`FR-UP-01..02`).
pub const NATIVE_UPSCALE_FACTOR: u32 = 4;

/// Hard maximum output edge length in pixels to prevent OOM on 8 GB systems (`FR-UP-04`).
pub const MAX_UPSCALE_OUTPUT_DIMENSION: u32 = 16_384;

/// Default tile edge length in input pixels when running on GPU (DirectML).
pub const DEFAULT_GPU_TILE_SIZE: u32 = 512;

/// Default tile edge length in input pixels when running on CPU or after VRAM OOM halving.
pub const DEFAULT_CPU_TILE_SIZE: u32 = 256;

/// Minimum allowed tile edge length in input pixels.
pub const MIN_TILE_SIZE: u32 = 64;

/// Maximum allowed tile edge length in input pixels.
pub const MAX_TILE_SIZE: u32 = 1024;

/// Default overlap padding in input pixels (`16..=32px` PRD range, `FR-UP-03`).
pub const DEFAULT_TILE_PAD: u32 = 24;

/// Maximum allowed overlap padding in input pixels.
pub const MAX_TILE_PAD: u32 = 64;

/// Minimum allowed lossy encoding quality (`1..=100`) for WebP / JPEG outputs.
pub const MIN_UPSCALE_QUALITY: u8 = 1;

/// Maximum allowed lossy encoding quality (`1..=100`) for WebP / JPEG outputs.
pub const MAX_UPSCALE_QUALITY: u8 = 100;

/// Default lossy encoding quality for WebP / JPEG outputs.
pub const DEFAULT_UPSCALE_QUALITY: u8 = 90;

/// Maximum `oxipng` optimization preset (`0..=6`) for PNG outputs.
pub const MAX_PNG_OPTIMIZATION_LEVEL: u8 = 6;

/// Default `oxipng` optimization preset for PNG outputs.
pub const DEFAULT_PNG_OPTIMIZATION_LEVEL: u8 = 2;

/// Target output spatial scale factor for `/enhance` (`2x`, `4x`, `6x`, `8x`, `10x` matching `M3-UX-01`).
///
/// Native `4x` Real-ESRGAN output is kept as-is for `4x` or resized via `Lanczos3` for `2x`, `6x`, `8x`, and `10x`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum UpscaleScale {
    #[serde(rename = "2x")]
    X2,
    #[default]
    #[serde(rename = "4x")]
    X4,
    #[serde(rename = "6x")]
    X6,
    #[serde(rename = "8x")]
    X8,
    #[serde(rename = "10x")]
    X10,
}

impl UpscaleScale {
    /// Numeric spatial multiplier (`2`, `4`, `6`, `8`, or `10`).
    pub fn factor(self) -> u32 {
        match self {
            Self::X2 => 2,
            Self::X4 => 4,
            Self::X6 => 6,
            Self::X8 => 8,
            Self::X10 => 10,
        }
    }

    /// Canonical string label (`"2x"`, `"4x"`, `"6x"`, `"8x"`, or `"10x"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::X2 => "2x",
            Self::X4 => "4x",
            Self::X6 => "6x",
            Self::X8 => "8x",
            Self::X10 => "10x",
        }
    }

    fn from_factor(factor: u64) -> Option<Self> {
        match factor {
            2 => Some(Self::X2),
            4 => Some(Self::X4),
            6 => Some(Self::X6),
            8 => Some(Self::X8),
            10 => Some(Self::X10),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for UpscaleScale {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct UpscaleScaleVisitor;

        impl de::Visitor<'_> for UpscaleScaleVisitor {
            type Value = UpscaleScale;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("one of 2, 4, 6, 8, 10 (or \"2x\"..\"10x\")")
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                UpscaleScale::from_factor(value)
                    .ok_or_else(|| E::custom(format!("unsupported upscale factor: {value}")))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                u64::try_from(value)
                    .ok()
                    .and_then(UpscaleScale::from_factor)
                    .ok_or_else(|| E::custom(format!("unsupported upscale factor: {value}")))
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let normalized = value.trim().to_ascii_lowercase();
                let digits = normalized.strip_suffix('x').unwrap_or(&normalized);
                digits
                    .parse::<u64>()
                    .ok()
                    .and_then(UpscaleScale::from_factor)
                    .ok_or_else(|| E::custom(format!("unsupported upscale factor: {value}")))
            }
        }

        deserializer.deserialize_any(UpscaleScaleVisitor)
    }
}

/// Per-tile progress snapshot emitted during tiled Real-ESRGAN inference (`FR-UP-04`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpscaleTileProgress {
    /// 1-based index of the tile just completed (`1..=tile_total`).
    pub tile_index: usize,
    /// Total number of tiles in the active tile plan.
    pub tile_total: usize,
    /// Active input tile edge size in pixels (`512`, `256`, etc.).
    pub tile_size: u32,
}

impl UpscaleTileProgress {
    /// Human-readable tile progress label (`"Tile X/Y"`).
    pub fn label(&self) -> String {
        format!("Tile {}/{}", self.tile_index, self.tile_total)
    }

    /// Normalized completion fraction in `[0.0, 1.0]`.
    pub fn fraction(&self) -> f32 {
        if self.tile_total == 0 {
            return 0.0;
        }
        (self.tile_index as f32 / self.tile_total as f32).clamp(0.0, 1.0)
    }
}

/// Supported local Real-ESRGAN ONNX super-resolution model profiles (`FR-UP-01..02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpscaleModelProfile {
    /// `realesr-general-x4v3` — compact, fast default model.
    #[default]
    GeneralX4v3,
    /// `RealESRGAN_x4plus` — higher-detail photography model.
    X4Plus,
    /// `RealESRGAN_x4plus_anime_6B` — P1 anime / illustration line-art model.
    X4PlusAnime6B,
}

impl UpscaleModelProfile {
    /// Infers the Real-ESRGAN profile from a catalog model ID or imported `.onnx` filename.
    pub fn from_model_id(model_id: &str) -> Self {
        let lower = model_id.trim().to_ascii_lowercase();
        if lower.contains("anime") {
            Self::X4PlusAnime6B
        } else if lower.contains("x4plus") || lower.contains("x4_plus") || lower.contains("x4-plus")
        {
            Self::X4Plus
        } else {
            Self::GeneralX4v3
        }
    }

    /// Returns the canonical catalog model ID for this profile.
    pub fn default_model_id(self) -> &'static str {
        match self {
            Self::GeneralX4v3 => REALESR_GENERAL_X4V3_MODEL_ID,
            Self::X4Plus => REALESRGAN_X4PLUS_MODEL_ID,
            Self::X4PlusAnime6B => REALESRGAN_X4PLUS_ANIME_6B_MODEL_ID,
        }
    }

    /// Native upscaling factor produced by the ONNX graph (`4x`).
    pub fn native_scale(self) -> u32 {
        NATIVE_UPSCALE_FACTOR
    }
}

/// Supported export formats for Upscale outputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpscaleOutputFormat {
    #[default]
    Png,
    Webp,
    Jpeg,
}

impl UpscaleOutputFormat {
    /// Canonical lowercase file extension written to disk (without leading dot).
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Jpeg => "jpg",
        }
    }

    /// Canonical lowercase format identifier matching `ImageInfo::format`.
    pub fn format_name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Jpeg => "jpeg",
        }
    }

    /// Returns `true` when this output format supports an alpha channel.
    pub fn supports_alpha(self) -> bool {
        matches!(self, Self::Png | Self::Webp)
    }
}

/// Non-fatal warnings surfaced on Upscale results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpscaleWarning {
    /// DirectML GPU initialization or runtime execution failed; inference completed on CPU EP.
    DirectMlFallbackToCpu,
    /// GPU VRAM was exhausted mid-tile; tile size was halved (`512 -> 256`) and retried.
    TileSizeHalvedOnVramOom,
    /// Input was an animated GIF; only frame 0 was processed (`v1.0` scope).
    AnimatedGifFirstFrameOnly,
    /// Input was a multi-page TIFF; only page 0 was processed (`v1.0` scope).
    MultiPageTiffFirstPageOnly,
}

/// Configuration options for single-image tiled Real-ESRGAN upscaling (`FR-UP-01..03`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpscaleOptions {
    /// Target output scale (`2x` or `4x`). Defaults to native `4x`.
    pub scale: UpscaleScale,
    /// Optional explicit model ID (defaults to active `upscale` model in settings/manifest).
    pub model_id: Option<String>,
    /// Optional explicit model profile override (defaults to inference from resolved `model_id`).
    pub model_profile: Option<UpscaleModelProfile>,
    /// Optional tile size override in input pixels (`64..=1024`). `None` selects `512` (GPU) / `256` (CPU).
    pub tile_size: Option<u32>,
    /// Overlap padding in input pixels (`0..=64`, must be `< effective_tile_size / 2`).
    pub tile_pad: u32,
    /// Output image encoding format (`png`, `webp`, or `jpeg`).
    pub output_format: UpscaleOutputFormat,
    /// Lossy encoding quality (`1..=100`) used for lossy WebP and JPEG outputs.
    pub quality: u8,
    /// Enable lossless encoding when targeting WebP output.
    pub lossless: bool,
    /// Optional `oxipng` optimization preset (`0..=6`) when targeting PNG output.
    pub png_optimization_level: Option<u8>,
    /// Optional filename suffix/pattern override (e.g., `"_4x"`, `"{name}_upscaled"`).
    pub suffix_pattern: Option<String>,
    /// Optional output collision policy override.
    pub conflict_policy: Option<ConflictPolicy>,
}

impl Default for UpscaleOptions {
    fn default() -> Self {
        Self {
            scale: UpscaleScale::X4,
            model_id: None,
            model_profile: None,
            tile_size: None,
            tile_pad: DEFAULT_TILE_PAD,
            output_format: UpscaleOutputFormat::Png,
            quality: DEFAULT_UPSCALE_QUALITY,
            lossless: false,
            png_optimization_level: None,
            suffix_pattern: None,
            conflict_policy: None,
        }
    }
}

impl UpscaleOptions {
    /// Resolves effective `oxipng` preset optimization level (`0..=6`).
    pub fn effective_png_level(&self) -> u8 {
        self.png_optimization_level
            .unwrap_or(DEFAULT_PNG_OPTIMIZATION_LEVEL)
    }

    /// Validates all option invariants and returns [`AppError::ErrValidation`] on invalid input.
    pub fn validate(&self) -> Result<(), AppError> {
        if let Some(tile_size) = self.tile_size
            && !(MIN_TILE_SIZE..=MAX_TILE_SIZE).contains(&tile_size)
        {
            return Err(AppError::ErrValidation(format!(
                "tile_size must be between {MIN_TILE_SIZE} and {MAX_TILE_SIZE}, got {tile_size}"
            )));
        }

        if self.tile_pad > MAX_TILE_PAD {
            return Err(AppError::ErrValidation(format!(
                "tile_pad must be between 0 and {MAX_TILE_PAD}, got {}",
                self.tile_pad
            )));
        }

        let min_effective_tile = self.tile_size.unwrap_or(DEFAULT_CPU_TILE_SIZE);
        if self.tile_pad >= min_effective_tile / 2 {
            return Err(AppError::ErrValidation(format!(
                "tile_pad ({}) must be strictly less than half of tile_size ({})",
                self.tile_pad, min_effective_tile
            )));
        }

        if !(MIN_UPSCALE_QUALITY..=MAX_UPSCALE_QUALITY).contains(&self.quality) {
            return Err(AppError::ErrValidation(format!(
                "quality must be between {MIN_UPSCALE_QUALITY} and {MAX_UPSCALE_QUALITY}, got {}",
                self.quality
            )));
        }

        if let Some(level) = self.png_optimization_level
            && level > MAX_PNG_OPTIMIZATION_LEVEL
        {
            return Err(AppError::ErrValidation(format!(
                "png_optimization_level must be between 0 and {MAX_PNG_OPTIMIZATION_LEVEL}, got {level}"
            )));
        }

        if let Some(ref model_id) = self.model_id
            && model_id.trim().is_empty()
        {
            return Err(AppError::ErrValidation(
                "model_id must not be empty when specified".to_string(),
            ));
        }

        if let Some(suffix) = self.suffix_pattern.as_deref()
            && !is_valid_filename_suffix(suffix)
        {
            return Err(AppError::ErrValidation(format!(
                "suffix_pattern must be at most {MAX_FILENAME_SUFFIX_LEN} characters and contain no invalid filename characters"
            )));
        }

        Ok(())
    }
}

/// In-memory upscaled result before writing to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpscaleMemoryResult {
    pub bytes: Vec<u8>,
    pub scale: UpscaleScale,
    pub has_alpha: bool,
    pub model_id: String,
    pub model_profile: UpscaleModelProfile,
    pub active_provider: ExecutionProvider,
    pub fallback_to_cpu: bool,
    pub source_format: String,
    pub output_format: UpscaleOutputFormat,
    pub source_width: u32,
    pub source_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub tile_count: usize,
    pub tile_size_used: u32,
    pub tile_pad_used: u32,
    pub original_size_bytes: u64,
    pub output_size_bytes: u64,
    pub warnings: Vec<UpscaleWarning>,
}

/// Per-file result returned after running Upscale on a single image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpscaleItemResult {
    pub input_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    pub scale: UpscaleScale,
    pub has_alpha: bool,
    pub model_id: String,
    pub model_profile: UpscaleModelProfile,
    pub active_provider: ExecutionProvider,
    pub fallback_to_cpu: bool,
    pub source_format: String,
    pub output_format: UpscaleOutputFormat,
    pub source_width: u32,
    pub source_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub tile_count: usize,
    pub tile_size_used: u32,
    pub tile_pad_used: u32,
    pub original_size_bytes: u64,
    pub output_size_bytes: u64,
    pub skipped: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<UpscaleWarning>,
}
