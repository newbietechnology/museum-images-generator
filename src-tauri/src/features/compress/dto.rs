use crate::model::error::AppError;
use crate::model::settings::ConflictPolicy;
use crate::services::image_ops::MAX_DECODE_DIMENSION;
use crate::utils::path::{MAX_FILENAME_SUFFIX_LEN, is_valid_filename_suffix};
use serde::{Deserialize, Serialize};

/// Minimum allowed lossy compression quality (`1..=100`).
pub const MIN_COMPRESS_QUALITY: u8 = 1;
/// Maximum allowed lossy compression quality (`1..=100`).
pub const MAX_COMPRESS_QUALITY: u8 = 100;
/// Default quality for the `Balanced` preset.
pub const BALANCED_DEFAULT_QUALITY: u8 = 80;
/// Default quality for the `MaxCompression` preset.
pub const MAX_COMPRESSION_DEFAULT_QUALITY: u8 = 60;
/// Minimum allowed `ravif` encoder speed (`1` = slowest/smallest, `10` = fastest).
pub const MIN_AVIF_SPEED: u8 = 1;
/// Maximum allowed `ravif` encoder speed (`1..=10`).
pub const MAX_AVIF_SPEED: u8 = 10;
/// Default `ravif` speed for balanced encoding.
pub const DEFAULT_AVIF_SPEED: u8 = 6;
/// Default `ravif` speed for maximum compression preset.
pub const MAX_COMPRESSION_AVIF_SPEED: u8 = 4;
/// Maximum `oxipng` preset optimization level (`0..=6`).
pub const MAX_PNG_OPTIMIZATION_LEVEL: u8 = 6;
/// Default suffix used when neither options nor settings specify a suffix.
pub const DEFAULT_COMPRESS_SUFFIX: &str = "_compressed";

/// Requested target format for image compression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompressFormat {
    /// Keep JPEG/PNG/WebP/AVIF source format; otherwise select PNG (with alpha) or JPEG (opaque).
    #[default]
    Auto,
    Jpeg,
    Png,
    Webp,
    Avif,
}

/// Concrete target format chosen after resolving [`CompressFormat::Auto`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolvedCompressFormat {
    Jpeg,
    Png,
    Webp,
    Avif,
}

impl ResolvedCompressFormat {
    /// Canonical file extension (without leading dot) written to disk.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Avif => "avif",
        }
    }

    /// Canonical lowercase format identifier matching `ImageInfo::format`.
    pub fn format_name(self) -> &'static str {
        match self {
            Self::Jpeg => "jpeg",
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Avif => "avif",
        }
    }

    /// Returns `true` when this output format preserves an alpha channel.
    pub fn supports_alpha(self) -> bool {
        !matches!(self, Self::Jpeg)
    }
}

/// High-level compression preset matching `/compress` UI options (`FR-CMP-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompressPreset {
    #[default]
    Balanced,
    MaxCompression,
    Lossless,
    Custom,
}

pub use crate::model::image::RgbColor;

/// Machine-readable non-fatal warnings emitted for compressed items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompressWarning {
    /// Encoded output exceeded original file size.
    OutputLargerThanOriginal,
    /// Input was an animated GIF; only the first frame was compressed (`v1.0` scope).
    AnimatedGifFirstFrameOnly,
    /// Lossless mode was requested for JPEG; encoded at maximum quality (100) instead.
    LosslessNotSupportedForFormat,
    /// Target file size (`FR-CMP-06`) could not be met at current dimensions even at minimum quality.
    TargetSizeUnreachable,
}

