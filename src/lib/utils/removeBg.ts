import {
  DEFAULT_EDGE_FEATHER_PX,
  DEFAULT_REMOVE_BG_QUALITY,
  MAX_EDGE_FEATHER_PX,
  MAX_REMOVE_BG_QUALITY,
  MIN_REMOVE_BG_QUALITY,
  REMOVE_BG_OUTPUT_FORMATS,
  type RemoveBgBackgroundMode,
  type RemoveBgBatchResult,
  type RemoveBgItemResult,
  type RemoveBgOptions,
  type RemoveBgOutputFormat,
  type RemoveBgWarning,
} from "$lib/types/removeBg";
import type { ExecutionProvider, OutputConfig } from "$lib/types/settings";
import {
  DEFAULT_ALPHA_FILL_COLOR,
  hexToRgb,
  rgbToHex,
} from "$lib/utils/color";

export { DEFAULT_ALPHA_FILL_COLOR, hexToRgb, rgbToHex };

export const REMOVE_BG_OUTPUT_FORMAT_LABELS: Record<
  RemoveBgOutputFormat,
  string
> = {
  png: "PNG",
  webp: "WebP",
  jpeg: "JPEG",
};

export function isRemoveBgOutputFormat(
  value: unknown,
): value is RemoveBgOutputFormat {
  return (
    typeof value === "string" &&
    (REMOVE_BG_OUTPUT_FORMATS as readonly string[]).includes(value)
  );
}

export function removeBgFormatSupportsAlpha(
  format: RemoveBgOutputFormat,
): boolean {
  return format === "png" || format === "webp";
}

export function removeBgFormatSupportsQuality(
  format: RemoveBgOutputFormat,
): boolean {
  return format === "webp" || format === "jpeg";
}

export function removeBgFormatSupportsLossless(
  format: RemoveBgOutputFormat,
): boolean {
  return format === "webp";
}

export function createDefaultRemoveBgOptions(): RemoveBgOptions {
  return {
    model_id: null,
    background: { mode: "transparent" },
    output_format: "png",
    quality: DEFAULT_REMOVE_BG_QUALITY,
    lossless: false,
    edge_feather_px: DEFAULT_EDGE_FEATHER_PX,
    edge_decontaminate: true,
    preserve_folder_structure: false,
  };
}

export function clampRemoveBgQuality(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_REMOVE_BG_QUALITY;
  }
  return Math.min(
    MAX_REMOVE_BG_QUALITY,
    Math.max(MIN_REMOVE_BG_QUALITY, Math.round(value)),
  );
}

export function clampEdgeFeatherPx(value: number): number {
  if (!Number.isFinite(value)) {
    return DEFAULT_EDGE_FEATHER_PX;
  }
  return Math.min(MAX_EDGE_FEATHER_PX, Math.max(0, Math.round(value)));
}

/**
 * Merges a partial options update while enforcing `FR-RB-02`:
 * transparent background mode cannot export to JPEG (auto-switches to PNG).
 */
export function reconcileRemoveBgOptions(
  current: RemoveBgOptions,
  patch: Partial<RemoveBgOptions>,
): RemoveBgOptions {
  const nextBackground: RemoveBgBackgroundMode =
    patch.background ?? current.background;
  let nextFormat: RemoveBgOutputFormat =
    patch.output_format ?? current.output_format;

  if (
    nextBackground.mode === "transparent" &&
    !removeBgFormatSupportsAlpha(nextFormat)
  ) {
    nextFormat = "png";
  }

  return {
    ...current,
    ...patch,
    background: nextBackground,
    output_format: nextFormat,
    quality:
      patch.quality !== undefined
        ? clampRemoveBgQuality(patch.quality)
        : current.quality,
    edge_feather_px:
      patch.edge_feather_px !== undefined
        ? clampEdgeFeatherPx(patch.edge_feather_px)
        : current.edge_feather_px,
  };
}

export function formatRemoveBgOutputFormatLabel(format: string): string {
  if (isRemoveBgOutputFormat(format)) {
    return REMOVE_BG_OUTPUT_FORMAT_LABELS[format];
  }
  return format.toUpperCase();
}

