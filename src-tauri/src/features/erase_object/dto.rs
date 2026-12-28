use crate::model::error::AppError;
use crate::model::provider::ExecutionProvider;
use crate::model::settings::ConflictPolicy;
use crate::utils::path::{MAX_FILENAME_SUFFIX_LEN, is_valid_filename_suffix};
use image::{DynamicImage, GrayImage};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Curated catalog model ID for the default `MI-GAN` (MIT) inpainting model.
pub const MIGAN_MODEL_ID: &str = "migan";

/// Curated catalog model ID for the quality `LaMa` (Apache-2.0) inpainting model.
pub const LAMA_MODEL_ID: &str = "lama";

/// Fallback model ID used when no default `erase_object` model is configured.
pub const DEFAULT_ERASE_MODEL_ID: &str = MIGAN_MODEL_ID;

/// Default square patch size for `MI-GAN` inpainting (`512x512`).
pub const DEFAULT_MIGAN_PATCH_SIZE: u32 = 512;

/// Default fixed square resolution for static `LaMa` ONNX exports (`512x512`).
pub const DEFAULT_LAMA_FIXED_SIZE: u32 = 512;

/// Spatial alignment divisor required by dynamic `LaMa` ONNX models (`FR-ER-02`).
pub const LAMA_SIZE_MULTIPLE: u32 = 8;

/// Memory-safe maximum working edge for dynamic `LaMa` inference on 8 GB laptops.
pub const MAX_LAMA_INFERENCE_DIM: u32 = 2048;

/// Default morphological mask dilation radius in pixels before feathering.
pub const DEFAULT_MASK_DILATE_PX: u8 = 4;

/// Maximum allowed mask dilation radius in pixels.
pub const MAX_MASK_DILATE_PX: u8 = 32;

/// Default Gaussian feathering radius in pixels for seamless patch compositing.
pub const DEFAULT_MASK_FEATHER_PX: u8 = 4;

/// Maximum allowed Gaussian feathering radius in pixels.
pub const MAX_MASK_FEATHER_PX: u8 = 32;

/// Mask coverage threshold above which `MI-GAN` emits a warning suggesting `LaMa`.
pub const LARGE_MASK_WARNING_RATIO: f32 = 0.50;

/// Minimum allowed lossy encoding quality (`1..=100`) for WebP / JPEG outputs.
pub const MIN_ERASE_QUALITY: u8 = 1;

/// Maximum allowed lossy encoding quality (`1..=100`) for WebP / JPEG outputs.
pub const MAX_ERASE_QUALITY: u8 = 100;

/// Default lossy encoding quality for WebP / JPEG outputs.
pub const DEFAULT_ERASE_QUALITY: u8 = 90;

/// Maximum `oxipng` optimization preset (`0..=6`) for PNG outputs.
pub const MAX_PNG_OPTIMIZATION_LEVEL: u8 = 6;

/// Default `oxipng` optimization preset for PNG outputs.
pub const DEFAULT_PNG_OPTIMIZATION_LEVEL: u8 = 2;

/// Binary mask threshold (`>= 128` means erase, `< 128` means keep).
pub const MASK_BINARY_THRESHOLD: u8 = 128;

/// Maximum allowed decoded PNG mask payload size (`16 MiB`) for inline Base64 IPC transport.
pub const MAX_MASK_PNG_BYTES: usize = 16 * 1024 * 1024;

/// Source of a 1:1 source-resolution binary mask passed via `JobPayload.options`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EraseMaskSource {
    /// Path to a grayscale or transparent-alpha PNG/image mask file on disk.
    Path(PathBuf),
    /// Standard RFC 4648 Base64-encoded PNG (with optional `data:image/png;base64,` prefix).
    PngBase64(String),
}

/// Job-level payload options deserialized from `JobPayload.options` for `JobKind::Inpaint`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EraseJobOptions {
    #[serde(flatten)]
    pub erase: EraseOptions,
    pub mask_path: Option<String>,
    pub mask_png_base64: Option<String>,
}

