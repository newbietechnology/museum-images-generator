import {
  convertFileSrc,
  invoke,
  isTauri,
  type InvokeArgs,
} from "@tauri-apps/api/core";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  open as openDialog,
  save as saveDialog,
} from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import * as m from "$lib/paraglide/messages";
import type {
  AppErrorCode,
  AppErrorDetails,
  FrontendLogEntry,
  HardwareInfo,
  ImageInfo,
  IpcError,
  JobHandle,
  JobKind,
  JobPayload,
  JobSummary,
  KnownAppErrorCode,
  ModelFeature,
  ModelInfo,
  RawAppError,
  RuntimeChannel,
  RuntimeFormat,
  RuntimePackInfo,
  RuntimeUpdateInfo,
  SaveImagesResult,
  SaveImagesTarget,
  SupportTicketRequest,
  SupportTicketResponse,
} from "$lib/types/ipc";
import type {
  AppSettings,
  PartialAppSettings,
  ThemeMode,
} from "$lib/types/settings";
import type {
  LocalVideoSession,
  TimelineTake,
  YtMetadata,
  YtThumbnailQuality,
} from "$lib/types/thumbnail";
import { SUPPORTED_IMAGE_EXTENSIONS } from "$lib/types/workspace";

/**
 * Structured error thrown by `safeInvoke` after mapping a Rust `AppError`
 * (or unexpected IPC rejection) to a localized Paraglide message and recovery label.
 */
export class IpcAppError extends Error implements IpcError {
  readonly code: AppErrorCode;
  readonly messageKey: string;
  readonly recovery: string;
  readonly details?: AppErrorDetails;

  constructor(error: IpcError, cause?: unknown) {
    super(error.message, cause !== undefined ? { cause } : undefined);
    this.name = "IpcAppError";
    this.code = error.code;
    this.messageKey = error.messageKey;
    this.recovery = error.recovery;
    this.details = error.details;
  }
}

export function isIpcAppError(value: unknown): value is IpcAppError {
  return value instanceof IpcAppError;
}

function isRawAppError(value: unknown): value is RawAppError {
  return (
    typeof value === "object" &&
    value !== null &&
    "code" in value &&
    typeof value.code === "string"
  );
}

function extractDiskSpaceMb(details: AppErrorDetails | undefined): number {
  if (
    typeof details === "object" &&
    details !== null &&
    "needed_mb" in details &&
    typeof details.needed_mb === "number" &&
    Number.isFinite(details.needed_mb)
  ) {
    return details.needed_mb;
  }
  return 0;
}

function extractModelName(details: AppErrorDetails | undefined): string {
  if (typeof details === "string" && details.trim().length > 0) {
    return details.trim();
  }
  return "AI";
}

/**
 * Maps a Rust `AppError.code` and optional structured `details` to a localized
 * `IpcError` descriptor using static Paraglide `m.*()` lookups.
 */
