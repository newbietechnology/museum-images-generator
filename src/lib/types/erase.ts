import type { ExecutionProvider } from "./settings";

/**
 * Shared TypeScript types for the Erase Object mask editor (`MaskEditorToolbar`,
 * `MaskEditor`) and `/remove-object` workspace mirroring
 * `src-tauri/src/features/erase_object/dto.rs`.
 */

export type MaskToolMode = "brush" | "eraser";

export interface CursorRingSpec {
  diameterPx: number;
  innerStroke: string;
  innerStrokeWidth: number;
  outerStroke: string;
  outerStrokeWidth: number;
  fill: string;
  dash: readonly number[];
  showCenterDot: boolean;
}

export interface Point2D {
  x: number;
  y: number;
}

export interface StageTransform {
  scale: number;
  x: number;
  y: number;
}

/** Single vector brush/eraser stroke or rectangular area selection stored in 1:1 image coordinates. */
export interface MaskStroke {
  id: string;
  mode: MaskToolMode;
  size: number;
  /** Flat `[x0, y0, x1, y1, ...]` coordinates for strokes, or `[x, y, width, height]` for `shape: "rect"`. */
  points: readonly number[];
  shape?: "stroke" | "rect";
}

export type InpaintModelProfile = "mi_gan" | "la_ma";

export type EraseOutputFormat = "png" | "webp" | "jpeg";

export const ERASE_OUTPUT_FORMATS: readonly EraseOutputFormat[] = [
  "png",
  "webp",
  "jpeg",
] as const;

export const ERASE_SUPPORTED_EXTENSIONS: readonly string[] = [
  "png",
  "jpg",
  "jpeg",
  "webp",
  "bmp",
  "tif",
  "tiff",
  "gif",
] as const;

export const ERASE_SUPPORTED_FORMAT_LABELS =
  "PNG, JPG, WebP, BMP, TIFF, GIF" as const;

export const DEFAULT_ERASE_MODEL_ID = "migan";
export const LAMA_MODEL_ID = "lama";
export const MIN_ERASE_QUALITY = 1;
export const MAX_ERASE_QUALITY = 100;
export const DEFAULT_ERASE_QUALITY = 90;
export const LARGE_MASK_WARNING_RATIO = 0.5;

export interface EraseOptions {
  model_id: string | null;
  output_format: EraseOutputFormat;
  quality: number;
  lossless: boolean;
}

export interface MaskRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type EraseWarning =
  | { code: "cpu_fallback"; reason: string }
  | { code: "large_mask_for_mi_gan"; coverage_ratio: number }
  | { code: "animated_gif_first_frame_only" }
  | { code: "multi_page_tiff_first_page_only" };

export interface EraseItemResult {
  input_path: string;
  output_path: string | null;
  model_id: string;
  model_profile: InpaintModelProfile;
  active_provider: ExecutionProvider;
  fallback_to_cpu: boolean;
  source_format: string;
  output_format: EraseOutputFormat;
  width: number;
  height: number;
  has_alpha: boolean;
  mask_coverage: number;
  crop_rect: MaskRect;
  original_size_bytes: number;
  output_size_bytes: number;
  skipped: boolean;
  warnings: EraseWarning[];
}

export interface MaskExportResult {
  dataUrl: string;
  width: number;
  height: number;
  erasedPixelCount: number;
  coverageRatio: number;
  isEmpty: boolean;
  bounds?: MaskRect | null;
}

/** Immutable snapshot in the unified brush-stroke + multi-pass inpaint history stack. */
export interface ErasePassSnapshot {
  imagePath: string;
  previewSrc: string;
  strokes: readonly MaskStroke[];
  passIndex: number;
  resultMeta?: EraseItemResult;
}

export interface EraseHistoryState {
  entries: readonly ErasePassSnapshot[];
  index: number;
}