impl EraseJobOptions {
    /// Validates `EraseOptions` and extracts the single mutually-exclusive [`EraseMaskSource`].
    pub fn resolve_mask_source(&self) -> Result<EraseMaskSource, AppError> {
        self.erase.validate()?;

        let path = self
            .mask_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let base64 = self
            .mask_png_base64
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        match (path, base64) {
            (Some(_), Some(_)) => Err(AppError::ErrValidation(
                "Specify either mask_path or mask_png_base64, not both".to_string(),
            )),
            (Some(p), None) => Ok(EraseMaskSource::Path(PathBuf::from(p))),
            (None, Some(b64)) => Ok(EraseMaskSource::PngBase64(b64.to_string())),
            (None, None) => Err(AppError::ErrValidation(
                "Erase Object job requires either mask_path or mask_png_base64".to_string(),
            )),
        }
    }
}

/// Supported local ONNX inpainting model families (`FR-ER-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InpaintModelProfile {
    /// Lightweight `MI-GAN` (MIT) crop-context inpainting.
    #[default]
    MiGan,
    /// High-quality `LaMa` (Apache-2.0) large-mask inpainting.
    LaMa,
}

impl InpaintModelProfile {
    /// Infers the inpainting model profile from a catalog or imported model ID.
    pub fn from_model_id(model_id: &str) -> Self {
        let lower = model_id.trim().to_ascii_lowercase();
        if lower.contains("lama") {
            Self::LaMa
        } else {
            Self::MiGan
        }
    }

    /// Returns the default curated catalog model ID for this profile.
    pub fn default_model_id(self) -> &'static str {
        match self {
            Self::MiGan => MIGAN_MODEL_ID,
            Self::LaMa => LAMA_MODEL_ID,
        }
    }

    /// Returns the OSI-permissive license string for this model family.
    pub fn license(self) -> &'static str {
        match self {
            Self::MiGan => "MIT",
            Self::LaMa => "Apache-2.0",
        }
    }
}

/// Output image format for Erase Object results (`FR-ER-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EraseOutputFormat {
    #[default]
    Png,
    Webp,
    Jpeg,
}

impl EraseOutputFormat {
    /// Canonical file extension (without leading dot).
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Jpeg => "jpg",
        }
    }

    /// Canonical format display name.
    pub fn format_name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Webp => "webp",
            Self::Jpeg => "jpeg",
        }
    }
}

/// Non-fatal warnings returned alongside an Erase Object result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum EraseWarning {
    CpuFallback { reason: String },
    LargeMaskForMiGan { coverage_ratio: f32 },
    AnimatedGifFirstFrameOnly,
    MultiPageTiffFirstPageOnly,
}

