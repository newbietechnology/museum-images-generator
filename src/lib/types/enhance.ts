import type { ExecutionProvider } from "$lib/types/settings";

/**
 * Shared TypeScript types for the Upscale / Enhance tool (`/enhance`, `FR-UP-01..04`).
 * Mirrors `src-tauri/src/features/upscale/dto.rs`.
 */

export type UpscaleFactor = 2 | 4 | 6 | 8 | 10;

export type UpscaleGuardTier = "none" | "warn" | "confirm";

export type UpscaleOutputFormat = "png" | "webp" | "jpeg";

export type UpscaleModelProfile =
  | "general_x4v3"
  | "x4_plus"
  | "x4_plus_anime_6b";

export type UpscaleWarning =
  | "direct_ml_fallback_to_cpu"
  | "tile_size_halved_on_vram_oom"
  | "animated_gif_first_frame_only"
  | "multi_page_tiff_first_page_only";

export const UPSCALE_OUTPUT_FORMATS: readonly UpscaleOutputFormat[] = [
  "png",
  "webp",
  "jpeg",
];

export const UPSCALE_SUPPORTED_EXTENSIONS: readonly string[] = [
  "png",
  "jpg",
  "jpeg",
  "webp",
  "bmp",
  "tiff",
  "tif",
  "gif",
  "avif",
];

export const UPSCALE_SUPPORTED_FORMAT_LABELS =
  "PNG, JPG, WebP, BMP, TIFF, GIF, AVIF";

export const DEFAULT_UPSCALE_MODEL_ID = "realesr-general-x4v3";
export const UPSCALE_MAX_OUTPUT_DIM_PX = 16_384;
export const UPSCALE_WEBP_MAX_OUTPUT_DIM_PX = 16_383;
export const MIN_UPSCALE_QUALITY = 1;
export const MAX_UPSCALE_QUALITY = 100;
export const DEFAULT_UPSCALE_QUALITY = 90;

export interface UpscaleSizeGuardEvaluation {
  tier: UpscaleGuardTier;
  sourceWidth: number;
  sourceHeight: number;
  outputWidth: number;
  outputHeight: number;
  estimatedTiles: number;
  canDowngradeTo2x: boolean;
}

export interface UpscaleOptions {
  scale: UpscaleFactor;
  model_id: string | null;
  output_format: UpscaleOutputFormat;
  quality: number;
  lossless: boolean;
}

export interface UpscaleItemResult {
  input_path: string;
  output_path?: string | null;
  scale: string;
  has_alpha: boolean;
  model_id: string;
  model_profile: UpscaleModelProfile;
  active_provider: ExecutionProvider;
  fallback_to_cpu: boolean;
  source_format: string;
  output_format: UpscaleOutputFormat;
  source_width: number;
  source_height: number;
  output_width: number;
  output_height: number;
  tile_count: number;
  tile_size_used: number;
  tile_pad_used: number;
  original_size_bytes: number;
  output_size_bytes: number;
  skipped: boolean;
  warnings?: UpscaleWarning[];
}

export interface UpscaleTileProgressInfo {
  current: number;
  total: number;
}
