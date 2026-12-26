use crate::model::error::AppError;
pub use crate::model::image::RgbColor;
use crate::model::provider::ExecutionProvider;
use crate::model::settings::ConflictPolicy;
use crate::utils::path::{MAX_FILENAME_SUFFIX_LEN, is_valid_filename_suffix};
use serde::{Deserialize, Serialize};

/// Curated catalog model ID for the default `BiRefNet-lite` (MIT) segmentation model.
pub const BIREFNET_LITE_MODEL_ID: &str = "birefnet-lite";

/// Curated catalog model ID for the lightweight `IS-Net` (Apache-2.0) segmentation model.
pub const ISNET_GENERAL_MODEL_ID: &str = "isnet-general-use";

/// Fallback model ID used when no default `remove_bg` model is configured.
pub const DEFAULT_REMOVE_BG_MODEL_ID: &str = BIREFNET_LITE_MODEL_ID;

/// Minimum allowed lossy encoding quality (`1..=100`) for WebP / JPEG outputs.
pub const MIN_REMOVE_BG_QUALITY: u8 = 1;

/// Maximum allowed lossy encoding quality (`1..=100`) for WebP / JPEG outputs.
pub const MAX_REMOVE_BG_QUALITY: u8 = 100;

/// Default lossy encoding quality for WebP / JPEG outputs.
pub const DEFAULT_REMOVE_BG_QUALITY: u8 = 90;

/// Maximum `oxipng` optimization preset (`0..=6`) for PNG outputs.
pub const MAX_PNG_OPTIMIZATION_LEVEL: u8 = 6;

/// Default `oxipng` optimization preset for PNG outputs.
pub const DEFAULT_PNG_OPTIMIZATION_LEVEL: u8 = 2;

/// Maximum edge feathering blur radius in pixels (`0..=20`, `FR-RB-04`).
pub const MAX_EDGE_FEATHER_PX: u8 = 20;

/// Default edge feathering blur radius in pixels (`0` = disabled).
pub const DEFAULT_EDGE_FEATHER_PX: u8 = 0;

/// Supported local ONNX segmentation model families for Remove Background (`FR-RB-01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoveBgModelProfile {
    /// `BiRefNet-lite` (MIT) — high-accuracy default segmentation model.
    #[default]
    BiRefNetLite,
    /// `IS-Net` (`isnet-general-use`, Apache-2.0) — fast lightweight fallback model.
    IsNet,
}

impl RemoveBgModelProfile {
    /// Infers the segmentation model profile from a model ID or filename.
    pub fn from_model_id(model_id: &str) -> Self {
        let lower = model_id.trim().to_ascii_lowercase();
        if lower.contains("isnet") || lower.contains("is-net") || lower.contains("is_net") {
            Self::IsNet
        } else {
            Self::BiRefNetLite
        }
    }

    /// Returns the default curated catalog model ID for this profile.
    pub fn default_model_id(self) -> &'static str {
        match self {
            Self::BiRefNetLite => BIREFNET_LITE_MODEL_ID,
            Self::IsNet => ISNET_GENERAL_MODEL_ID,
        }
    }
}

/// Output background compositing strategy (`FR-RB-02`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum RemoveBgBackgroundMode {
    /// Keep segmented foreground with straight alpha transparency (PNG / WebP).
    #[default]
    Transparent,
    /// Composite foreground smoothly over a solid RGB color (e.g., `#FFFFFF`).
    SolidColor { color: RgbColor },
    /// Composite foreground smoothly over a custom background image scaled cover-fit (centered).
    CustomImage { path: String },
}

/// Supported export formats for Remove Background outputs (`FR-RB-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoveBgOutputFormat {
    #[default]
    Png,
    Webp,
    Jpeg,
}

impl RemoveBgOutputFormat {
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

    /// Returns `true` when this output format supports an alpha transparency channel.
    pub fn supports_alpha(self) -> bool {
        matches!(self, Self::Png | Self::Webp)
    }
}

/// Non-fatal warnings surfaced on Remove Background items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoveBgWarning {
    /// DirectML GPU initialization or runtime execution failed; inference completed on CPU EP.
    DirectMlFallbackToCpu,
    /// Input was an animated GIF; only frame 0 was processed (`v1.0` scope).
    AnimatedGifFirstFrameOnly,
    /// Input was a multi-page TIFF; only page 0 was processed (`v1.0` scope).
    MultiPageTiffFirstPageOnly,
}