/// Pixel-aligned axis-aligned rectangle within source image coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaskRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Source-resolution binary mask (`0 = keep`, `255 = erase`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EraseMask {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl EraseMask {
    /// Constructs a validated binary mask by thresholding luma bytes at `>= 128`.
    pub fn from_luma_bytes(width: u32, height: u32, bytes: Vec<u8>) -> Result<Self, AppError> {
        if width == 0 || height == 0 {
            return Err(AppError::ErrValidation(
                "Erase mask dimensions must be non-zero".to_string(),
            ));
        }
        let expected_len = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| {
                AppError::ErrValidation("Erase mask dimensions overflowed".to_string())
            })?;
        if bytes.len() != expected_len {
            return Err(AppError::ErrValidation(format!(
                "Erase mask buffer length {} does not match {}x{} ({expected_len})",
                bytes.len(),
                width,
                height
            )));
        }

        let pixels = bytes
            .into_iter()
            .map(|v| if v >= MASK_BINARY_THRESHOLD { 255 } else { 0 })
            .collect();

        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Constructs a binary mask from a [`GrayImage`].
    pub fn from_gray_image(image: &GrayImage) -> Result<Self, AppError> {
        Self::from_luma_bytes(image.width(), image.height(), image.as_raw().clone())
    }

    /// Constructs a binary mask from a [`DynamicImage`].
    ///
    /// Uses the alpha channel when the image has non-uniform transparency (e.g. a painted Konva
    /// transparent PNG overlay), and falls back to grayscale luma otherwise.
    pub fn from_dynamic_image(image: &DynamicImage) -> Result<Self, AppError> {
        if image.color().has_alpha() {
            let rgba_owned;
            let rgba = if let Some(borrowed) = image.as_rgba8() {
                borrowed
            } else {
                rgba_owned = image.to_rgba8();
                &rgba_owned
            };
            if rgba.pixels().any(|p| p.0[3] < 255) {
                let alpha_bytes: Vec<u8> = rgba.pixels().map(|p| p.0[3]).collect();
                return Self::from_luma_bytes(rgba.width(), rgba.height(), alpha_bytes);
            }
        }
        if let Some(gray) = image.as_luma8() {
            return Self::from_gray_image(gray);
        }
        let gray = image.to_luma8();
        Self::from_gray_image(&gray)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Returns a [`GrayImage`] view of the binary mask (`0` or `255`).
    pub fn to_gray_image(&self) -> Result<GrayImage, AppError> {
        GrayImage::from_raw(self.width, self.height, self.pixels.clone()).ok_or_else(|| {
            AppError::ErrImageDecode("Failed to construct grayscale erase mask".to_string())
        })
    }

    /// Extracts only `rect` from the binary mask into a cropped [`GrayImage`] without cloning
    /// the full-resolution mask buffer.
    pub fn crop_gray_image(&self, rect: MaskRect) -> Result<GrayImage, AppError> {
        if rect.width == 0
            || rect.height == 0
            || rect.x.saturating_add(rect.width) > self.width
            || rect.y.saturating_add(rect.height) > self.height
        {
            return Err(AppError::ErrValidation(
                "Mask crop rectangle exceeds mask dimensions".to_string(),
            ));
        }

        let src_w = self.width as usize;
        let dst_w = rect.width as usize;
        let dst_h = rect.height as usize;
        let mut out = Vec::with_capacity(dst_w.saturating_mul(dst_h));
        for row in 0..dst_h {
            let start = (rect.y as usize + row) * src_w + rect.x as usize;
            out.extend_from_slice(&self.pixels[start..start + dst_w]);
        }

        GrayImage::from_raw(rect.width, rect.height, out).ok_or_else(|| {
            AppError::ErrImageDecode("Failed to construct cropped grayscale erase mask".to_string())
        })
    }

    /// Returns the number of pixels marked for erasure (`255`).
    pub fn erased_pixel_count(&self) -> usize {
        self.pixels.iter().filter(|&&p| p != 0).count()
    }

    /// Returns `true` when zero pixels are marked for erasure.
    pub fn is_empty(&self) -> bool {
        self.erased_pixel_count() == 0
    }

    /// Returns the fraction of total pixels marked for erasure in `[0.0, 1.0]`.
    pub fn coverage_ratio(&self) -> f32 {
        let total = self.pixels.len();
        if total == 0 {
            return 0.0;
        }
        self.erased_pixel_count() as f32 / total as f32
    }

    /// Computes the tight axis-aligned bounding box around erased pixels, or `None` if empty.
    pub fn bounding_box(&self) -> Option<MaskRect> {
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0_u32;
        let mut max_y = 0_u32;
        let mut found = false;

        let width = self.width as usize;
        for (idx, &p) in self.pixels.iter().enumerate() {
            if p != 0 {
                let x = (idx % width) as u32;
                let y = (idx / width) as u32;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                found = true;
            }
        }

        if !found {
            return None;
        }

        Some(MaskRect {
            x: min_x,
            y: min_y,
            width: max_x - min_x + 1,
            height: max_y - min_y + 1,
        })
    }
}

/// Options controlling local ONNX object removal / inpainting (`FR-ER-02`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EraseOptions {
    pub model_id: Option<String>,
    pub model_profile: Option<InpaintModelProfile>,
    pub output_format: EraseOutputFormat,
    pub quality: u8,
    pub lossless: bool,
    pub png_optimization_level: Option<u8>,
    pub mask_dilate_px: u8,
    pub mask_feather_px: u8,
    pub crop_context_margin_px: Option<u32>,
    pub suffix_pattern: Option<String>,
    pub conflict_policy: Option<ConflictPolicy>,
}

