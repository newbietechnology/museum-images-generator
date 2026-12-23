use crate::model::error::AppError;
pub use crate::model::image::RgbColor;
use crate::model::settings::ConflictPolicy;
use crate::utils::path::{MAX_FILENAME_SUFFIX_LEN, is_valid_filename_suffix};
use serde::{Deserialize, Serialize};

/// Minimum allowed lossy quality for JPEG/WebP/AVIF conversion (`1..=100`).
pub const MIN_CONVERT_QUALITY: u8 = 1;
/// Maximum allowed lossy quality for JPEG/WebP/AVIF conversion (`1..=100`).
pub const MAX_CONVERT_QUALITY: u8 = 100;
/// Default quality when converting to lossy formats (`JPEG`, `WebP`, `AVIF`).
pub const DEFAULT_CONVERT_QUALITY: u8 = 85;
/// Minimum allowed `ravif` encoder speed (`1` = slowest/smallest, `10` = fastest).
pub const MIN_AVIF_SPEED: u8 = 1;
/// Maximum allowed `ravif` encoder speed (`1..=10`).
pub const MAX_AVIF_SPEED: u8 = 10;
/// Default `ravif` speed for AVIF conversion.
pub const DEFAULT_AVIF_SPEED: u8 = 8;
/// Maximum `oxipng` preset optimization level (`0..=6`).
pub const MAX_PNG_OPTIMIZATION_LEVEL: u8 = 6;
/// Default `oxipng` preset optimization level for PNG conversion.
pub const DEFAULT_PNG_OPTIMIZATION_LEVEL: u8 = 2;
/// Permitted Windows `.ico` icon frame dimensions (`FR-CNV-02`).
pub const ALLOWED_ICO_SIZES: [u32; 6] = [16, 32, 48, 64, 128, 256];
/// Default multi-resolution `.ico` dimensions embedded when none are explicitly specified.
pub const DEFAULT_ICO_SIZES: [u32; 4] = [16, 32, 48, 256];

/// Supported output target formats for `/convert` (`FR-CNV-01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConvertFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
    Avif,
    Bmp,
    Tiff,
    Ico,
    Gif,
}

impl ConvertFormat {
    /// Canonical lowercase file extension (without leading dot) written to disk.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Ico => "ico",
            Self::Gif => "gif",
        }
    }

    /// Canonical lowercase format identifier matching `ImageInfo::format`.
    pub fn format_name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Ico => "ico",
            Self::Gif => "gif",
        }
    }

    /// Returns `true` when this target format preserves an alpha channel.
    pub fn supports_alpha(self) -> bool {
        !matches!(self, Self::Jpeg | Self::Bmp)
    }

    /// Returns `true` when this target format honors the lossy `quality` slider.
    pub fn supports_quality(self) -> bool {
        matches!(self, Self::Jpeg | Self::Webp | Self::Avif)
    }
}

/// Machine-readable non-fatal warnings emitted for converted items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConvertWarning {
    /// Input was an animated GIF; only frame 0 was converted (`v1.0` scope).
    AnimatedGifFirstFrameOnly,
    /// Input was a multi-page TIFF; only page 0 was converted (`v1.0` scope).
    MultiPageTiffFirstPageOnly,
}

/// Configuration payload for image format conversion (`FR-CNV-01..02`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConvertOptions {
    pub format: ConvertFormat,
    /// Lossy encoding quality (`1..=100`) used for JPEG, WebP, and AVIF targets.
    pub quality: u8,
    /// Enable lossless encoding for WebP output.
    pub lossless: bool,
    /// Strip EXIF/ICC metadata when converting to JPEG or PNG.
    pub strip_metadata: bool,
    /// Fill color composited behind transparent pixels when targeting JPEG or BMP.
    pub alpha_fill_color: RgbColor,
    /// Requested square frame sizes (subset of `16, 32, 48, 64, 128, 256`) for `.ico` output.
    pub ico_sizes: Vec<u32>,
    /// Optional filename suffix/pattern override (e.g., `""`, `"_converted"`, or `"{name}_web"`).
    pub suffix_pattern: Option<String>,
    /// Optional output collision policy override.
    pub conflict_policy: Option<ConflictPolicy>,
    /// Optional `ravif` encoder speed (`1..=10`; lower = slower/smaller).
    pub avif_speed: Option<u8>,
    /// Optional `oxipng` optimization preset (`0..=6`; higher = slower/smaller).
    pub png_optimization_level: Option<u8>,
    /// Preserve relative folder hierarchy when batch-converting dropped directories (`FR-CNV-03`).
    pub preserve_folder_structure: bool,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            format: ConvertFormat::Png,
            quality: DEFAULT_CONVERT_QUALITY,
            lossless: false,
            strip_metadata: false,
            alpha_fill_color: RgbColor::default(),
            ico_sizes: DEFAULT_ICO_SIZES.to_vec(),
            suffix_pattern: None,
            conflict_policy: None,
            avif_speed: None,
            png_optimization_level: None,
            preserve_folder_structure: false,
        }
    }
}

