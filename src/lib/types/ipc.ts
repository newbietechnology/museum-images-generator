import type { ExecutionProvider, RuntimeChannel } from "./settings";
export type { RuntimeChannel } from "./settings";

/**
 * Centralized TypeScript IPC, error, image, job, download, and support DTOs
 * mirroring `src-tauri/src/model/*.rs`.
 */

export const JOB_PROGRESS_EVENT = "job://progress" as const;
export const MODEL_DOWNLOAD_PROGRESS_EVENT = "model://download-progress" as const;
export const MODEL_MANIFEST_UPDATED_EVENT = "model://manifest-updated" as const;
export const RUNTIME_DOWNLOAD_PROGRESS_EVENT = "runtime://download-progress" as const;

export type KnownAppErrorCode =
  | "ErrImageDecode"
  | "ErrOutputNotWritable"
  | "ErrModelMissing"
  | "ErrModelChecksum"
  | "ErrDiskSpace"
  | "ErrGpuExecution"
  | "ErrYtUnavailable"
  | "ErrNetworkOffline"
  | "ErrCancelled"
  | "ErrValidation"
  | "ErrSupportSubmit";

export type AppErrorCode = KnownAppErrorCode | "ErrUnknown";

export type AppErrorDetails =
  | string
  | { needed_mb: number }
  | Record<string, unknown>
  | null;

export interface RawAppError {
  code: string;
  details?: AppErrorDetails;
}

export interface IpcError {
  code: AppErrorCode;
  messageKey: string;
  message: string;
  recovery: string;
  details?: AppErrorDetails;
}

export type JobKind =
  | "upscale"
  | "remove_bg"
  | "compress"
  | "convert"
  | "inpaint"
  | "yt_analyze";

export type JobStatus =
  | "queued"
  | "running"
  | "completed"
  | "failed"
  | "cancelled";

export type MessageParam = string | number;

export interface JobPayload {
  inputs?: string[];
  output_dir?: string | null;
  options?: Record<string, unknown>;
}

export interface JobHandle {
  job_id: string;
}

export interface JobSummary {
  job_id: string;
  kind: JobKind;
  status: JobStatus;
  /** Normalized progress ratio in `[0.0, 1.0]`. */
  progress: number;
  message_key: string;
  item_index: number;
  item_total: number;
  error_code?: string | null;
}

export interface JobProgressEvent {
  job_id: string;
  kind: JobKind;
  status: JobStatus;
  /** Normalized progress ratio in `[0.0, 1.0]`. */
  progress: number;
  message_key: string;
  message_params?: Record<string, MessageParam>;
  item_index: number;
  item_total: number;
  result?: Record<string, unknown> | null;
  error_code?: string | null;
}

export interface RgbColor {
  r: number;
  g: number;
  b: number;
}

export interface ImageInfo {
  width: number;
  height: number;
  format: string;
  size_bytes: number;
  has_alpha: boolean;
  preview_path: string;
}

export type SaveImagesTarget =
  | {
      mode: "single_file";
      source_path: string;
      destination_path: string;
    }
  | {
      mode: "directory";
      source_paths: string[];
      destination_dir: string;
    }
  | {
      mode: "base64_file";
      data_base64: string;
      destination_path: string;
      max_bytes?: number;
      auto_optimize_jpeg?: boolean;
    };

export interface SaveImageFailure {
  source_path: string;
  error_code: string;
  message: string;
}

export interface SaveImagesResult {
  saved_count: number;
  saved_paths: string[];
  destination: string;
  failures: SaveImageFailure[];
}

export interface CpuInfo {
  name: string;
  arch: string;
  logicalCores: number;
  simdFeatures: string[];
  compatible: boolean;
}

export type GpuVendor = "nvidia" | "amd" | "intel" | "software" | "other";

export interface GpuInfo {
  name: string;
  vendor: GpuVendor;
  vramMb: number | null;
  hardwareAccelerated: boolean;
}

