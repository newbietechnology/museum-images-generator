import {
  BALANCED_DEFAULT_QUALITY,
  MAX_COMPRESSION_DEFAULT_QUALITY,
  MAX_COMPRESS_QUALITY,
  MIN_COMPRESS_QUALITY,
  type CompressBatchResult,
  type CompressFormat,
  type CompressItemResult,
  type CompressOptions,
  type CompressPreset,
  type CompressWarning,
  type ResolvedCompressFormat,
  type RgbColor,
} from "$lib/types/compress";

export const DEFAULT_ALPHA_FILL_COLOR: RgbColor = {
  r: 255,
  g: 255,
  b: 255,
};

export function createDefaultCompressOptions(): CompressOptions {
  return {
    format: "auto",
    preset: "balanced",
    quality: BALANCED_DEFAULT_QUALITY,
    lossless: false,
    strip_metadata: true,
    max_dimension: null,
    alpha_fill_color: { ...DEFAULT_ALPHA_FILL_COLOR },
    keep_original_if_smaller: true,
  };
}

export function clampCompressQuality(value: number): number {
  if (!Number.isFinite(value)) {
    return BALANCED_DEFAULT_QUALITY;
  }
  return Math.min(
    MAX_COMPRESS_QUALITY,
    Math.max(MIN_COMPRESS_QUALITY, Math.round(value)),
  );
}

/**
 * Returns a new `CompressOptions` with preset defaults applied cleanly.
 */
export function applyCompressPreset(
  current: CompressOptions,
  preset: CompressPreset,
): CompressOptions {
  if (preset === "balanced") {
    return {
      ...current,
      preset,
      quality: BALANCED_DEFAULT_QUALITY,
      lossless: false,
    };
  }
  if (preset === "max_compression") {
    return {
      ...current,
      preset,
      quality: MAX_COMPRESSION_DEFAULT_QUALITY,
      lossless: false,
    };
  }
  if (preset === "lossless") {
    return {
      ...current,
      preset,
      quality: MAX_COMPRESS_QUALITY,
      lossless: true,
    };
  }
  return {
    ...current,
    preset: "custom",
  };
}

/**
 * Returns whether lossless mode is natively supported by the chosen format.
 */
export function formatSupportsLossless(format: CompressFormat): boolean {
  return format === "auto" || format === "png" || format === "webp";
}

/**
 * Serializes UI compress options into the Rust `CompressOptions` JSON object
 * expected inside `JobPayload.options`.
 *
 * `max_dimension` is always `null` (original dimensions preserved) and
 * `suffix_pattern` / `conflict_policy` are `null` so Rust delegates to global
 * `$APPCONFIG/settings.json` output defaults.
 */
export function buildCompressJobOptions(
  options: CompressOptions,
): Record<string, unknown> {
  return {
    format: options.format,
    preset: options.preset,
    quality:
      options.quality !== null ? clampCompressQuality(options.quality) : null,
    lossless: options.lossless,
    strip_metadata: options.strip_metadata,
    max_dimension: null,
    alpha_fill_color: {
      r: options.alpha_fill_color.r,
      g: options.alpha_fill_color.g,
      b: options.alpha_fill_color.b,
    },
    keep_original_if_smaller: options.keep_original_if_smaller,
    suffix_pattern: null,
    conflict_policy: null,
  };
}

/**
 * Formats a signed percentage savings value into a compact UI badge string:
 * - positive savings (`72.4`) -> `"-72.4%"` (smaller)
 * - negative savings (`-8.2`) -> `"+8.2%"` (larger)
 * - zero (`0`) -> `"0%"`
 */
export function formatPercentDelta(percentSaved: number): string {
  if (!Number.isFinite(percentSaved) || Math.abs(percentSaved) < 0.05) {
    return "0%";
  }
  const roundedTenths = Math.round(Math.abs(percentSaved) * 10) / 10;
  const absFormatted = roundedTenths.toFixed(1).replace(/\.0$/, "");
  return percentSaved > 0 ? `-${absFormatted}%` : `+${absFormatted}%`;
}

