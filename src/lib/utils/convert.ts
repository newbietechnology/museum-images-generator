import {
  ALLOWED_ICO_SIZES,
  CONVERT_FORMATS,
  DEFAULT_CONVERT_QUALITY,
  DEFAULT_ICO_SIZES,
  MAX_CONVERT_QUALITY,
  MIN_CONVERT_QUALITY,
  type ConvertBatchResult,
  type ConvertFormat,
  type ConvertItemResult,
  type ConvertOptions,
  type ConvertWarning,
  type IcoSize,
} from "$lib/types/convert";
import type { OutputConfig } from "$lib/types/settings";
import {
  DEFAULT_ALPHA_FILL_COLOR,
  hexToRgb,
  rgbToHex,
} from "$lib/utils/color";

export { DEFAULT_ALPHA_FILL_COLOR, hexToRgb, rgbToHex };

export const CONVERT_FORMAT_LABELS: Record<ConvertFormat, string> = {
  png: "PNG",
  jpeg: "JPEG",
  webp: "WebP",
  avif: "AVIF",
  bmp: "BMP",
  tiff: "TIFF",
  ico: "ICO",
  gif: "GIF",
};

export function isConvertFormat(value: unknown): value is ConvertFormat {
  return (
    typeof value === "string" &&
    (CONVERT_FORMATS as readonly string[]).includes(value)
  );
}

export function isAllowedIcoSize(value: number): value is IcoSize {
  return (ALLOWED_ICO_SIZES as readonly number[]).includes(value);
}

export function createDefaultConvertOptions(): ConvertOptions {
  return {
    format: "png",
    quality: DEFAULT_CONVERT_QUALITY,
    lossless: false,
    strip_metadata: false,
    ico_sizes: [...DEFAULT_ICO_SIZES],
  };
}

export function clampConvertQuality(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_CONVERT_QUALITY;
  }
  return Math.min(
    MAX_CONVERT_QUALITY,
    Math.max(MIN_CONVERT_QUALITY, Math.round(value)),
  );
}

/**
 * Returns `true` when the target format honors the lossy `quality` slider (`JPEG`, `WebP`, `AVIF`).
 */
export function convertFormatSupportsQuality(format: ConvertFormat): boolean {
  return format === "jpeg" || format === "webp" || format === "avif";
}

/**
 * Returns `true` when the target format preserves an alpha channel (all except `JPEG` and `BMP`).
 */
export function convertFormatSupportsAlpha(format: ConvertFormat): boolean {
  return format !== "jpeg" && format !== "bmp";
}

/**
 * Returns `true` when the target format supports an optional lossless toggle (`WebP`).
 */
export function convertFormatSupportsLossless(format: ConvertFormat): boolean {
  return format === "webp";
}

/**
 * Returns `true` when the target format supports EXIF/ICC stripping (`JPEG`, `PNG`).
 */
export function convertFormatSupportsStripMetadata(
  format: ConvertFormat,
): boolean {
  return format === "jpeg" || format === "png";
}

/**
 * Deduplicates, validates, and sorts `.ico` frame sizes ascending, falling back
 * to `DEFAULT_ICO_SIZES` when empty so backend validation always receives >= 1 size.
 */
export function normalizeIcoSizes(sizes: readonly number[]): number[] {
  const unique = new Set<number>();
  for (const size of sizes) {
    if (isAllowedIcoSize(size)) {
      unique.add(size);
    }
  }
  if (unique.size === 0) {
    return [...DEFAULT_ICO_SIZES];
  }
  return [...unique].sort((a, b) => a - b);
}

/**
 * Toggles an `.ico` dimension checkbox while guaranteeing at least one dimension remains checked.
 */
export function toggleIcoSize(
  currentSizes: readonly number[],
  size: number,
): number[] {
  if (!isAllowedIcoSize(size)) {
    return normalizeIcoSizes(currentSizes);
  }
  const normalized = normalizeIcoSizes(currentSizes);
  if (normalized.includes(size)) {
    if (normalized.length <= 1) {
      return normalized;
    }
    return normalized.filter((entry) => entry !== size);
  }
  return [...normalized, size].sort((a, b) => a - b);
}