export interface HardwareInfo {
  os: string;
  arch: string;
  logicalCores: number;
  totalMemoryMb: number | null;
  gpuName: string | null;
  cpu: CpuInfo;
  ramMb: number | null;
  vramMb: number | null;
  gpus: GpuInfo[];
  directmlAvailable: boolean;
  recommendedProvider: ExecutionProvider;
  activeEp: ExecutionProvider;
}

export type ModelFeature =
  | "remove_bg"
  | "upscale"
  | "erase_object"
  | "yt_face_scoring"
  | "yt_context_vlm"
  | "yt_transcript"
  | "yt_generative";

export type ModelFormat = "onnx" | "gguf" | "ggml";

export type ModelInstallStatus =
  | "not_installed"
  | "downloading"
  | "verifying"
  | "installed"
  | "update_available";

export type ModelManifestSource = "embedded" | "cache" | "remote";

export interface ModelInfo {
  id: string;
  name: string;
  feature: ModelFeature;
  version: string;
  format: ModelFormat;
  url: string;
  sha256: string;
  size_bytes: number;
  license: string;
  default: boolean;
  is_active_default: boolean;
  min_ram_mb: number;
  status: ModelInstallStatus;
  installed_path: string | null;
  bytes_on_disk: number;
}

export type ModelDownloadStatus =
  | "downloading"
  | "verifying"
  | "completed"
  | "failed"
  | "cancelled";

export interface ModelDownloadProgressEvent {
  model_id: string;
  status: ModelDownloadStatus;
  bytes_downloaded: number;
  total_bytes: number;
  speed_bps: number;
  error_code?: string | null;
}

export interface ModelManifestUpdatedEvent {
  manifest_version: number;
  updated_at: string;
  source: ModelManifestSource;
  model_count: number;
}

export type RuntimeFormat = "gguf" | "whisper" | "stable_diffusion";

export type RuntimeBackendType = "cpu" | "rocm" | "vulkan" | "cuda";

export type RuntimeCompatibility = "compatible" | "non_compatible";

export type RuntimeInstallStatus =
  | "not_installed"
  | "downloading"
  | "verifying"
  | "extracting"
  | "installed"
  | "update_available";

export interface RuntimePackInfo {
  id: string;
  name: string;
  format: RuntimeFormat;
  backend_type: RuntimeBackendType;
  channel: RuntimeChannel;
  version: string;
  installed_version: string | null;
  description: string;
  release_notes: string;
  compatibility: RuntimeCompatibility;
  compatibility_reason: string | null;
  status: RuntimeInstallStatus;
  size_bytes: number;
  license: string;
  installed_path: string | null;
  entrypoint_path: string | null;
  is_active: boolean;
}

export interface RuntimeUpdateInfo {
  runtime_id: string;
  name: string;
  backend_type: RuntimeBackendType;
  channel: RuntimeChannel;
  installed_version: string | null;
  latest_version: string;
  update_available: boolean;
  release_notes: string;
  size_bytes: number;
  compatibility: RuntimeCompatibility;
}

export type RuntimeDownloadStatus =
  | "downloading"
  | "verifying"
  | "extracting"
  | "completed"
  | "failed"
  | "cancelled";

export interface RuntimeDownloadProgressEvent {
  runtime_id: string;
  version: string;
  status: RuntimeDownloadStatus;
  bytes_downloaded: number;
  total_bytes: number;
  speed_bps: number;
  error_code?: string | null;
}

export type LogLevel = "ERROR" | "WARN" | "INFO";

export interface FrontendLogEntry {
  level?: LogLevel;
  source: string;
  route?: string;
  message: string;
}

export type SupportTransportMode = "live" | "mock";

export interface SupportTicketRequest {
  email: string;
  description: string;
  imagePath?: string | null;
  activeRoute: string;
  includeLog: boolean;
  activeLanguage?: string | null;
  activeTheme?: string | null;
  activeProfile?: string | null;
}

export interface SupportTicketResponse {
  ticketId: string;
  mode: SupportTransportMode;
}

export function isTerminalJobStatus(status: JobStatus): boolean {
  return (
    status === "completed" || status === "failed" || status === "cancelled"
  );
}
