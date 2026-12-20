import {
  SUPPORTED_IMAGE_EXTENSIONS,
  type WorkspaceSelectedFiles,
} from "$lib/types/workspace";

/**
 * Extracts the last path segment (filename or folder name) from a Windows or POSIX path.
 */
export function getBasename(rawPath: string): string {
  const trimmed = rawPath.trim().replace(/[\\/]+$/, "");
  if (trimmed.length === 0) {
    return "";
  }
  const segments = trimmed.split(/[\\/]/);
  return segments[segments.length - 1] ?? "";
}

/**
 * Returns the lowercase file extension without a leading dot, or an empty string
 * when the path has no extension (including dotfiles such as `.gitignore`).
 */
export function getFileExtension(rawPath: string): string {
  const basename = getBasename(rawPath);
  const dotIndex = basename.lastIndexOf(".");
  if (dotIndex <= 0 || dotIndex === basename.length - 1) {
    return "";
  }
  return basename.slice(dotIndex + 1).toLowerCase();
}

/**
 * Filters a list of dropped or picked file paths to only supported image extensions,
 * preserving first-seen order and counting unsupported entries.
 */
export function filterSupportedImagePaths(
  rawPaths: readonly string[],
  acceptedExtensions: readonly string[] = SUPPORTED_IMAGE_EXTENSIONS,
): WorkspaceSelectedFiles {
  const allowed = new Set(
    acceptedExtensions.map((ext) => ext.replace(/^\./, "").toLowerCase()),
  );
  const seen = new Set<string>();
  const paths: string[] = [];
  let skippedCount = 0;

  for (const rawPath of rawPaths) {
    const trimmed = rawPath.trim();
    if (trimmed.length === 0) {
      continue;
    }
    if (seen.has(trimmed)) {
      continue;
    }
    seen.add(trimmed);

    const ext = getFileExtension(trimmed);
    if (ext.length > 0 && allowed.has(ext)) {
      paths.push(trimmed);
    } else {
      skippedCount += 1;
    }
  }

  return { paths, skippedCount };
}

/**
 * Formats a byte count into a compact human-readable label (e.g., `380 KB`, `4.2 MB`).
 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }

  const units = ["B", "KB", "MB", "GB", "TB"] as const;
  let value = bytes;
  let unitIndex = 0;

  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }

  if (unitIndex === 0) {
    return `${Math.round(value)} B`;
  }

  const formatted = value >= 100 ? value.toFixed(0) : value.toFixed(1);
  return `${formatted.replace(/\.0$/, "")} ${units[unitIndex]}`;
}
