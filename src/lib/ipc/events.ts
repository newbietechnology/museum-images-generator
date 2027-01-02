import { isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  JOB_PROGRESS_EVENT,
  MODEL_DOWNLOAD_PROGRESS_EVENT,
  MODEL_MANIFEST_UPDATED_EVENT,
  RUNTIME_DOWNLOAD_PROGRESS_EVENT,
  type JobProgressEvent,
  type ModelDownloadProgressEvent,
  type ModelManifestUpdatedEvent,
  type RuntimeDownloadProgressEvent,
} from "$lib/types/ipc";

async function safeListen<T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return () => {};
  }

  try {
    return await listen<T>(eventName, (event) => {
      handler(event.payload);
    });
  } catch {
    return () => {};
  }
}

/**
 * Subscribes to Rust `job://progress` events.
 * Returns a safe no-op cleanup function outside the Tauri runtime.
 */
export function listenJobProgress(
  handler: (event: JobProgressEvent) => void,
): Promise<UnlistenFn> {
  return safeListen<JobProgressEvent>(JOB_PROGRESS_EVENT, handler);
}

/**
 * Subscribes to Rust `model://download-progress` events.
 * Returns a safe no-op cleanup function outside the Tauri runtime.
 */
export function listenModelDownloadProgress(
  handler: (event: ModelDownloadProgressEvent) => void,
): Promise<UnlistenFn> {
  return safeListen<ModelDownloadProgressEvent>(
    MODEL_DOWNLOAD_PROGRESS_EVENT,
    handler,
  );
}

/**
 * Subscribes to Rust `model://manifest-updated` events emitted after background
 * remote catalog synchronization succeeds.
 * Returns a safe no-op cleanup function outside the Tauri runtime.
 */
export function listenModelManifestUpdated(
  handler: (event: ModelManifestUpdatedEvent) => void,
): Promise<UnlistenFn> {
  return safeListen<ModelManifestUpdatedEvent>(
    MODEL_MANIFEST_UPDATED_EVENT,
    handler,
  );
}

export interface YtPreviewDownloadProgressEvent {
  readonly url: string;
  readonly progress: number;
}

export const YT_PREVIEW_DOWNLOAD_PROGRESS_EVENT =
  "yt://preview-download-progress" as const;

/**
 * Subscribes to Rust `yt://preview-download-progress` events during Step 1 YouTube preview download.
 */
export function listenYtPreviewDownloadProgress(
  handler: (event: YtPreviewDownloadProgressEvent) => void,
): Promise<UnlistenFn> {
  return safeListen<YtPreviewDownloadProgressEvent>(
    YT_PREVIEW_DOWNLOAD_PROGRESS_EVENT,
    handler,
  );
}

/**
 * Subscribes to Rust `runtime://download-progress` events.
 * Returns a safe no-op cleanup function outside the Tauri runtime.
 */
export function listenRuntimeDownloadProgress(
  handler: (event: RuntimeDownloadProgressEvent) => void,
): Promise<UnlistenFn> {
  return safeListen<RuntimeDownloadProgressEvent>(
    RUNTIME_DOWNLOAD_PROGRESS_EVENT,
    handler,
  );
}
