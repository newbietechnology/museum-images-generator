import {
  DEFAULT_UPSCALE_QUALITY,
  MAX_UPSCALE_QUALITY,
  MIN_UPSCALE_QUALITY,
  UPSCALE_MAX_OUTPUT_DIM_PX,
  UPSCALE_OUTPUT_FORMATS,
  UPSCALE_WEBP_MAX_OUTPUT_DIM_PX,
  type UpscaleFactor,
  type UpscaleGuardTier,
  type UpscaleItemResult,
  type UpscaleOptions,
  type UpscaleOutputFormat,
  type UpscaleSizeGuardEvaluation,
  type UpscaleTileProgressInfo,
  type UpscaleWarning,
} from "$lib/types/enhance";
import type { JobProgressEvent } from "$lib/types/ipc";
import type { OutputConfig } from "$lib/types/settings";

export const UPSCALE_WARN_DIM_PX = 2048;
export const UPSCALE_CONFIRM_DIM_PX = 4096;
export const UPSCALE_DEFAULT_TILE_PX = 512;
export const UPSCALE_SCALE_STEPS: readonly UpscaleFactor[] = [2, 4, 6, 8, 10];

export const UPSCALE_OUTPUT_FORMAT_LABELS: Record<UpscaleOutputFormat, string> =
  {
    png: "PNG",
    webp: "WebP",
    jpeg: "JPEG",
  };

function sanitizeDimension(value: number): number {
  if (!Number.isFinite(value)) {
    return 0;
  }
  return Math.max(0, Math.round(value));
}

export function isUpscaleOutputFormat(
  value: unknown,
): value is UpscaleOutputFormat {
  return (
    typeof value === "string" &&
    (UPSCALE_OUTPUT_FORMATS as readonly string[]).includes(value)
  );
}

export function createDefaultUpscaleOptions(): UpscaleOptions {
  return {
    scale: 4,
    model_id: null,
    output_format: "png",
    quality: DEFAULT_UPSCALE_QUALITY,
    lossless: false,
  };
}

export function clampUpscaleQuality(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_UPSCALE_QUALITY;
  }
  return Math.min(
    MAX_UPSCALE_QUALITY,
    Math.max(MIN_UPSCALE_QUALITY, Math.round(value)),
  );
}

export function upscaleFormatSupportsQuality(
  format: UpscaleOutputFormat,
): boolean {
  return format === "webp" || format === "jpeg";
}

export function upscaleFormatSupportsLossless(
  format: UpscaleOutputFormat,
): boolean {
  return format === "webp";
}

export function extensionsForUpscaleFormat(
  format: UpscaleOutputFormat,
): readonly string[] {
  switch (format) {
    case "png":
      return ["png"];
    case "webp":
      return ["webp"];
    case "jpeg":
      return ["jpg", "jpeg"];
  }
}

export function maxOutputDimensionForFormat(
  format: UpscaleOutputFormat,
): number {
  return format === "webp"
    ? UPSCALE_WEBP_MAX_OUTPUT_DIM_PX
    : UPSCALE_MAX_OUTPUT_DIM_PX;
}

export function exceedsUpscaleOutputCap(
  outputWidth: number,
  outputHeight: number,
  format: UpscaleOutputFormat,
): boolean {
  const maxAllowed = maxOutputDimensionForFormat(format);
  return Math.max(sanitizeDimension(outputWidth), sanitizeDimension(outputHeight)) > maxAllowed;
}

export function formatUpscaleScaleLabel(scale: UpscaleFactor): string {
  return `${scale}x`;
}

/** Estimate total tiled inference passes for a given image and tile size. */
export function estimateUpscaleTiles(
  width: number,
  height: number,
  tileSize = UPSCALE_DEFAULT_TILE_PX,
): number {
  if (
    !Number.isFinite(width) ||
    !Number.isFinite(height) ||
    !Number.isFinite(tileSize) ||
    width <= 0 ||
    height <= 0 ||
    tileSize <= 0
  ) {
    return 0;
  }
  return Math.ceil(width / tileSize) * Math.ceil(height / tileSize);
}

/** Evaluate whether an upscale job needs a warning banner, confirmation modal, or neither. */
export function evaluateUpscaleSizeGuard(
  sourceWidth: number,
  sourceHeight: number,
  scale: UpscaleFactor,
): UpscaleSizeGuardEvaluation {
  const w = sanitizeDimension(sourceWidth);
  const h = sanitizeDimension(sourceHeight);
  const maxDim = Math.max(w, h);
  const tier: UpscaleGuardTier =
    maxDim > UPSCALE_CONFIRM_DIM_PX
      ? "confirm"
      : maxDim > UPSCALE_WARN_DIM_PX
        ? "warn"
        : "none";

  return {
    tier,
    sourceWidth: w,
    sourceHeight: h,
    outputWidth: w * scale,
    outputHeight: h * scale,
    estimatedTiles: estimateUpscaleTiles(w, h),
    canDowngradeTo2x: scale > 2,
  };
}

