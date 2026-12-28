/**
 * Centralized TypeScript types for the shared 3-zone / 4-step tool workspace
 * (`src/lib/components/workspace/`).
 */

export const SUPPORTED_IMAGE_EXTENSIONS = [
  "png",
  "jpg",
  "jpeg",
  "webp",
  "bmp",
  "tif",
  "tiff",
  "gif",
  "ico",
  "avif",
] as const;

export type SupportedImageExtension =
  (typeof SUPPORTED_IMAGE_EXTENSIONS)[number];

export const SUPPORTED_IMAGE_FORMAT_LABELS =
  "PNG, JPEG, WebP, BMP, TIFF, GIF, ICO, AVIF";

export type WorkspaceStep = "upload" | "configure" | "loading" | "result";

export interface WorkspaceSelectedFiles {
  paths: string[];
  skippedCount: number;
  truncatedCount?: number;
}

export interface WorkspaceResultSummary {
  mode: "single" | "batch";
  totalCount: number;
  succeededCount: number;
  failedCount: number;
  cancelledCount?: number;
  summaryText?: string;
  warningText?: string;
  outputPaths: string[];
}

export type BatchItemStatus =
  | "pending"
  | "processing"
  | "completed"
  | "skipped"
  | "failed";

export interface BatchQueueItem {
  id: string;
  inputPath: string;
  outputPath?: string | null;
  previewSrc?: string | null;
  format?: string | null;
  hasAlpha?: boolean | null;
  width?: number | null;
  height?: number | null;
  originalSizeBytes?: number | null;
  outputSizeBytes?: number | null;
  bytesSaved?: number | null;
  percentSaved?: number | null;
  status: BatchItemStatus;
  warningText?: string | null;
  errorText?: string | null;
}