/**
 * Formats an unsigned percentage number for localized messages like `Saved {percent}%`.
 */
export function formatSavedPercentNumber(percentSaved: number): string {
  if (!Number.isFinite(percentSaved) || percentSaved <= 0) {
    return "0";
  }
  const roundedTenths = Math.round(percentSaved * 10) / 10;
  return roundedTenths.toFixed(1).replace(/\.0$/, "");
}

export function rgbToHex(rgb: RgbColor): string {
  const clampByte = (value: number) =>
    Math.min(255, Math.max(0, Math.round(value)));
  const toHex = (value: number) =>
    clampByte(value).toString(16).padStart(2, "0");
  return `#${toHex(rgb.r)}${toHex(rgb.g)}${toHex(rgb.b)}`;
}

export function hexToRgb(hex: string): RgbColor | null {
  const normalized = hex.trim().replace(/^#/, "");
  if (!/^[0-9a-fA-F]{6}$/.test(normalized)) {
    return null;
  }
  return {
    r: Number.parseInt(normalized.slice(0, 2), 16),
    g: Number.parseInt(normalized.slice(2, 4), 16),
    b: Number.parseInt(normalized.slice(4, 6), 16),
  };
}

function isResolvedCompressFormat(
  value: unknown,
): value is ResolvedCompressFormat {
  return (
    value === "jpeg" || value === "png" || value === "webp" || value === "avif"
  );
}

function isCompressWarning(value: unknown): value is CompressWarning {
  return (
    value === "output_larger_than_original" ||
    value === "animated_gif_first_frame_only" ||
    value === "lossless_not_supported_for_format"
  );
}

function parseCompressItemResult(raw: unknown): CompressItemResult | null {
  if (typeof raw !== "object" || raw === null) {
    return null;
  }
  const record = raw as Record<string, unknown>;
  if (
    typeof record.input_path !== "string" ||
    typeof record.output_path !== "string" ||
    !isResolvedCompressFormat(record.format) ||
    typeof record.width !== "number" ||
    typeof record.height !== "number" ||
    typeof record.original_size_bytes !== "number" ||
    typeof record.compressed_size_bytes !== "number" ||
    typeof record.bytes_saved !== "number" ||
    typeof record.percent_saved !== "number" ||
    typeof record.kept_original !== "boolean" ||
    typeof record.skipped !== "boolean"
  ) {
    return null;
  }

  const warnings = Array.isArray(record.warnings)
    ? record.warnings.filter(isCompressWarning)
    : [];

  return {
    input_path: record.input_path,
    output_path: record.output_path,
    format: record.format,
    width: record.width,
    height: record.height,
    original_size_bytes: record.original_size_bytes,
    compressed_size_bytes: record.compressed_size_bytes,
    bytes_saved: record.bytes_saved,
    percent_saved: record.percent_saved,
    kept_original: record.kept_original,
    skipped: record.skipped,
    warnings,
  };
}

/**
 * Safely parses `CompressBatchResult` from a completed `JobProgressEvent.result` payload.
 */
export function parseCompressBatchResult(
  raw: Record<string, unknown> | null | undefined,
): CompressBatchResult | null {
  if (!raw || !Array.isArray(raw.items)) {
    return null;
  }

  if (
    typeof raw.processed_count !== "number" ||
    typeof raw.skipped_count !== "number" ||
    typeof raw.total_original_bytes !== "number" ||
    typeof raw.total_compressed_bytes !== "number" ||
    typeof raw.total_bytes_saved !== "number" ||
    typeof raw.total_percent_saved !== "number"
  ) {
    return null;
  }

  const items: CompressItemResult[] = [];
  for (const entry of raw.items) {
    const parsed = parseCompressItemResult(entry);
    if (parsed) {
      items.push(parsed);
    }
  }

  return {
    processed_count: raw.processed_count,
    skipped_count: raw.skipped_count,
    total_original_bytes: raw.total_original_bytes,
    total_compressed_bytes: raw.total_compressed_bytes,
    total_bytes_saved: raw.total_bytes_saved,
    total_percent_saved: raw.total_percent_saved,
    items,
  };
}