/**
 * Formats a human-readable uppercase format label (e.g., `"jpeg"` -> `"JPEG"`, `"webp"` -> `"WebP"`).
 */
export function formatConvertFormatLabel(format: string): string {
  if (isConvertFormat(format)) {
    return CONVERT_FORMAT_LABELS[format];
  }
  return format.toUpperCase();
}

/**
 * Maps a `ConvertFormat` to OS save-dialog file extensions.
 */
export function extensionsForConvertFormat(format: ConvertFormat): string[] {
  switch (format) {
    case "jpeg":
      return ["jpg", "jpeg"];
    case "tiff":
      return ["tif", "tiff"];
    default:
      return [format];
  }
}

/**
 * Serializes UI convert options + active output settings into the Rust `ConvertOptions`
 * JSON payload expected inside `JobPayload.options`.
 */
export function buildConvertJobOptions(
  options: ConvertOptions,
  outputConfig?: Pick<OutputConfig, "filename_suffix" | "conflict_policy">,
): Record<string, unknown> {
  return {
    format: options.format,
    quality: clampConvertQuality(options.quality),
    lossless: options.lossless,
    strip_metadata: options.strip_metadata,
    alpha_fill_color: { ...DEFAULT_ALPHA_FILL_COLOR },
    ico_sizes: normalizeIcoSizes(options.ico_sizes),
    preserve_folder_structure: false,
    suffix_pattern:
      options.suffix_pattern !== undefined
        ? options.suffix_pattern
        : (outputConfig?.filename_suffix ?? null),
    conflict_policy:
      options.conflict_policy !== undefined
        ? options.conflict_policy
        : (outputConfig?.conflict_policy ?? null),
  };
}

function isConvertWarning(value: unknown): value is ConvertWarning {
  return (
    value === "animated_gif_first_frame_only" ||
    value === "multi_page_tiff_first_page_only"
  );
}

function parseConvertItemResult(raw: unknown): ConvertItemResult | null {
  if (typeof raw !== "object" || raw === null) {
    return null;
  }
  const record = raw as Record<string, unknown>;
  if (
    typeof record.input_path !== "string" ||
    typeof record.output_path !== "string" ||
    typeof record.source_format !== "string" ||
    !isConvertFormat(record.target_format) ||
    typeof record.width !== "number" ||
    typeof record.height !== "number" ||
    typeof record.original_size_bytes !== "number" ||
    typeof record.output_size_bytes !== "number" ||
    typeof record.skipped !== "boolean"
  ) {
    return null;
  }

  const icoSizes = Array.isArray(record.ico_sizes)
    ? record.ico_sizes.filter(
        (entry): entry is number =>
          typeof entry === "number" && Number.isFinite(entry),
      )
    : [];

  const warnings = Array.isArray(record.warnings)
    ? record.warnings.filter(isConvertWarning)
    : [];

  return {
    input_path: record.input_path,
    output_path: record.output_path,
    source_format: record.source_format,
    target_format: record.target_format,
    width: record.width,
    height: record.height,
    original_size_bytes: record.original_size_bytes,
    output_size_bytes: record.output_size_bytes,
    ico_sizes: icoSizes,
    skipped: record.skipped,
    warnings,
  };
}

/**
 * Safely parses `ConvertBatchResult` from a completed `JobProgressEvent.result` payload.
 */
export function parseConvertBatchResult(
  raw: Record<string, unknown> | null | undefined,
): ConvertBatchResult | null {
  if (!raw || !Array.isArray(raw.items)) {
    return null;
  }

  if (
    typeof raw.processed_count !== "number" ||
    typeof raw.skipped_count !== "number" ||
    typeof raw.total_original_bytes !== "number" ||
    typeof raw.total_output_bytes !== "number"
  ) {
    return null;
  }

  const items: ConvertItemResult[] = [];
  for (const entry of raw.items) {
    const parsed = parseConvertItemResult(entry);
    if (parsed) {
      items.push(parsed);
    }
  }

  return {
    processed_count: raw.processed_count,
    skipped_count: raw.skipped_count,
    total_original_bytes: raw.total_original_bytes,
    total_output_bytes: raw.total_output_bytes,
    items,
  };
}