/// Configuration payload for image compression (`FR-CMP-01..03`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompressOptions {
    pub format: CompressFormat,
    pub preset: CompressPreset,
    /// Optional explicit quality (`1..=100`). When `None`, derived from `preset`.
    pub quality: Option<u8>,
    /// Optional explicit lossless toggle (PNG/WebP). When `None`, derived from `preset`.
    pub lossless: Option<bool>,
    /// Strip EXIF/XMP/GPS/non-critical metadata for privacy & size reduction.
    pub strip_metadata: bool,
    /// Optional max width/height cap preserving aspect ratio (never upscales).
    pub max_dimension: Option<u32>,
    /// Fill color applied when flattening alpha onto non-alpha outputs (JPEG).
    pub alpha_fill_color: RgbColor,
    /// When `true` and output format matches source without resizing, keep the original bytes
    /// if re-encoding produces a larger file.
    pub keep_original_if_smaller: bool,
    /// Optional filename suffix/pattern override (`_compressed` or `{name}_min`).
    pub suffix_pattern: Option<String>,
    /// Optional output collision policy override.
    pub conflict_policy: Option<ConflictPolicy>,
    /// Optional `ravif` encoder speed (`1..=10`; lower = slower/better compression).
    pub avif_speed: Option<u8>,
    /// Optional `oxipng` optimization preset (`0..=6`; higher = slower/smaller).
    pub png_optimization_level: Option<u8>,
    /// Optional target file size budget in kilobytes (`FR-CMP-06`, P1). When set, runs a bounded
    /// binary search (≤ 5 iterations) over lossy quality to fit under `target_size_kb * 1024` bytes.
    pub target_size_kb: Option<u32>,
    /// Preserve relative folder hierarchy when batch-compressing dropped directories (`FR-CMP-05`).
    pub preserve_folder_structure: bool,
}

impl Default for CompressOptions {
    fn default() -> Self {
        Self {
            format: CompressFormat::Auto,
            preset: CompressPreset::Balanced,
            quality: None,
            lossless: None,
            strip_metadata: true,
            max_dimension: None,
            alpha_fill_color: RgbColor::default(),
            keep_original_if_smaller: true,
            suffix_pattern: None,
            conflict_policy: None,
            avif_speed: None,
            png_optimization_level: None,
            target_size_kb: None,
            preserve_folder_structure: false,
        }
    }
}

impl CompressOptions {
    /// Creates options seeded from a [`CompressPreset`].
    pub fn from_preset(preset: CompressPreset) -> Self {
        Self {
            preset,
            ..Self::default()
        }
    }

    /// Resolves effective quality (`1..=100`) taking explicit overrides over preset defaults.
    pub fn effective_quality(&self) -> u8 {
        if let Some(q) = self.quality {
            return q;
        }
        match self.preset {
            CompressPreset::Balanced | CompressPreset::Custom => BALANCED_DEFAULT_QUALITY,
            CompressPreset::MaxCompression => MAX_COMPRESSION_DEFAULT_QUALITY,
            CompressPreset::Lossless => MAX_COMPRESS_QUALITY,
        }
    }

    /// Resolves whether lossless encoding is requested.
    pub fn effective_lossless(&self) -> bool {
        self.lossless
            .unwrap_or(matches!(self.preset, CompressPreset::Lossless))
    }

    /// Resolves effective `ravif` speed (`1..=10`).
    pub fn effective_avif_speed(&self) -> u8 {
        if let Some(speed) = self.avif_speed {
            return speed;
        }
        match self.preset {
            CompressPreset::MaxCompression => MAX_COMPRESSION_AVIF_SPEED,
            CompressPreset::Balanced | CompressPreset::Lossless | CompressPreset::Custom => {
                DEFAULT_AVIF_SPEED
            }
        }
    }

    /// Resolves effective `oxipng` optimization preset (`0..=6`).
    pub fn effective_png_level(&self) -> u8 {
        if let Some(level) = self.png_optimization_level {
            return level;
        }
        match self.preset {
            CompressPreset::MaxCompression => 4,
            CompressPreset::Lossless => 3,
            CompressPreset::Balanced | CompressPreset::Custom => 2,
        }
    }

