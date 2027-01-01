import type { ModelFeature, ModelInfo } from "$lib/types/ipc";
import {
  EXECUTION_PROVIDERS,
  MODEL_QUALITY_TIERS,
  type ExecutionProvider,
  type ModelQualityTier,
  type SettingsTabId,
} from "$lib/types/settings";
import { formatBytes } from "$lib/utils/files";

export const MODEL_FEATURE_ORDER: readonly ModelFeature[] = [
  "remove_bg",
  "upscale",
  "erase_object",
  "yt_face_scoring",
  "yt_context_vlm",
  "yt_transcript",
  "yt_generative",
];

export type ModelFilterCategory =
  | "all"
  | "remove_bg"
  | "upscale"
  | "erase_object"
  | "thumbnail";

export const MODEL_FILTER_CATEGORIES: readonly ModelFilterCategory[] = [
  "all",
  "remove_bg",
  "upscale",
  "erase_object",
  "thumbnail",
];

export interface ModelFeatureGroup {
  feature: ModelFeature;
  models: ModelInfo[];
}

export interface ModelHardwareRecommendation {
  device: "gpu" | "cpu";
  minVramGb: number | null;
  minCpuCores: number;
}

/**
 * Recommends GPU (with minimum VRAM in GB) or CPU-only (with minimum CPU cores)
 * for a local model based on its feature class, weight size, and RAM budget.
 */
export function getModelHardwareRecommendation(
  model: Pick<ModelInfo, "feature" | "size_bytes" | "min_ram_mb">,
): ModelHardwareRecommendation {
  switch (model.feature) {
    case "yt_face_scoring":
      return { device: "cpu", minVramGb: null, minCpuCores: 2 };
    case "yt_transcript":
      return { device: "cpu", minVramGb: null, minCpuCores: 4 };
    case "yt_generative":
      return { device: "gpu", minVramGb: 6, minCpuCores: 6 };
    case "yt_context_vlm":
      if (model.size_bytes < 250_000_000) {
        return { device: "cpu", minVramGb: null, minCpuCores: 4 };
      }
      if (model.size_bytes >= 800_000_000) {
        return { device: "gpu", minVramGb: 4, minCpuCores: 6 };
      }
      return { device: "gpu", minVramGb: 2, minCpuCores: 4 };
    case "upscale":
      if (model.size_bytes < 10_000_000) {
        return { device: "gpu", minVramGb: 2, minCpuCores: 4 };
      }
      return { device: "gpu", minVramGb: 4, minCpuCores: 4 };
    case "remove_bg":
      if (model.size_bytes >= 300_000_000) {
        return { device: "gpu", minVramGb: 6, minCpuCores: 6 };
      }
      if (model.min_ram_mb <= 2048) {
        return { device: "gpu", minVramGb: 2, minCpuCores: 4 };
      }
      return { device: "gpu", minVramGb: 4, minCpuCores: 4 };
    case "erase_object":
      if (model.size_bytes < 50_000_000) {
        return { device: "gpu", minVramGb: 2, minCpuCores: 4 };
      }
      return { device: "gpu", minVramGb: 4, minCpuCores: 4 };
  }
}

/**
 * Returns `true` when a model belongs to the selected Model tab filter category.
 */
export function matchesModelCategory(
  feature: ModelFeature,
  category: ModelFilterCategory,
): boolean {
  if (category === "all") {
    return true;
  }
  if (category === "thumbnail") {
    return (
      feature === "yt_face_scoring" ||
      feature === "yt_context_vlm" ||
      feature === "yt_transcript" ||
      feature === "yt_generative"
    );
  }
  return feature === category;
}

/**
 * Filters models by category pill and case-insensitive search query across name,
 * id, format, feature, and license.
 */