export function extensionsForRemoveBgFormat(
  format: RemoveBgOutputFormat,
): string[] {
  switch (format) {
    case "png":
      return ["png"];
    case "webp":
      return ["webp"];
    case "jpeg":
      return ["jpg", "jpeg"];
  }
}

export function buildRemoveBgJobOptions(
  options: RemoveBgOptions,
  outputConfig: OutputConfig,
  resolvedModelId?: string | null,
): Record<string, unknown> {
  const payload: Record<string, unknown> = {
    background: options.background,
    output_format: options.output_format,
    quality: clampRemoveBgQuality(options.quality),
    lossless: options.lossless,
    edge_feather_px: clampEdgeFeatherPx(options.edge_feather_px),
    edge_decontaminate: options.edge_decontaminate,
    preserve_folder_structure: options.preserve_folder_structure,
    conflict_policy: outputConfig.conflict_policy,
  };

  const modelId = (resolvedModelId ?? options.model_id ?? "").trim();
  if (modelId.length > 0) {
    payload.model_id = modelId;
  }

  const suffix = outputConfig.filename_suffix.trim();
  if (suffix.length > 0) {
    payload.suffix_pattern = suffix;
  }

  return payload;
}

function isRemoveBgWarning(value: unknown): value is RemoveBgWarning {
  return (
    value === "direct_ml_fallback_to_cpu" ||
    value === "animated_gif_first_frame_only" ||
    value === "multi_page_tiff_first_page_only"
  );
}

function isExecutionProvider(value: unknown): value is ExecutionProvider {
  return value === "auto" || value === "direct_ml" || value === "cpu";
}

function parseRemoveBgItemResult(value: unknown): RemoveBgItemResult | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const raw = value as Record<string, unknown>;
  if (
    typeof raw.input_path !== "string" ||
    typeof raw.model_id !== "string" ||
    !isRemoveBgOutputFormat(raw.output_format) ||
    typeof raw.width !== "number" ||
    typeof raw.height !== "number" ||
    typeof raw.original_size_bytes !== "number" ||
    typeof raw.output_size_bytes !== "number"
  ) {
    return null;
  }

  const warnings = Array.isArray(raw.warnings)
    ? raw.warnings.filter(isRemoveBgWarning)
    : [];

  return {
    input_path: raw.input_path,
    output_path: typeof raw.output_path === "string" ? raw.output_path : null,
    model_id: raw.model_id,
    active_provider: isExecutionProvider(raw.active_provider)
      ? raw.active_provider
      : null,
    fallback_to_cpu: Boolean(raw.fallback_to_cpu),
    source_format:
      typeof raw.source_format === "string" ? raw.source_format : null,
    output_format: raw.output_format,
    width: raw.width,
    height: raw.height,
    original_size_bytes: raw.original_size_bytes,
    output_size_bytes: raw.output_size_bytes,
    skipped: Boolean(raw.skipped),
    warnings,
    error_code: typeof raw.error_code === "string" ? raw.error_code : null,
    error_message:
      typeof raw.error_message === "string" ? raw.error_message : null,
  };
}

export function parseRemoveBgBatchResult(
  raw: Record<string, unknown> | null | undefined,
): RemoveBgBatchResult | null {
  if (!raw || typeof raw !== "object") {
    return null;
  }

  if (
    typeof raw.processed_count !== "number" ||
    typeof raw.skipped_count !== "number" ||
    typeof raw.failed_count !== "number" ||
    typeof raw.total_original_bytes !== "number" ||
    typeof raw.total_output_bytes !== "number" ||
    !Array.isArray(raw.items)
  ) {
    return null;
  }

  const items: RemoveBgItemResult[] = [];
  for (const entry of raw.items) {
    const parsed = parseRemoveBgItemResult(entry);
    if (parsed) {
      items.push(parsed);
    }
  }

  return {
    processed_count: raw.processed_count,
    skipped_count: raw.skipped_count,
    failed_count: raw.failed_count,
    fallback_to_cpu: Boolean(raw.fallback_to_cpu),
    total_original_bytes: raw.total_original_bytes,
    total_output_bytes: raw.total_output_bytes,
    items,
  };
}
