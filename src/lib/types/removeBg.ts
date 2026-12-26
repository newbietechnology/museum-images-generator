/**
 * Centralized TypeScript types for the Remove Background tool (`/remove-bg`),
 * mirroring Rust `src-tauri/src/features/remove_bg/dto.rs`.
 */
import type { ExecutionProvider } from "$lib/types/settings";
import type { RgbColor } from "$lib/types/convert";
import {
  SUPPORTED_IMAGE_EXTENSIONS,
  SUPPORTED_IMAGE_FORMAT_LABELS,
} from "$lib/types/workspace";

export const REMOVE_BG_SUPPORTED_EXTENSIONS = SUPPORTED_IMAGE_EXTENSIONS;
export const REMOVE_BG_SUPPORTED_FORMAT_LABELS = SUPPORTED_IMAGE_FORMAT_LABELS;

export const DEFAULT_REMOVE_BG_MODEL_ID = "birefnet-lite";

export const MIN_REMOVE_BG_QUALITY = 1;
export const MAX_REMOVE_BG_QUALITY = 100;
export const DEFAULT_REMOVE_BG_QUALITY = 90;

export const DEFAULT_EDGE_FEATHER_PX = 0;
export const MAX_EDGE_FEATHER_PX = 20;

export const REMOVE_BG_OUTPUT_FORMATS = ["png", "webp", "jpeg"] as const;
export type RemoveBgOutputFormat = (typeof REMOVE_BG_OUTPUT_FORMATS)[number];

export const REMOVE_BG_BACKGROUND_MODES = [
  "transparent",
  "solid_color",
  "custom_image",
] as const;
export type RemoveBgBackgroundModeKind =
  (typeof REMOVE_BG_BACKGROUND_MODES)[number];

export const REMOVE_BG_SOLID_PRESETS = [
  "#FFFFFF",
  "#000000",
  "#F3F4F6",
  "#DBEAFE",
  "#FEF3C7",
] as const;

export type RemoveBgBackgroundMode =
  | { mode: "transparent" }
  | { mode: "solid_color"; color: RgbColor }
  | { mode: "custom_image"; path: string };

export type RemoveBgWarning =
  | "direct_ml_fallback_to_cpu"
  | "animated_gif_first_frame_only"
  | "multi_page_tiff_first_page_only";

export interface RemoveBgOptions {
  model_id: string | null;
  background: RemoveBgBackgroundMode;
  output_format: RemoveBgOutputFormat;
  quality: number;
  lossless: boolean;
  edge_feather_px: number;
  edge_decontaminate: boolean;
  preserve_folder_structure: boolean;
}

export interface RemoveBgItemResult {
  input_path: string;
  output_path?: string | null;
  model_id: string;
  active_provider?: ExecutionProvider | null;
  fallback_to_cpu: boolean;
  source_format?: string | null;
  output_format: RemoveBgOutputFormat;
  width: number;
  height: number;
  original_size_bytes: number;
  output_size_bytes: number;
  skipped: boolean;
  warnings?: RemoveBgWarning[];
  error_code?: string | null;
  error_message?: string | null;
}

export interface RemoveBgBatchResult {
  processed_count: number;
  skipped_count: number;
  failed_count: number;
  fallback_to_cpu: boolean;
  total_original_bytes: number;
  total_output_bytes: number;
  items: RemoveBgItemResult[];
}
