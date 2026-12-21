import type { RgbColor } from "$lib/types/ipc";
import type { ConflictPolicy } from "$lib/types/settings";

/**
 * TypeScript DTOs mirroring `src-tauri/src/features/convert/dto.rs`.
 */

export type { RgbColor };

export const MIN_CONVERT_QUALITY = 1;
export const MAX_CONVERT_QUALITY = 100;
export const DEFAULT_CONVERT_QUALITY = 85;

export const ALLOWED_ICO_SIZES = [16, 32, 48, 64, 128, 256] as const;
export const DEFAULT_ICO_SIZES = [16, 32, 48, 256] as const;

export type IcoSize = (typeof ALLOWED_ICO_SIZES)[number];

export const CONVERT_FORMATS = [
  "png",
  "jpeg",
  "webp",
  "avif",
  "bmp",
  "tiff",
  "ico",
  "gif",
] as const;

export type ConvertFormat = (typeof CONVERT_FORMATS)[number];

export type ConvertWarning =
  | "animated_gif_first_frame_only"
  | "multi_page_tiff_first_page_only";

export interface ConvertOptions {
  format: ConvertFormat;
  quality: number;
  lossless: boolean;
  strip_metadata: boolean;
  alpha_fill_color: RgbColor;
  ico_sizes: number[];
  keep_folder_tree: boolean;
  suffix_pattern?: string | null;
  conflict_policy?: ConflictPolicy | null;
  avif_speed?: number | null;
  png_optimization_level?: number | null;
}

export interface ConvertItemResult {
  input_path: string;
  output_path: string;
  source_format: string;
  target_format: ConvertFormat;
  width: number;
  height: number;
  original_size_bytes: number;
  output_size_bytes: number;
  ico_sizes?: number[];
  skipped: boolean;
  warnings?: ConvertWarning[];
}

export interface ConvertBatchResult {
  processed_count: number;
  skipped_count: number;
  total_original_bytes: number;
  total_output_bytes: number;
  items: ConvertItemResult[];
}
