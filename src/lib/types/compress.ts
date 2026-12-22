import type { RgbColor } from "$lib/types/ipc";
import type { ConflictPolicy } from "$lib/types/settings";

export type { RgbColor };

/**
 * TypeScript DTOs mirroring `src-tauri/src/features/compress/dto.rs`.
 */

export const MIN_COMPRESS_QUALITY = 1;
export const MAX_COMPRESS_QUALITY = 100;
export const BALANCED_DEFAULT_QUALITY = 80;
export const MAX_COMPRESSION_DEFAULT_QUALITY = 60;
export const DEFAULT_COMPRESS_SUFFIX = "_compressed";

export type CompressFormat = "auto" | "jpeg" | "png" | "webp" | "avif";

export type ResolvedCompressFormat = "jpeg" | "png" | "webp" | "avif";

export type CompressPreset =
  | "balanced"
  | "max_compression"
  | "lossless"
  | "custom";

export type CompressWarning =
  | "output_larger_than_original"
  | "animated_gif_first_frame_only"
  | "lossless_not_supported_for_format"
  | "target_size_unreachable";

export interface CompressOptions {
  format: CompressFormat;
  preset: CompressPreset;
  quality: number | null;
  lossless: boolean | null;
  strip_metadata: boolean;
  max_dimension: number | null;
  alpha_fill_color: RgbColor;
  keep_original_if_smaller: boolean;
  suffix_pattern?: string | null;
  conflict_policy?: ConflictPolicy | null;
  avif_speed?: number | null;
  png_optimization_level?: number | null;
  target_size_kb?: number | null;
  preserve_folder_structure?: boolean;
}

export interface CompressItemResult {
  input_path: string;
  output_path: string;
  format: ResolvedCompressFormat;
  width: number;
  height: number;
  original_size_bytes: number;
  compressed_size_bytes: number;
  bytes_saved: number;
  percent_saved: number;
  kept_original: boolean;
  skipped: boolean;
  target_quality_used?: number | null;
  warnings?: CompressWarning[];
}

export interface CompressBatchResult {
  processed_count: number;
  skipped_count: number;
  total_original_bytes: number;
  total_compressed_bytes: number;
  total_bytes_saved: number;
  total_percent_saved: number;
  items: CompressItemResult[];
}