export function resolveAppError(
  code: string | null | undefined,
  details?: AppErrorDetails,
): IpcError {
  switch (code as KnownAppErrorCode) {
    case "ErrImageDecode":
      return {
        code: "ErrImageDecode",
        messageKey: "errors_image_decode_message",
        message: m.errors_image_decode_message(),
        recovery: m.errors_image_decode_recovery(),
        details,
      };
    case "ErrOutputNotWritable":
      return {
        code: "ErrOutputNotWritable",
        messageKey: "errors_output_not_writable_message",
        message: m.errors_output_not_writable_message(),
        recovery: m.errors_output_not_writable_recovery(),
        details,
      };
    case "ErrModelMissing":
      return {
        code: "ErrModelMissing",
        messageKey: "errors_model_missing_message",
        message: m.errors_model_missing_message({
          model: extractModelName(details),
        }),
        recovery: m.errors_model_missing_recovery(),
        details,
      };
    case "ErrModelChecksum":
      return {
        code: "ErrModelChecksum",
        messageKey: "errors_model_checksum_message",
        message: m.errors_model_checksum_message(),
        recovery: m.errors_model_checksum_recovery(),
        details,
      };
    case "ErrDiskSpace":
      return {
        code: "ErrDiskSpace",
        messageKey: "errors_disk_space_message",
        message: m.errors_disk_space_message({
          neededMb: extractDiskSpaceMb(details),
        }),
        recovery: m.errors_disk_space_recovery(),
        details,
      };
    case "ErrGpuExecution":
      return {
        code: "ErrGpuExecution",
        messageKey: "errors_gpu_execution_message",
        message: m.errors_gpu_execution_message(),
        recovery: m.errors_gpu_execution_recovery(),
        details,
      };
    case "ErrYtUnavailable":
      return {
        code: "ErrYtUnavailable",
        messageKey: "errors_yt_unavailable_message",
        message: m.errors_yt_unavailable_message(),
        recovery: m.errors_yt_unavailable_recovery(),
        details,
      };
    case "ErrNetworkOffline":
      return {
        code: "ErrNetworkOffline",
        messageKey: "errors_network_offline_message",
        message: m.errors_network_offline_message(),
        recovery: m.errors_network_offline_recovery(),
        details,
      };
    case "ErrCancelled":
      return {
        code: "ErrCancelled",
        messageKey: "errors_cancelled_message",
        message: m.errors_cancelled_message(),
        recovery: m.errors_cancelled_recovery(),
        details,
      };
    case "ErrValidation":
      return {
        code: "ErrValidation",
        messageKey: "errors_validation_message",
        message: m.errors_validation_message(),
        recovery: m.errors_validation_recovery(),
        details,
      };
    case "ErrSupportSubmit":
      return {
        code: "ErrSupportSubmit",
        messageKey: "errors_support_submit_message",
        message: m.errors_support_submit_message(),
        recovery: m.errors_support_submit_recovery(),
        details,
      };
    default:
      return {
        code: "ErrUnknown",
        messageKey: "errors_unknown_message",
        message: m.errors_unknown_message(),
        recovery: m.errors_unknown_recovery(),
        details,
      };
  }
}

/**
 * Normalizes any rejected Tauri IPC value (serialized Rust `AppError`, JSON string,
 * plain `Error`, or unknown value) into a predictable `IpcAppError`.
 */
export function normalizeIpcError(raw: unknown): IpcAppError {
  if (raw instanceof IpcAppError) {
    return raw;
  }

  if (isRawAppError(raw)) {
    return new IpcAppError(resolveAppError(raw.code, raw.details), raw);
  }

  if (typeof raw === "string") {
    try {
      const parsed: unknown = JSON.parse(raw);
      if (isRawAppError(parsed)) {
        return new IpcAppError(
          resolveAppError(parsed.code, parsed.details),
          raw,
        );
      }
    } catch {
      // Not a JSON-encoded AppError; fall through to unknown error with details.
    }
    return new IpcAppError(resolveAppError("ErrUnknown", raw), raw);
  }

  if (raw instanceof Error) {
    return new IpcAppError(resolveAppError("ErrUnknown", raw.message), raw);
  }

  return new IpcAppError(resolveAppError("ErrUnknown", null), raw);
}

let isLoggingFrontendError = false;

function resolveCurrentRoute(): string {
  if (typeof window === "undefined") {
    return "/";
  }
  const pathname = window.location?.pathname;
  return typeof pathname === "string" && pathname.length > 0 ? pathname : "/";
}

/**
 * Extracts a single-line human-readable detail string from `IpcError.details`, if present.
 */
