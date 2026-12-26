import type {
  GpuInfo,
  RuntimeBackendType,
  RuntimeFormat,
  RuntimePackInfo,
} from "$lib/types/ipc";

export type RuntimeBackendFilter = "all" | RuntimeBackendType;

export const RUNTIME_BACKEND_FILTERS: readonly RuntimeBackendFilter[] = [
  "all",
  "cpu",
  "rocm",
  "vulkan",
  "cuda",
];

export interface RuntimeFilterOptions {
  searchQuery: string;
  compatibleOnly: boolean;
  backendType: RuntimeBackendFilter;
}

/**
 * Returns `true` when a runtime pack is installed on disk (including when an update exists).
 */
export function isRuntimeInstalled(
  pack: Pick<RuntimePackInfo, "status">,
): boolean {
  return pack.status === "installed" || pack.status === "update_available";
}

/**
 * Returns `true` when a runtime pack is actively downloading, verifying, or extracting.
 */
export function isRuntimeBusy(pack: Pick<RuntimePackInfo, "status">): boolean {
  return (
    pack.status === "downloading" ||
    pack.status === "verifying" ||
    pack.status === "extracting"
  );
}

/**
 * Filters runtime packs by compatibility, backend type, and case-insensitive search query.
 */
export function filterRuntimes(
  runtimes: readonly RuntimePackInfo[],
  options: RuntimeFilterOptions,
): RuntimePackInfo[] {
  const normalizedQuery = options.searchQuery.trim().toLowerCase();

  return runtimes.filter((pack) => {
    if (options.compatibleOnly && pack.compatibility !== "compatible") {
      return false;
    }
    if (
      options.backendType !== "all" &&
      pack.backend_type !== options.backendType
    ) {
      return false;
    }
    if (normalizedQuery.length === 0) {
      return true;
    }
    const haystack = [
      pack.name,
      pack.id,
      pack.backend_type,
      pack.format,
      pack.description,
      pack.version,
    ]
      .join(" ")
      .toLowerCase();
    return haystack.includes(normalizedQuery);
  });
}

/**
 * Returns installed, host-compatible runtime packs for a given model format (e.g., `"gguf"`).
 */
export function getSelectableRuntimes(
  runtimes: readonly RuntimePackInfo[],
  format: RuntimeFormat = "gguf",
): RuntimePackInfo[] {
  return runtimes.filter(
    (pack) =>
      pack.format === format &&
      pack.compatibility === "compatible" &&
      isRuntimeInstalled(pack),
  );
}

/**
 * Formats a memory capacity value in megabytes to a readable `GB` / `MB` string.
 */
export function formatMemoryMb(
  mb: number | null | undefined,
  fallback = "—",
): string {
  if (mb === null || mb === undefined || !Number.isFinite(mb) || mb <= 0) {
    return fallback;
  }
  if (mb >= 1024) {
    const gb = mb / 1024;
    return `${gb.toFixed(gb >= 100 ? 1 : 2)} GB`;
  }
  return `${Math.round(mb)} MB`;
}

/**
 * Formats a GPU vendor enum into a short display label.
 */
export function formatGpuVendor(vendor: GpuInfo["vendor"]): string {
  switch (vendor) {
    case "nvidia":
      return "NVIDIA";
    case "amd":
      return "AMD";
    case "intel":
      return "Intel";
    case "software":
      return "Software";
    case "other":
      return "GPU";
  }
}

/**
 * Normalizes a runtime version string to include a single leading `v` prefix for semver tags,
 * while preserving upstream build tags like `b13718` as-is.
 */
export function formatRuntimeVersion(version: string): string {
  const trimmed = version.trim();
  if (!trimmed) {
    return "";
  }
  if (/^[vb]\d/i.test(trimmed)) {
    return trimmed;
  }
  return `v${trimmed}`;
}