/// Configuration options for single or batch Remove Background execution (`FR-RB-01..03`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoveBgOptions {
    /// Optional explicit model ID (defaults to active `remove_bg` model in settings/manifest).
    pub model_id: Option<String>,
    /// Optional explicit model profile override (defaults to inference from resolved `model_id`).
    pub model_profile: Option<RemoveBgModelProfile>,
    /// Output background compositing mode (transparent, solid color, or custom image).
    pub background: RemoveBgBackgroundMode,
    /// Output image encoding format (`png`, `webp`, or `jpeg` for opaque backgrounds).
    pub output_format: RemoveBgOutputFormat,
    /// Lossy encoding quality (`1..=100`) used for lossy WebP and JPEG outputs.
    pub quality: u8,
    /// Enable lossless encoding when targeting WebP output.
    pub lossless: bool,
    /// Optional `oxipng` optimization preset (`0..=6`) when targeting PNG output.
    pub png_optimization_level: Option<u8>,
    /// Optional filename suffix/pattern override (e.g., `""`, `"_nobg"`, or `"{name}_cutout"`).
    pub suffix_pattern: Option<String>,
    /// Optional output collision policy override.
    pub conflict_policy: Option<ConflictPolicy>,
    /// Preserve relative folder hierarchy when batch-processing dropped directories (`FR-RB-03`).
    pub preserve_folder_structure: bool,
    /// Optional edge feathering softness radius in pixels (`0..=20`, `0` = off, `FR-RB-04`).
    pub edge_feather_px: u8,
    /// Enable foreground color decontamination along semi-transparent edges to reduce color fringe (`FR-RB-04`).
    pub edge_decontaminate: bool,
}

impl Default for RemoveBgOptions {
    fn default() -> Self {
        Self {
            model_id: None,
            model_profile: None,
            background: RemoveBgBackgroundMode::Transparent,
            output_format: RemoveBgOutputFormat::Png,
            quality: DEFAULT_REMOVE_BG_QUALITY,
            lossless: false,
            png_optimization_level: None,
            suffix_pattern: None,
            conflict_policy: None,
            preserve_folder_structure: false,
            edge_feather_px: DEFAULT_EDGE_FEATHER_PX,
            edge_decontaminate: false,
        }
    }
}

impl RemoveBgOptions {
    /// Resolves effective `oxipng` preset optimization level (`0..=6`).
    pub fn effective_png_level(&self) -> u8 {
        self.png_optimization_level
            .unwrap_or(DEFAULT_PNG_OPTIMIZATION_LEVEL)
    }