export function extractIpcErrorDetail(
  details: AppErrorDetails | undefined,
): string | null {
  if (typeof details !== "string") {
    return null;
  }
  const trimmed = details.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function formatIpcErrorLogMessage(error: IpcAppError): string {
  const detail = extractIpcErrorDetail(error.details);
  const detailText = detail ? ` (${detail})` : "";
  return `[${error.code}] ${error.message}${detailText}`;
}

/**
 * Forwards a frontend error or warning to the Rust unified logger (`[FE]` in `app.log`).
 * Calls raw `invoke()` inside `try/catch` with an `isLogging` re-entrancy guard so
 * logging failures can never trigger infinite error loops.
 */
export async function logFrontendError(entry: FrontendLogEntry): Promise<void> {
  if (isLoggingFrontendError || !isTauri()) {
    return;
  }

  const trimmedMessage = entry.message.trim();
  if (trimmedMessage.length === 0) {
    return;
  }

  isLoggingFrontendError = true;
  try {
    await invoke("log_frontend_error", {
      level: entry.level ?? "ERROR",
      source: entry.source,
      route: entry.route ?? resolveCurrentRoute(),
      message: trimmedMessage,
    });
  } catch {
    // Intentionally swallowed to prevent recursive logging loops.
  } finally {
    isLoggingFrontendError = false;
  }
}

/**
 * Typed gateway over Tauri's `invoke()` that normalizes Rust `AppError`
 * rejections into localized `IpcAppError` instances and logs failures to `app.log`.
 */
export async function safeInvoke<T>(
  cmd: string,
  args?: InvokeArgs,
): Promise<T> {
  try {
    if (args === undefined) {
      return await invoke<T>(cmd);
    }
    return await invoke<T>(cmd, args);
  } catch (err) {
    const normalized = normalizeIpcError(err);
    if (cmd !== "log_frontend_error") {
      void logFrontendError({
        level: "ERROR",
        source: `ipc:${cmd}`,
        message: formatIpcErrorLogMessage(normalized),
      });
    }
    throw normalized;
  }
}

/**
 * Returns `true` when running inside the Tauri desktop runtime.
 */
export function isTauriRuntime(): boolean {
  return isTauri();
}

/**
 * Converts a local filesystem path into a Tauri asset protocol URL for `<img src>` previews.
 * Passes through already-resolved `asset:`, `http:`, `https:`, `data:`, or `blob:` URLs.
 */
export function toAssetSrc(filePath: string | null | undefined): string {
  if (!filePath) {
    return "";
  }
  const trimmed = filePath.trim();
  if (trimmed.length === 0) {
    return "";
  }
  if (/^(asset|https?|data|blob):/i.test(trimmed)) {
    return trimmed;
  }
  return convertFileSrc(trimmed);
}

/**
 * Loads persisted application settings from `$APPCONFIG/settings.json`.
 */
export async function getSettings(): Promise<AppSettings> {
  return safeInvoke<AppSettings>("get_settings");
}

/**
 * Applies and atomically persists a partial settings patch on the Rust backend.
 */
export async function updateSettings(
  patch: PartialAppSettings,
): Promise<AppSettings> {
  return safeInvoke<AppSettings>("update_settings", { patch });
}

/**
 * Probes host hardware capabilities offline (OS, arch, cores, RAM, GPU, DirectML readiness).
 */
export async function getHardwareInfo(): Promise<HardwareInfo> {
  return safeInvoke<HardwareInfo>("get_hardware_info");
}

/**
 * Clears cached temporary files under `$APPCACHE` and returns the total bytes freed.
 */
export async function clearCache(): Promise<number> {
  return safeInvoke<number>("clear_cache");
}

/**
 * Lists curated local AI models merged with installation status and active defaults.
 */
export async function listModels(): Promise<ModelInfo[]> {
  return safeInvoke<ModelInfo[]>("list_models");
}

/**
 * Starts a resumable, SHA-256-verified download for a curated AI model.
 */
export async function downloadModel(modelId: string): Promise<void> {
  return safeInvoke<void>("download_model", { modelId });
}

/**
 * Cancels an active model download, preserving partial bytes for resume.
 */
export async function cancelModelDownload(modelId: string): Promise<boolean> {
  return safeInvoke<boolean>("cancel_model_download", { modelId });
}

/**
 * Deletes an installed model from `model_storage_dir` unless locked by an active job.
 */
export async function deleteModel(modelId: string): Promise<void> {
  return safeInvoke<void>("delete_model", { modelId });
}

/**
 * Sets the active default model for a feature slot and persists it in `settings.json`.
 */
export async function setDefaultModel(
  feature: ModelFeature,
  modelId: string,
): Promise<void> {
  return safeInvoke<void>("set_default_model", { feature, modelId });
}

/**
 * Validates and imports a local `.onnx` or `.gguf` model file into canonical `model_storage_dir`.
 */
export async function importModel(
  feature: ModelFeature,
  sourcePath: string,
): Promise<ModelInfo> {
  return safeInvoke<ModelInfo>("import_model", { feature, sourcePath });
}

/**
 * Lists downloadable runtime extension packs for `channel` (or the persisted channel),
 * enriched with host hardware compatibility, installation state, and active status.
 */
export async function listRuntimes(
  channel?: RuntimeChannel,
): Promise<RuntimePackInfo[]> {
  return safeInvoke<RuntimePackInfo[]>(
    "list_runtimes",
    channel !== undefined ? { channel } : {},
  );
}

/**
 * Downloads, SHA-256 verifies, extracts, and installs a runtime extension pack,
 * emitting `runtime://download-progress` events throughout the lifecycle.
 */
export async function installRuntime(
  runtimeId: string,
  channel?: RuntimeChannel,
): Promise<RuntimePackInfo> {
  return safeInvoke<RuntimePackInfo>(
    "install_runtime",
    channel !== undefined ? { runtimeId, channel } : { runtimeId },
  );
}

/**
 * Sets the active installed runtime pack for `runtimeFormat` (e.g., `"gguf"`)
 * and atomically persists it in `$APPCONFIG/settings.json`.
 */
export async function setActiveRuntime(
  runtimeFormat: RuntimeFormat,
  runtimeId: string,
): Promise<AppSettings> {
  return safeInvoke<AppSettings>("set_active_runtime", {
    runtimeFormat,
    runtimeId,
  });
}

/**
 * Checks available runtime extension pack updates for `channel` (`stable` / `beta`).
 */
export async function checkRuntimeUpdates(
  channel: RuntimeChannel,
): Promise<RuntimeUpdateInfo[]> {
  return safeInvoke<RuntimeUpdateInfo[]>("check_runtime_updates", { channel });
}

/**
 * Enqueues a background job onto the Rust Tokio/Rayon job queue.
 */
export async function enqueueJob(
  kind: JobKind,
  payload: JobPayload = {},
): Promise<JobHandle> {
  return safeInvoke<JobHandle>("enqueue_job", { kind, payload });
}

/**
 * Requests cancellation of an active or queued background job by its `jobId`.
 */
export async function cancelJob(jobId: string): Promise<boolean> {
  return safeInvoke<boolean>("cancel_job", { jobId });
}

/**
 * Lists all tracked background jobs in enqueue order from the Rust backend.
 */
export async function listJobs(): Promise<JobSummary[]> {
  return safeInvoke<JobSummary[]>("list_jobs");
}

/**
 * Inspects an image file on Rust and returns its metadata and cached preview path.
 */
export async function getImageInfo(path: string): Promise<ImageInfo> {
  return safeInvoke<ImageInfo>("get_image_info", { path });
}

/**
 * Submits a user-initiated support ticket through the Rust support transport.
 */
export async function submitSupportTicket(
  request: SupportTicketRequest,
): Promise<SupportTicketResponse> {
  return safeInvoke<SupportTicketResponse>("submit_support_ticket", {
    request,
  });
}

/**
 * Validates a YouTube URL and fetches video metadata (chapters, captions availability,
 * and official thumbnail variants) via the Rust `yt-dlp` sidecar.
 */
export async function ytFetchMetadata(url: string): Promise<YtMetadata> {
  return safeInvoke<YtMetadata>("yt_fetch_metadata", { url });
}

/**
 * Downloads an official YouTube thumbnail (`maxres`, `sd`, `hq`, `mq`) without downloading
 * the video and writes it atomically into `outputDir` with `AutoRename`.
 */
export async function ytDownloadOfficialThumbnail(
  url: string,
  quality: YtThumbnailQuality,
  outputDir: string,
): Promise<string> {
  return safeInvoke<string>("yt_download_official_thumbnail", {
    url,
    quality,
    outputDir,
  });
}

/**
 * Generates 3–5 YouTube video title suggestions for an active `/thumbnail` session using
 * the local `llama.cpp` VLM runtime (`FR-YT-07`).
 */
export async function ytGenerateVideoTitles(
  sessionId: string,
  thumbnailHeadline: string,
  language: string,
): Promise<string[]> {
  return safeInvoke<string[]>("yt_generate_video_titles", {
    sessionId,
    thumbnailHeadline,
    language,
  });
}

/**
 * Validates and stages a local video file (`.mp4`, `.mkv`, `.webm`, `.mov`) into an isolated
 * `$APPCACHE/yt_sessions/<uuid>/` session via bundled LGPL `ffmpeg` without modifying the source.
 */
export async function ytPrepareLocalVideo(
  sourcePath: string,
): Promise<LocalVideoSession> {
  return safeInvoke<LocalVideoSession>("yt_prepare_local_video", {
    sourcePath,
  });
}

/**
 * Downloads a temporary `<= 720p` YouTube video-only stream into `$APPCACHE/yt_sessions/<uuid>/`
 * for Step 1 `Video Edit` timeline preview (captions remain decoupled).
 */
export async function ytPrepareYoutubeVideo(
  url: string,
): Promise<LocalVideoSession> {
  return safeInvoke<LocalVideoSession>("yt_prepare_youtube_video", { url });
}

/**
 * Cancels any active Step 1 YouTube preview download immediately.
 */
export async function ytCancelPreviewDownload(): Promise<boolean> {
  return safeInvoke<boolean>("yt_cancel_preview_download");
}

/**
 * Captures a timeline frame preview ("take", max 6 per session) at `timestampSec`.
 */
export async function ytCaptureTimelineTake(
  sessionId: string,
  timestampSec: number,
): Promise<TimelineTake> {
  return safeInvoke<TimelineTake>("yt_capture_timeline_take", {
    sessionId,
    timestampSec,
  });
}

/**
 * Removes a captured timeline take from an active staged session.
 */
export async function ytRemoveTimelineTake(
  sessionId: string,
  takeId: string,
): Promise<boolean> {
  return safeInvoke<boolean>("yt_remove_timeline_take", {
    sessionId,
    takeId,
  });
}

/**
 * Discards an active staged Step 1 video session and deletes `$APPCACHE/yt_sessions/<uuid>/`.
 */
export async function ytDiscardStagedSession(
  sessionId: string,
): Promise<number> {
  return safeInvoke<number>("yt_discard_staged_session", { sessionId });
}

/**
 * Updates the local `yt-dlp` sidecar override under `$APPDATA/bin/` with SHA-256 verification
 * against official GitHub releases and returns the verified version string.
 */
export async function updateYtdlp(): Promise<string> {
  return safeInvoke<string>("update_ytdlp");
}

function normalizeRevealTarget(rawPath: string): string {
  const trimmed = rawPath.trim();
  if (trimmed.length === 0) {
    throw new Error("Path to reveal must not be empty");
  }
  if (trimmed.includes("\0")) {
    throw new Error("Path to reveal contains an invalid null byte");
  }
  return trimmed;
}

/**
 * Reveals one or more saved output paths in the native OS file manager (Windows Explorer)
 * via `tauri-plugin-opener` (`opener:allow-reveal-item-in-dir`).
 */
export async function revealInExplorer(path: string | string[]): Promise<void> {
  const normalized = Array.isArray(path)
    ? path.map(normalizeRevealTarget)
    : normalizeRevealTarget(path);

  if (Array.isArray(normalized) && normalized.length === 0) {
    throw new Error("At least one path is required to reveal in Explorer");
  }

  if (!isTauri()) {
    return;
  }

  await revealItemInDir(normalized);
}

/**
 * Synchronizes the native Tauri window chrome theme when supported.
 * Passes `null` for `"system"` so the OS preference controls window chrome.
 */
export async function syncWindowTheme(theme: ThemeMode): Promise<void> {
  if (!isTauri()) {
    return;
  }

  try {
    await getCurrentWindow().setTheme(theme === "system" ? null : theme);
  } catch {
    // Non-fatal: window chrome theme sync may be unavailable in some environments.
  }
}

export interface PickFilesDialogOptions {
  multiple?: boolean;
  extensions?: readonly string[];
  filterName?: string;
  defaultPath?: string;
}

/**
 * Opens the native OS file picker via `@tauri-apps/plugin-dialog` and returns
 * selected file paths (empty array when cancelled or outside Tauri runtime).
 */
export async function pickFilesDialog(
  options: PickFilesDialogOptions = {},
): Promise<string[]> {
  if (!isTauri()) {
    return [];
  }

  const extensions =
    options.extensions && options.extensions.length > 0
      ? [...options.extensions]
      : [...SUPPORTED_IMAGE_EXTENSIONS];

  const selected = await openDialog({
    directory: false,
    multiple: options.multiple ?? false,
    defaultPath: options.defaultPath,
    filters: [{ name: options.filterName ?? "Images", extensions }],
  });

  if (selected === null) {
    return [];
  }
  return Array.isArray(selected) ? selected : [selected];
}

/**
 * Atomically saves one or more output images to a user-selected file path or directory.
 */
export async function saveImages(
  target: SaveImagesTarget,
): Promise<SaveImagesResult> {
  return safeInvoke<SaveImagesResult>("save_images", { target });
}

export interface PickSaveFileDialogOptions {
  defaultPath?: string;
  extensions?: readonly string[];
}

/**
 * Opens the native OS Save dialog via `@tauri-apps/plugin-dialog` and returns
 * the chosen file path (`null` when cancelled or outside Tauri runtime).
 */
export async function pickSaveFileDialog(
  options: PickSaveFileDialogOptions = {},
): Promise<string | null> {
  if (!isTauri()) {
    return null;
  }

  const filters =
    options.extensions && options.extensions.length > 0
      ? [{ name: "Image", extensions: [...options.extensions] }]
      : undefined;

  const selected = await saveDialog({
    defaultPath: options.defaultPath,
    filters,
  });

  if (typeof selected === "string" && selected.trim().length > 0) {
    return selected;
  }
  return null;
}

/**
 * Opens the native OS folder picker via `@tauri-apps/plugin-dialog` and returns
 * the selected directory path (`null` when cancelled or outside Tauri runtime).
 */
export async function pickFolderDialog(
  defaultPath?: string,
): Promise<string | null> {
  if (!isTauri()) {
    return null;
  }

  const selected = await openDialog({
    directory: true,
    multiple: false,
    defaultPath,
  });

  if (typeof selected === "string" && selected.trim().length > 0) {
    return selected;
  }
  return null;
}

export interface FileDropHandlers {
  onEnter?: () => void;
  onLeave?: () => void;
  onDrop: (paths: string[]) => void;
}

/**
 * Subscribes to native Tauri webview drag-and-drop events.
 * Returns a no-op cleanup function outside the Tauri desktop runtime.
 */
export async function listenFileDrop(
  handlers: FileDropHandlers,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return () => { };
  }

  try {
    return await getCurrentWebview().onDragDropEvent((event) => {
      const payload = event.payload;
      if (payload.type === "enter" || payload.type === "over") {
        handlers.onEnter?.();
      } else if (payload.type === "leave") {
        handlers.onLeave?.();
      } else if (payload.type === "drop") {
        handlers.onDrop(payload.paths);
      }
    });
  } catch {
    return () => { };
  }
}
