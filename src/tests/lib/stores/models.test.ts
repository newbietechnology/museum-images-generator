import { beforeEach, describe, expect, it } from "vitest";
import { setLocale } from "$lib/paraglide/runtime";
import { createModelsStore } from "$lib/stores/models.svelte";
import {
  MODEL_DOWNLOAD_PROGRESS_EVENT,
  MODEL_MANIFEST_UPDATED_EVENT,
  type ModelDownloadProgressEvent,
  type ModelInfo,
  type ModelManifestUpdatedEvent,
} from "$lib/types/ipc";
import {
  emitMockTauriEvent,
  mockInvoke,
  mockIsTauri,
} from "../../tauri-mocks";

async function flushAsyncWork(): Promise<void> {
  await new Promise((resolve) => {
    setTimeout(resolve, 0);
  });
}

function makeModel(overrides: Partial<ModelInfo> = {}): ModelInfo {
  return {
    id: "birefnet-lite",
    name: "BiRefNet-lite",
    feature: "remove_bg",
    version: "1.0.0",
    format: "onnx",
    url: "https://example.com/birefnet.onnx",
    sha256: "b".repeat(64),
    size_bytes: 114_538_221,
    license: "MIT",
    default: true,
    is_active_default: true,
    min_ram_mb: 4096,
    status: "not_installed",
    installed_path: null,
    bytes_on_disk: 0,
    ...overrides,
  };
}