impl Default for EraseOptions {
    fn default() -> Self {
        Self {
            model_id: None,
            model_profile: None,
            output_format: EraseOutputFormat::Png,
            quality: DEFAULT_ERASE_QUALITY,
            lossless: false,
            png_optimization_level: None,
            mask_dilate_px: DEFAULT_MASK_DILATE_PX,
            mask_feather_px: DEFAULT_MASK_FEATHER_PX,
            crop_context_margin_px: None,
            suffix_pattern: None,
            conflict_policy: None,
        }
    }
}

impl EraseOptions {
    /// Validates all option ranges and suffix syntax before inference or I/O.
    pub fn validate(&self) -> Result<(), AppError> {
        if !(MIN_ERASE_QUALITY..=MAX_ERASE_QUALITY).contains(&self.quality) {
            return Err(AppError::ErrValidation(format!(
                "quality must be between {MIN_ERASE_QUALITY} and {MAX_ERASE_QUALITY}, got {}",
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
        if self.mask_dilate_px > MAX_MASK_DILATE_PX {
            return Err(AppError::ErrValidation(format!(
                "mask_dilate_px must be between 0 and {MAX_MASK_DILATE_PX}, got {}",
                self.mask_dilate_px
            )));
        }
        if self.mask_feather_px > MAX_MASK_FEATHER_PX {
            return Err(AppError::ErrValidation(format!(
                "mask_feather_px must be between 0 and {MAX_MASK_FEATHER_PX}, got {}",
                self.mask_feather_px
            )));
        }
        if let Some(ref model_id) = self.model_id
            && model_id.trim().is_empty()
        {
            return Err(AppError::ErrValidation(
                "model_id must not be empty when specified".to_string(),
            ));
        }
        if let Some(ref suffix) = self.suffix_pattern
            && !is_valid_filename_suffix(suffix)
        {
            return Err(AppError::ErrValidation(format!(
                "Invalid filename suffix pattern (max {MAX_FILENAME_SUFFIX_LEN} chars, no path separators)"
            )));
        }
        Ok(())
    }

    /// Returns the effective `oxipng` optimization preset (`0..=6`).
    pub fn effective_png_level(&self) -> u8 {
        self.png_optimization_level
            .unwrap_or(DEFAULT_PNG_OPTIMIZATION_LEVEL)
            .min(MAX_PNG_OPTIMIZATION_LEVEL)
    }
}

/// In-memory encoded output produced by `erase_image_to_memory`.
#[derive(Debug, Clone, PartialEq)]
pub struct EraseMemoryResult {
    pub bytes: Vec<u8>,
    pub model_id: String,
    pub model_profile: InpaintModelProfile,
    pub active_provider: ExecutionProvider,
    pub fallback_to_cpu: bool,
    pub source_format: String,
    pub output_format: EraseOutputFormat,
    pub width: u32,
    pub height: u32,
    pub has_alpha: bool,
    pub mask_coverage: f32,
    pub crop_rect: MaskRect,
    pub original_size_bytes: u64,
    pub output_size_bytes: u64,
    pub warnings: Vec<EraseWarning>,
}

/// Persisted output metadata returned by `erase_image`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EraseItemResult {
    pub input_path: String,
    pub output_path: Option<String>,
    pub model_id: String,
    pub model_profile: InpaintModelProfile,
    pub active_provider: ExecutionProvider,
    pub fallback_to_cpu: bool,
    pub source_format: String,
    pub output_format: EraseOutputFormat,
    pub width: u32,
    pub height: u32,
    pub has_alpha: bool,
    pub mask_coverage: f32,
    pub crop_rect: MaskRect,
    pub original_size_bytes: u64,
    pub output_size_bytes: u64,
    pub skipped: bool,
    pub warnings: Vec<EraseWarning>,
}