    /// Validates all option invariants and returns [`AppError::ErrValidation`] on invalid input.
    pub fn validate(&self) -> Result<(), AppError> {
        if !(MIN_REMOVE_BG_QUALITY..=MAX_REMOVE_BG_QUALITY).contains(&self.quality) {
            return Err(AppError::ErrValidation(format!(
                "quality must be between {MIN_REMOVE_BG_QUALITY} and {MAX_REMOVE_BG_QUALITY}, got {}",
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

        match &self.background {
            RemoveBgBackgroundMode::Transparent => {
                if !self.output_format.supports_alpha() {
                    return Err(AppError::ErrValidation(
                        "Transparent background mode requires PNG or WebP output format; JPEG does not support alpha transparency".to_string(),
                    ));
                }
            }
            RemoveBgBackgroundMode::SolidColor { .. } => {}
            RemoveBgBackgroundMode::CustomImage { path } => {
                let trimmed = path.trim();
                if trimmed.is_empty() {
                    return Err(AppError::ErrValidation(
                        "Custom background image path must not be empty".to_string(),
                    ));
                }
                if trimmed.contains('\0') {
                    return Err(AppError::ErrValidation(
                        "Custom background image path contains an invalid null byte".to_string(),
                    ));
                }
            }
        }

        if self.edge_feather_px > MAX_EDGE_FEATHER_PX {
            return Err(AppError::ErrValidation(format!(
                "edge_feather_px must be between 0 and {MAX_EDGE_FEATHER_PX}, got {}",
                self.edge_feather_px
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

/// Full-resolution 8-bit alpha segmentation mask (`0` = background, `255` = foreground).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveBgMask {
    width: u32,
    height: u32,
    alpha: Vec<u8>,
}

impl RemoveBgMask {
    /// Creates a validated mask from a row-major `width * height` byte buffer.
    pub fn from_alpha(width: u32, height: u32, alpha: Vec<u8>) -> Result<Self, AppError> {
        if width == 0 || height == 0 {
            return Err(AppError::ErrValidation(
                "Segmentation mask dimensions must be non-zero".to_string(),
            ));
        }
        let expected_len = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| {
                AppError::ErrValidation("Segmentation mask dimensions overflowed".to_string())
            })?;
        if alpha.len() != expected_len {
            return Err(AppError::ErrValidation(format!(
                "Segmentation mask buffer length {} does not match {}x{} ({expected_len})",
                alpha.len(),
                width,
                height
            )));
        }

        Ok(Self {
            width,
            height,
            alpha,
        })
    }

    /// Creates a validated mask from normalized `[0.0, 1.0]` probabilities.
    pub fn from_probabilities(
        width: u32,
        height: u32,
        probabilities: &[f32],
    ) -> Result<Self, AppError> {
        let alpha: Vec<u8> = probabilities
            .iter()
            .map(|&p| {
                let clamped = if p.is_finite() {
                    p.clamp(0.0, 1.0)
                } else if p.is_sign_positive() && p.is_infinite() {
                    1.0
                } else {
                    0.0
                };
                (clamped * 255.0).round() as u8
            })
            .collect();

        Self::from_alpha(width, height, alpha)
    }

    /// Mask width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Mask height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Row-major alpha bytes (`0..=255`).
    pub fn alpha(&self) -> &[u8] {
        &self.alpha
    }

    /// Returns the alpha value at `(x, y)` or `None` if out of bounds.
    pub fn alpha_at(&self, x: u32, y: u32) -> Option<u8> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        self.alpha.get(idx).copied()
    }

    /// Returns `true` when every pixel in the mask is completely transparent (`0`).
    pub fn is_all_background(&self) -> bool {
        self.alpha.iter().all(|&a| a == 0)
    }

    /// Returns `true` when every pixel in the mask is completely opaque (`255`).
    pub fn is_all_foreground(&self) -> bool {
        self.alpha.iter().all(|&a| a == 255)
    }
}

/// In-memory background removal result before writing to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveBgMemoryResult {
    pub bytes: Vec<u8>,
    pub mask: RemoveBgMask,
    pub model_id: String,
    pub model_profile: RemoveBgModelProfile,
    pub active_provider: ExecutionProvider,
    pub fallback_to_cpu: bool,
    pub source_format: String,
    pub output_format: RemoveBgOutputFormat,
    pub width: u32,
    pub height: u32,
    pub original_size_bytes: u64,
    pub output_size_bytes: u64,
    pub warnings: Vec<RemoveBgWarning>,
}

/// Per-file result returned after running Remove Background on one image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveBgItemResult {
    pub input_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_provider: Option<ExecutionProvider>,
    pub fallback_to_cpu: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_format: Option<String>,
    pub output_format: RemoveBgOutputFormat,
    pub width: u32,
    pub height: u32,
    pub original_size_bytes: u64,
    pub output_size_bytes: u64,
    pub skipped: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<RemoveBgWarning>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

/// Aggregate result serialized into `JobProgressEvent::result` for completed Remove BG jobs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveBgBatchResult {
    pub processed_count: u64,
    pub skipped_count: u64,
    pub failed_count: u64,
    pub fallback_to_cpu: bool,
    pub total_original_bytes: u64,
    pub total_output_bytes: u64,
    pub items: Vec<RemoveBgItemResult>,
}

impl RemoveBgBatchResult {
    /// Builds an aggregate batch summary from completed/skipped/failed item results.
    pub fn from_items(items: Vec<RemoveBgItemResult>) -> Self {
        let mut processed_count: u64 = 0;
        let mut skipped_count: u64 = 0;
        let mut failed_count: u64 = 0;
        let mut fallback_to_cpu = false;
        let mut total_original_bytes: u64 = 0;
        let mut total_output_bytes: u64 = 0;

        for item in &items {
            if item.fallback_to_cpu {
                fallback_to_cpu = true;
            }
            if item.error_code.is_some() {
                failed_count = failed_count.saturating_add(1);
            } else if item.skipped {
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
            failed_count,
            fallback_to_cpu,
            total_original_bytes,
            total_output_bytes,
            items,
        }
    }
}
