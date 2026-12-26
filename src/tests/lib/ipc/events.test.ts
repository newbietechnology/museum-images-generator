import { describe, expect, it, vi } from "vitest";
import {
  listenJobProgress,
  listenModelDownloadProgress,
  listenModelManifestUpdated,
  listenRuntimeDownloadProgress,
} from "$lib/ipc/events";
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
import {
  emitMockTauriEvent,
  mockIsTauri,
  mockListen,
} from "../../tauri-mocks";

describe("IPC events", () => {
  it("returns safe no-op unlisten functions outside the Tauri runtime", async () => {
    mockIsTauri.mockReturnValue(false);
    const onJob = vi.fn();
    const onModel = vi.fn();
    const onRuntime = vi.fn();

    const unlistenJob = await listenJobProgress(onJob);
    const unlistenModel = await listenModelDownloadProgress(onModel);
    const unlistenRuntime = await listenRuntimeDownloadProgress(onRuntime);

    expect(mockListen).not.toHaveBeenCalled();

    unlistenJob();
    unlistenModel();
    unlistenRuntime();
    expect(onJob).not.toHaveBeenCalled();
    expect(onModel).not.toHaveBeenCalled();
    expect(onRuntime).not.toHaveBeenCalled();
  });

  it("subscribes to job://progress and unsubscribes cleanly in Tauri runtime", async () => {
    mockIsTauri.mockReturnValue(true);
    const received: JobProgressEvent[] = [];

    const unlisten = await listenJobProgress((event) => {
      received.push(event);
    });

    const payload: JobProgressEvent = {
      job_id: "job-1",
      kind: "compress",
      status: "running",
      progress: 0.4,
      message_key: "common_job_status_running",
      item_index: 2,
      item_total: 5,
    };

    emitMockTauriEvent(JOB_PROGRESS_EVENT, payload);
    expect(received).toEqual([payload]);

    unlisten();
    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      ...payload,
      status: "completed",
      progress: 1,
    });
    expect(received).toHaveLength(1);
  });

  it("subscribes to model://download-progress, model://manifest-updated, and runtime://download-progress", async () => {
    mockIsTauri.mockReturnValue(true);
    const modelEvents: ModelDownloadProgressEvent[] = [];
    const manifestEvents: ModelManifestUpdatedEvent[] = [];
    const runtimeEvents: RuntimeDownloadProgressEvent[] = [];

    const unlistenModel = await listenModelDownloadProgress((event) => {
      modelEvents.push(event);
    });
    const unlistenManifest = await listenModelManifestUpdated((event) => {
      manifestEvents.push(event);
    });
    const unlistenRuntime = await listenRuntimeDownloadProgress((event) => {
      runtimeEvents.push(event);
    });

    const modelPayload: ModelDownloadProgressEvent = {
      model_id: "birefnet-lite",
      status: "downloading",
      bytes_downloaded: 1024,
      total_bytes: 4096,
      speed_bps: 512,
      error_code: null,
    };
    const manifestPayload: ModelManifestUpdatedEvent = {
      manifest_version: 2,
      updated_at: "2026-12-26T12:00:00Z",
      source: "remote",
      model_count: 4,
    };
    const runtimePayload: RuntimeDownloadProgressEvent = {
      runtime_id: "llama-cpp-vulkan-win-x64",
      version: "b5420",
      status: "verifying",
      bytes_downloaded: 8192,
      total_bytes: 8192,
      speed_bps: 0,
      error_code: null,
    };

    emitMockTauriEvent(MODEL_DOWNLOAD_PROGRESS_EVENT, modelPayload);
    emitMockTauriEvent(MODEL_MANIFEST_UPDATED_EVENT, manifestPayload);
    emitMockTauriEvent(RUNTIME_DOWNLOAD_PROGRESS_EVENT, runtimePayload);

    expect(modelEvents).toEqual([modelPayload]);
    expect(manifestEvents).toEqual([manifestPayload]);
    expect(runtimeEvents).toEqual([runtimePayload]);

    unlistenModel();
    unlistenManifest();
    unlistenRuntime();
  });

  it("returns a no-op cleanup if Tauri listen() rejects", async () => {
    mockIsTauri.mockReturnValue(true);
    mockListen.mockRejectedValueOnce(new Error("event bus unavailable"));

    const unlisten = await listenJobProgress(vi.fn());
    expect(() => unlisten()).not.toThrow();
  });
});