    /// Validates all option invariants and returns [`AppError::ErrValidation`] on invalid input.
    pub fn validate(&self) -> Result<(), AppError> {
        if let Some(quality) = self.quality
            && !(MIN_COMPRESS_QUALITY..=MAX_COMPRESS_QUALITY).contains(&quality)
        {
            return Err(AppError::ErrValidation(format!(
                "quality must be between {MIN_COMPRESS_QUALITY} and {MAX_COMPRESS_QUALITY}, got {quality}"
            )));
        }

        if let Some(max_dim) = self.max_dimension
            && (max_dim == 0 || max_dim > MAX_DECODE_DIMENSION)
        {
            return Err(AppError::ErrValidation(format!(
                "max_dimension must be between 1 and {MAX_DECODE_DIMENSION}, got {max_dim}"
            )));
        }

        if let Some(speed) = self.avif_speed
            && !(MIN_AVIF_SPEED..=MAX_AVIF_SPEED).contains(&speed)
        {
            return Err(AppError::ErrValidation(format!(
                "avif_speed must be between {MIN_AVIF_SPEED} and {MAX_AVIF_SPEED}, got {speed}"
            )));
        }

        if let Some(level) = self.png_optimization_level
            && level > MAX_PNG_OPTIMIZATION_LEVEL
        {
            return Err(AppError::ErrValidation(format!(
                "png_optimization_level must be between 0 and {MAX_PNG_OPTIMIZATION_LEVEL}, got {level}"
            )));
        }

        if let Some(suffix) = self.suffix_pattern.as_deref()
            && !is_valid_filename_suffix(suffix)
        {
            return Err(AppError::ErrValidation(format!(
                "suffix_pattern must be at most {MAX_FILENAME_SUFFIX_LEN} characters and contain no invalid filename characters"
            )));
        }

        if let Some(target_kb) = self.target_size_kb
            && target_kb == 0
        {
            return Err(AppError::ErrValidation(
                "target_size_kb must be at least 1 KB".to_string(),
            ));
        }

        Ok(())
    }
}

/// Per-file result returned after compressing an image to disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompressItemResult {
    pub input_path: String,
    pub output_path: String,
    pub format: ResolvedCompressFormat,
    pub width: u32,
    pub height: u32,
    pub original_size_bytes: u64,
    pub compressed_size_bytes: u64,
    pub bytes_saved: i64,
    pub percent_saved: f64,
    pub kept_original: bool,
    pub skipped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_quality_used: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<CompressWarning>,
}

/// Aggregate result serialized into `JobProgressEvent::result` for completed compress jobs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompressBatchResult {
    pub processed_count: u64,
    pub skipped_count: u64,
    pub total_original_bytes: u64,
    pub total_compressed_bytes: u64,
    pub total_bytes_saved: i64,
    pub total_percent_saved: f64,
    pub items: Vec<CompressItemResult>,
}

impl CompressBatchResult {
    /// Builds an aggregate batch telemetry summary from completed per-item results.
    pub fn from_items(items: Vec<CompressItemResult>) -> Self {
        let mut processed_count: u64 = 0;
        let mut skipped_count: u64 = 0;
        let mut total_original_bytes: u64 = 0;
        let mut total_compressed_bytes: u64 = 0;

        for item in &items {
            if item.skipped {
                skipped_count = skipped_count.saturating_add(1);
            } else {
                processed_count = processed_count.saturating_add(1);
                total_original_bytes =
                    total_original_bytes.saturating_add(item.original_size_bytes);
                total_compressed_bytes =
                    total_compressed_bytes.saturating_add(item.compressed_size_bytes);
            }
        }

        let (total_bytes_saved, total_percent_saved) =
            compute_savings(total_original_bytes, total_compressed_bytes);

        Self {
            processed_count,
            skipped_count,
            total_original_bytes,
            total_compressed_bytes,
            total_bytes_saved,
            total_percent_saved,
            items,
        }
    }
}

/// In-memory compression result used for live single-image estimation and disk commit.
#[derive(Debug, Clone, PartialEq)]
pub struct CompressMemoryResult {
    pub bytes: Vec<u8>,
    pub format: ResolvedCompressFormat,
    pub width: u32,
    pub height: u32,
    pub original_size_bytes: u64,
    pub compressed_size_bytes: u64,
    pub bytes_saved: i64,
    pub percent_saved: f64,
    pub kept_original: bool,
    pub target_quality_used: Option<u8>,
    pub warnings: Vec<CompressWarning>,
}

/// Computes signed bytes saved and percentage saved (rounded to 2 decimal places).
///
/// Negative values indicate the compressed output was larger than the original input.
pub fn compute_savings(original_bytes: u64, compressed_bytes: u64) -> (i64, f64) {
    let orig_i128 = i128::from(original_bytes);
    let comp_i128 = i128::from(compressed_bytes);
    let diff = orig_i128.saturating_sub(comp_i128);
    let bytes_saved = diff.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;

    if original_bytes == 0 {
        return (bytes_saved, 0.0);
    }

    let raw_percent = (diff as f64 / original_bytes as f64) * 100.0;
    let percent_saved = (raw_percent * 100.0).round() / 100.0;
    (bytes_saved, percent_saved)
}