/** Build the serialized `UpscaleOptions` payload expected by Rust `JobKind::Upscale`. */
export function buildUpscaleJobOptions(
  options: UpscaleOptions,
  outputConfig: OutputConfig,
  resolvedModelId: string | null,
): Record<string, unknown> {
  const payload: Record<string, unknown> = {
    scale: formatUpscaleScaleLabel(options.scale),
    output_format: options.output_format,
    quality: clampUpscaleQuality(options.quality),
    lossless: options.output_format === "webp" ? options.lossless : false,
    conflict_policy: outputConfig.conflict_policy,
  };

  if (resolvedModelId && resolvedModelId.trim().length > 0) {
    payload.model_id = resolvedModelId.trim();
  }

  const trimmedSuffix = outputConfig.filename_suffix.trim();
  if (trimmedSuffix.length > 0) {
    payload.suffix_pattern = trimmedSuffix;
  }

  return payload;
}

const VALID_WARNINGS = new Set<UpscaleWarning>([
  "direct_ml_fallback_to_cpu",
  "tile_size_halved_on_vram_oom",
  "animated_gif_first_frame_only",
  "multi_page_tiff_first_page_only",
]);

/** Safely parse a Rust `UpscaleItemResult` JSON payload from `JobProgressEvent.result`. */
export function parseUpscaleItemResult(raw: unknown): UpscaleItemResult | null {
  if (!raw || typeof raw !== "object") {
    return null;
  }
  const obj = raw as Record<string, unknown>;
  if (
    typeof obj.input_path !== "string" ||
    typeof obj.source_width !== "number" ||
    typeof obj.source_height !== "number" ||
    typeof obj.output_width !== "number" ||
    typeof obj.output_height !== "number"
  ) {
    return null;
  }

  const outputFormat: UpscaleOutputFormat = isUpscaleOutputFormat(
    obj.output_format,
  )
    ? obj.output_format
    : "png";

  const warnings: UpscaleWarning[] = Array.isArray(obj.warnings)
    ? obj.warnings.filter(
        (entry): entry is UpscaleWarning =>
          typeof entry === "string" &&
          VALID_WARNINGS.has(entry as UpscaleWarning),
      )
    : [];

  return {
    input_path: obj.input_path,
    output_path: typeof obj.output_path === "string" ? obj.output_path : null,
    scale: typeof obj.scale === "string" ? obj.scale : "4x",
    has_alpha: Boolean(obj.has_alpha),
    model_id: typeof obj.model_id === "string" ? obj.model_id : "",
    model_profile:
      obj.model_profile === "x4_plus" ||
      obj.model_profile === "x4_plus_anime_6b"
        ? obj.model_profile
        : "general_x4v3",
    active_provider:
      obj.active_provider === "direct_ml" || obj.active_provider === "cpu"
        ? obj.active_provider
        : "auto",
    fallback_to_cpu: Boolean(obj.fallback_to_cpu),
    source_format:
      typeof obj.source_format === "string" ? obj.source_format : "",
    output_format: outputFormat,
    source_width: obj.source_width,
    source_height: obj.source_height,
    output_width: obj.output_width,
    output_height: obj.output_height,
    tile_count: typeof obj.tile_count === "number" ? obj.tile_count : 0,
    tile_size_used:
      typeof obj.tile_size_used === "number"
        ? obj.tile_size_used
        : UPSCALE_DEFAULT_TILE_PX,
    tile_pad_used: typeof obj.tile_pad_used === "number" ? obj.tile_pad_used : 0,
    original_size_bytes:
      typeof obj.original_size_bytes === "number" ? obj.original_size_bytes : 0,
    output_size_bytes:
      typeof obj.output_size_bytes === "number" ? obj.output_size_bytes : 0,
    skipped: Boolean(obj.skipped),
    warnings,
  };
}

/** Extract 1-based tile counters from a `job://progress` event emitted by `run_upscale_job`. */
export function extractUpscaleTileProgress(
  job: JobProgressEvent | undefined,
): UpscaleTileProgressInfo | null {
  if (!job?.message_params) {
    return null;
  }
  const rawCurrent = job.message_params.tile ?? job.message_params.tile_current;
  const rawTotal = job.message_params.total ?? job.message_params.tile_total;
  if (
    typeof rawCurrent !== "number" ||
    typeof rawTotal !== "number" ||
    rawTotal <= 0
  ) {
    return null;
  }
  return {
    current: Math.min(Math.max(Math.round(rawCurrent), 0), Math.round(rawTotal)),
    total: Math.round(rawTotal),
  };
}