describe("modelsStore", () => {
  let store: ReturnType<typeof createModelsStore>;

  beforeEach(() => {
    void setLocale("en", { reload: false });
    store = createModelsStore();
  });

  it("subscribes to model events, hydrates via list_models, and tracks live download progress", async () => {
    mockIsTauri.mockReturnValue(true);
    const catalog = [
      makeModel({ id: "birefnet-lite", status: "not_installed" }),
      makeModel({
        id: "realesr-general-x4v3",
        name: "Real-ESRGAN General x4v3",
        feature: "upscale",
        status: "installed",
        installed_path: "C:\\models\\realesr.onnx",
        bytes_on_disk: 4_866_417,
      }),
    ];
    mockInvoke.mockResolvedValueOnce(catalog);

    const unsubscribe = store.subscribe();
    expect(store.listening).toBe(true);
    await flushAsyncWork();

    expect(mockInvoke).toHaveBeenCalledWith("list_models");
    expect(store.models).toHaveLength(2);
    expect(store.isFeatureReady("upscale")).toBe(true);
    expect(store.isFeatureReady("remove_bg")).toBe(false);
    expect(store.totalInstalledBytes).toBe(4_866_417);

    // Emit downloading -> verifying -> completed
    const downloading: ModelDownloadProgressEvent = {
      model_id: "birefnet-lite",
      status: "downloading",
      bytes_downloaded: 57_000_000,
      total_bytes: 114_538_221,
      speed_bps: 10_485_760,
    };
    emitMockTauriEvent(MODEL_DOWNLOAD_PROGRESS_EVENT, downloading);
    expect(store.getModel("birefnet-lite")?.status).toBe("downloading");
    expect(store.getProgress("birefnet-lite")).toEqual(downloading);
    expect(store.hasActiveDownloads).toBe(true);

    emitMockTauriEvent(MODEL_DOWNLOAD_PROGRESS_EVENT, {
      ...downloading,
      status: "verifying",
      bytes_downloaded: 114_538_221,
    });
    expect(store.getModel("birefnet-lite")?.status).toBe("verifying");

    const updatedCatalog = [
      makeModel({
        id: "birefnet-lite",
        status: "installed",
        installed_path: "C:\\models\\birefnet.onnx",
        bytes_on_disk: 114_538_221,
      }),
      catalog[1],
    ];
    mockInvoke.mockResolvedValueOnce(updatedCatalog);

    emitMockTauriEvent(MODEL_DOWNLOAD_PROGRESS_EVENT, {
      model_id: "birefnet-lite",
      status: "completed",
      bytes_downloaded: 114_538_221,
      total_bytes: 114_538_221,
      speed_bps: 0,
    });
    await flushAsyncWork();

    expect(store.getModel("birefnet-lite")?.status).toBe("installed");
    expect(store.getProgress("birefnet-lite")).toBeUndefined();
    expect(store.isFeatureReady("remove_bg")).toBe(true);
    expect(store.hasActiveDownloads).toBe(false);

    // Manifest update event triggers a catalog refresh
    mockInvoke.mockResolvedValueOnce(updatedCatalog);
    const manifestEvent: ModelManifestUpdatedEvent = {
      manifest_version: 2,
      updated_at: "2026-12-26T12:00:00Z",
      source: "remote",
      model_count: 2,
    };
    emitMockTauriEvent(MODEL_MANIFEST_UPDATED_EVENT, manifestEvent);
    await flushAsyncWork();

    expect(store.lastManifestUpdate).toEqual(manifestEvent);
    expect(mockInvoke).toHaveBeenCalledTimes(3);

    unsubscribe();
    expect(store.listening).toBe(false);
  });

  it("handles cancelled pause state and failed SHA-256 verification events", async () => {
    mockIsTauri.mockReturnValue(true);
    mockInvoke.mockResolvedValueOnce([
      makeModel({ id: "birefnet-lite", status: "not_installed" }),
    ]);

    const unsubscribe = store.subscribe();
    await flushAsyncWork();

    emitMockTauriEvent(MODEL_DOWNLOAD_PROGRESS_EVENT, {
      model_id: "birefnet-lite",
      status: "cancelled",
      bytes_downloaded: 40_000_000,
      total_bytes: 114_538_221,
      speed_bps: 0,
    });

    expect(store.isPaused("birefnet-lite")).toBe(true);
    expect(store.getModel("birefnet-lite")?.status).toBe("not_installed");
    expect(store.getProgress("birefnet-lite")?.bytes_downloaded).toBe(40_000_000);

    emitMockTauriEvent(MODEL_DOWNLOAD_PROGRESS_EVENT, {
      model_id: "birefnet-lite",
      status: "failed",
      bytes_downloaded: 0,
      total_bytes: 114_538_221,
      speed_bps: 0,
      error_code: "ErrModelChecksum",
    });

    expect(store.isPaused("birefnet-lite")).toBe(false);
    expect(store.getModelError("birefnet-lite")).toMatch(/SHA-256/i);
    expect(store.error).toMatch(/SHA-256/i);

    unsubscribe();
  });

  it("invokes download, pause, cancel, setDefault, and delete commands", async () => {
    mockIsTauri.mockReturnValue(true);
    const removeBgA = makeModel({
      id: "birefnet-lite",
      status: "installed",
      is_active_default: true,
    });
    const removeBgB = makeModel({
      id: "isnet-general",
      name: "IS-Net General",
      status: "installed",
      default: false,
      is_active_default: false,
    });
    store.setModels([removeBgA, removeBgB]);

    // Set default
    mockInvoke
      .mockResolvedValueOnce(undefined)
      .mockResolvedValueOnce([
        { ...removeBgA, is_active_default: false },
        { ...removeBgB, is_active_default: true },
      ]);
    const defaultOk = await store.setDefault("remove_bg", "isnet-general");
    expect(defaultOk).toBe(true);
    expect(mockInvoke).toHaveBeenCalledWith("set_default_model", {
      feature: "remove_bg",
      modelId: "isnet-general",
    });
    expect(store.getDefaultModel("remove_bg")?.id).toBe("isnet-general");

    // Delete
    mockInvoke
      .mockResolvedValueOnce(undefined)
      .mockResolvedValueOnce([
        { ...removeBgA, status: "not_installed", is_active_default: false },
        { ...removeBgB, is_active_default: true },
      ]);
    const removed = await store.remove("birefnet-lite");
    expect(removed).toBe(true);
    expect(mockInvoke).toHaveBeenCalledWith("delete_model", {
      modelId: "birefnet-lite",
    });

    // Pause / cancel
    mockInvoke.mockResolvedValueOnce(true);
    const paused = await store.pauseDownload("birefnet-lite");
    expect(paused).toBe(true);
    expect(store.isPaused("birefnet-lite")).toBe(true);
    expect(mockInvoke).toHaveBeenCalledWith("cancel_model_download", {
      modelId: "birefnet-lite",
    });

    mockInvoke.mockResolvedValueOnce(true);
    const cancelled = await store.cancelDownload("birefnet-lite");
    expect(cancelled).toBe(true);
    expect(store.isPaused("birefnet-lite")).toBe(false);

    // Download error propagates localized error to per-model state
    mockInvoke.mockRejectedValueOnce({
      code: "ErrDiskSpace",
      details: { needed_mb: 512 },
    });
    const downloaded = await store.download("birefnet-lite");
    expect(downloaded).toBe(false);
    expect(store.getModelError("birefnet-lite")).toContain("512");

    // Local import invokes import_model and refreshes catalog
    const imported = makeModel({
      id: "custom-rmbg",
      name: "custom-rmbg.onnx",
      status: "installed",
      installed_path: "C:\\models\\custom-rmbg.onnx",
    });
    mockInvoke
      .mockResolvedValueOnce(imported)
      .mockResolvedValueOnce([removeBgB, imported]);
    const result = await store.importLocal(
      "remove_bg",
      "D:\\imports\\custom-rmbg.onnx",
    );
    expect(result).toEqual(imported);
    expect(mockInvoke).toHaveBeenCalledWith("import_model", {
      feature: "remove_bg",
      sourcePath: "D:\\imports\\custom-rmbg.onnx",
    });

    // Import ErrValidation surfaces exact details in importError without setting catalog error
    store.clearError();
    mockInvoke.mockRejectedValueOnce({
      code: "ErrValidation",
      details: "Feature 'remove_bg' requires a .onnx model file, but received .gguf",
    });
    const failedImport = await store.importLocal(
      "remove_bg",
      "D:\\imports\\qwen.gguf",
    );
    expect(failedImport).toBeNull();
    expect(store.importError).toBe(
      "Feature 'remove_bg' requires a .onnx model file, but received .gguf",
    );
    expect(store.error).toBeNull();
  });
});