export function filterModels(
  models: readonly ModelInfo[],
  category: ModelFilterCategory,
  searchQuery: string,
): ModelInfo[] {
  const normalizedQuery = searchQuery.trim().toLowerCase();

  return models.filter((model) => {
    if (!matchesModelCategory(model.feature, category)) {
      return false;
    }
    if (normalizedQuery.length === 0) {
      return true;
    }
    const haystack = [
      model.name,
      model.id,
      model.format,
      model.license,
      model.feature.replaceAll("_", " "),
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(normalizedQuery);
  });
}

/**
 * Returns the strict model file extension required by Rust `import.rs` for a feature slot.
 */
export function getExpectedImportExtension(
  feature: ModelFeature,
): "onnx" | "gguf" {
  if (
    feature === "yt_context_vlm" ||
    feature === "yt_transcript" ||
    feature === "yt_generative"
  ) {
    return "gguf";
  }
  return "onnx";
}

/**
 * Type guard validating supported ONNX Execution Provider values.
 */
export function isExecutionProvider(value: unknown): value is ExecutionProvider {
  return (
    typeof value === "string" &&
    (EXECUTION_PROVIDERS as readonly string[]).includes(value)
  );
}

/**
 * Type guard validating supported local model quality tier presets.
 */
export function isModelQualityTier(value: unknown): value is ModelQualityTier {
  return (
    typeof value === "string" &&
    (MODEL_QUALITY_TIERS as readonly string[]).includes(value)
  );
}

/**
 * Resolves a URL hash fragment (e.g. `#models`, `#about`, `#general`) to a valid
 * base `/settings` tab identifier, or `null` when unrecognized.
 */
export function resolveSettingsTabFromHash(
  rawHash: string | null | undefined,
): SettingsTabId | null {
  if (!rawHash) {
    return null;
  }
  const normalized = rawHash.trim().replace(/^#/, "").toLowerCase();
  if (normalized === "models" || normalized === "model") {
    return "model";
  }
  if (normalized === "hardware") {
    return "hardware";
  }
  if (normalized === "runtime" || normalized === "runtimes") {
    return "runtime";
  }
  if (normalized === "about") {
    return "about";
  }
  if (normalized === "general") {
    return "general";
  }
  return null;
}

/**
 * Returns `true` when a model is already present on disk and usable offline.
 */
export function isModelInstalled(model: Pick<ModelInfo, "status">): boolean {
  return model.status === "installed" || model.status === "update_available";
}

/**
 * Returns `true` when a model has an active download or checksum verification in progress.
 */
export function isModelBusy(model: Pick<ModelInfo, "status">): boolean {
  return model.status === "downloading" || model.status === "verifying";
}

/**
 * Computes an integer download completion percentage clamped to `[0, 100]`.
 */
export function calculateDownloadPercent(
  bytesDownloaded: number,
  totalBytes: number,
): number {
  if (
    !Number.isFinite(bytesDownloaded) ||
    !Number.isFinite(totalBytes) ||
    bytesDownloaded <= 0 ||
    totalBytes <= 0
  ) {
    return 0;
  }
  const raw = Math.round((bytesDownloaded / totalBytes) * 100);
  return Math.max(0, Math.min(100, raw));
}

/**
 * Formats a transfer rate in bytes/second (e.g., `12.4 MB/s`), or returns `""`
 * when speed is zero or unavailable.
 */
export function formatTransferSpeed(bytesPerSecond: number): string {
  if (!Number.isFinite(bytesPerSecond) || bytesPerSecond <= 0) {
    return "";
  }
  return `${formatBytes(bytesPerSecond)}/s`;
}

/**
 * Sums total disk usage in bytes across all installed models.
 */
export function calculateInstalledBytes(models: readonly ModelInfo[]): number {
  let total = 0;
  for (const model of models) {
    if (!isModelInstalled(model)) {
      continue;
    }
    const bytes =
      model.bytes_on_disk > 0 ? model.bytes_on_disk : model.size_bytes;
    if (Number.isFinite(bytes) && bytes > 0) {
      total += bytes;
    }
  }
  return total;
}

/**
 * Groups models by feature in canonical display order, omitting empty groups.
 */
export function groupModelsByFeature(
  models: readonly ModelInfo[],
): ModelFeatureGroup[] {
  const byFeature = new Map<ModelFeature, ModelInfo[]>();

  for (const model of models) {
    const bucket = byFeature.get(model.feature);
    if (bucket) {
      bucket.push(model);
    } else {
      byFeature.set(model.feature, [model]);
    }
  }

  const groups: ModelFeatureGroup[] = [];
  for (const feature of MODEL_FEATURE_ORDER) {
    const entries = byFeature.get(feature);
    if (entries && entries.length > 0) {
      groups.push({ feature, models: entries });
    }
  }

  return groups;
}