impl ConvertOptions {
    /// Creates options targeting `format` with default format-specific settings.
    pub fn for_format(format: ConvertFormat) -> Self {
        Self {
            format,
            ..Self::default()
        }
    }

    /// Returns validated `.ico` dimensions deduplicated and sorted ascending.
    pub fn normalized_ico_sizes(&self) -> Vec<u32> {
        let mut sizes = self.ico_sizes.clone();
        sizes.sort_unstable();
        sizes.dedup();
        sizes
    }

    /// Resolves effective `ravif` encoder speed (`1..=10`).
    pub fn effective_avif_speed(&self) -> u8 {
        self.avif_speed.unwrap_or(DEFAULT_AVIF_SPEED)
    }

    /// Resolves effective `oxipng` optimization level (`0..=6`).
    pub fn effective_png_level(&self) -> u8 {
        self.png_optimization_level
            .unwrap_or(DEFAULT_PNG_OPTIMIZATION_LEVEL)
    }

    /// Validates all option invariants and returns [`AppError::ErrValidation`] on invalid input.
    pub fn validate(&self) -> Result<(), AppError> {
        if !(MIN_CONVERT_QUALITY..=MAX_CONVERT_QUALITY).contains(&self.quality) {
            return Err(AppError::ErrValidation(format!(
                "quality must be between {MIN_CONVERT_QUALITY} and {MAX_CONVERT_QUALITY}, got {}",
                self.quality
            )));
        }

        if self.ico_sizes.is_empty() {
            return Err(AppError::ErrValidation(
                "ico_sizes must contain at least one icon dimension (16, 32, 48, 64, 128, or 256)"
                    .to_string(),
            ));
        }

        for &size in &self.ico_sizes {
            if !ALLOWED_ICO_SIZES.contains(&size) {
                return Err(AppError::ErrValidation(format!(
                    "ico_sizes contains unsupported dimension {size}; allowed sizes are 16, 32, 48, 64, 128, 256"
                )));
            }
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

        Ok(())
    }
}

/// Per-file result returned after converting an image to disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConvertItemResult {
    pub input_path: String,
    pub output_path: String,
    pub source_format: String,
    pub target_format: ConvertFormat,
    pub width: u32,
    pub height: u32,
    pub original_size_bytes: u64,
    pub output_size_bytes: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ico_sizes: Vec<u32>,
    pub skipped: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<ConvertWarning>,
}

/// Aggregate result serialized into `JobProgressEvent::result` for completed convert jobs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConvertBatchResult {
    pub processed_count: u64,
    pub skipped_count: u64,
    pub total_original_bytes: u64,
    pub total_output_bytes: u64,
    pub items: Vec<ConvertItemResult>,
}

impl ConvertBatchResult {
    /// Builds an aggregate batch summary from completed per-item conversion results.
    pub fn from_items(items: Vec<ConvertItemResult>) -> Self {
        let mut processed_count: u64 = 0;
        let mut skipped_count: u64 = 0;
        let mut total_original_bytes: u64 = 0;
        let mut total_output_bytes: u64 = 0;

        for item in &items {
            if item.skipped {
                skipped_count = skipped_count.saturating_add(1);
            } else {
                processed_count = processed_count.saturating_add(1);
                total_original_bytes =
                    total_original_bytes.saturating_add(item.original_size_bytes);
                total_output_bytes = total_output_bytes.saturating_add(item.output_size_bytes);
            }
        }

        Self {
            processed_count,
            skipped_count,
            total_original_bytes,
            total_output_bytes,
            items,
        }
    }
}

/// In-memory conversion result used for verification and disk commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertMemoryResult {
    pub bytes: Vec<u8>,
    pub source_format: String,
    pub target_format: ConvertFormat,
    pub width: u32,
    pub height: u32,
    pub original_size_bytes: u64,
    pub output_size_bytes: u64,
    pub ico_sizes: Vec<u32>,
    pub warnings: Vec<ConvertWarning>,
}
