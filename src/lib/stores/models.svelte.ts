import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  cancelModelDownload,
  deleteModel,
  downloadModel,
  importModel,
  isIpcAppError,
  isTauriRuntime,
  listModels,
  listenModelDownloadProgress,
  listenModelManifestUpdated,
  resolveAppError,
  setDefaultModel,
} from "$lib/ipc";
import type {
  ModelDownloadProgressEvent,
  ModelFeature,
  ModelInfo,
  ModelManifestUpdatedEvent,
} from "$lib/types/ipc";
import {
  calculateInstalledBytes,
  groupModelsByFeature,
  isModelBusy,
  isModelInstalled,
  type ModelFeatureGroup,
} from "$lib/utils/models";

function omitKey<T>(
  record: Record<string, T>,
  key: string,
): Record<string, T> {
  if (!Object.prototype.hasOwnProperty.call(record, key)) {
    return record;
  }
  const next = { ...record };
  delete next[key];
  return next;
}

function formatModelActionError(err: unknown, fallback: string): string {
  if (
    isIpcAppError(err) &&
    err.code === "ErrValidation" &&
    typeof err.details === "string" &&
    err.details.trim().length > 0
  ) {
    return err.details.trim();
  }
  if (err instanceof Error && err.message.trim().length > 0) {
    return err.message;
  }
  return fallback;
}

export function createModelsStore() {
  let models = $state<ModelInfo[]>([]);
  let downloadProgressById = $state<Record<string, ModelDownloadProgressEvent>>(
    {},
  );
  let pausedIds = $state<Record<string, boolean>>({});
  let busyActionById = $state<Record<string, boolean>>({});
  let modelErrorsById = $state<Record<string, string>>({});
  let loading = $state(false);
  let hydrated = $state(false);
  let listening = $state(false);
  let error = $state<string | null>(null);
  let importError = $state<string | null>(null);
  let lastManifestUpdate = $state<ModelManifestUpdatedEvent | null>(null);

  let activeProgressUnlisten: UnlistenFn | null = null;
  let activeManifestUnlisten: UnlistenFn | null = null;
  let subscriptionToken = 0;

  const groupedModels = $derived<ModelFeatureGroup[]>(
    groupModelsByFeature(models),
  );

  const installedModels = $derived<ModelInfo[]>(
    models.filter((entry) => isModelInstalled(entry)),
  );

  const totalInstalledBytes = $derived<number>(calculateInstalledBytes(models));

  const activeDownloadCount = $derived<number>(
    models.filter((entry) => isModelBusy(entry)).length,
  );

  const hasActiveDownloads = $derived<boolean>(activeDownloadCount > 0);

  function updateModelEntry(
    modelId: string,
    updater: (model: ModelInfo) => ModelInfo,
  ): void {
    let changed = false;
    const next = models.map((entry) => {
      if (entry.id !== modelId) {
        return entry;
      }
      changed = true;
      return updater(entry);
    });
    if (changed) {
      models = next;
    }
  }

  function applyDownloadProgress(event: ModelDownloadProgressEvent): void {
    const modelId = event.model_id;

    if (event.status === "downloading" || event.status === "verifying") {
      pausedIds = omitKey(pausedIds, modelId);
      modelErrorsById = omitKey(modelErrorsById, modelId);
      downloadProgressById = {
        ...downloadProgressById,
        [modelId]: event,
      };
      updateModelEntry(modelId, (entry) => ({
        ...entry,
        status: event.status === "verifying" ? "verifying" : "downloading",
      }));
      return;
    }

    if (event.status === "completed") {
      downloadProgressById = omitKey(downloadProgressById, modelId);
      pausedIds = omitKey(pausedIds, modelId);
      modelErrorsById = omitKey(modelErrorsById, modelId);
      updateModelEntry(modelId, (entry) => ({
        ...entry,
        status: "installed",
        bytes_on_disk:
          event.total_bytes > 0 ? event.total_bytes : entry.size_bytes,
      }));
      if (isTauriRuntime()) {
        void refresh();
      }
      return;
    }

    if (event.status === "cancelled") {
      modelErrorsById = omitKey(modelErrorsById, modelId);
      if (event.bytes_downloaded > 0) {
        downloadProgressById = {
          ...downloadProgressById,
          [modelId]: event,
        };
        pausedIds = {
          ...pausedIds,
          [modelId]: true,
        };
      } else {
        downloadProgressById = omitKey(downloadProgressById, modelId);
        pausedIds = omitKey(pausedIds, modelId);
      }
      updateModelEntry(modelId, (entry) => ({
        ...entry,
        status: entry.installed_path ? "installed" : "not_installed",
      }));
      return;
    }

    // status === "failed"
    downloadProgressById = omitKey(downloadProgressById, modelId);
    pausedIds = omitKey(pausedIds, modelId);
    const resolved = resolveAppError(event.error_code ?? "ErrUnknown");
    modelErrorsById = {
      ...modelErrorsById,
      [modelId]: resolved.message,
    };
    error = resolved.message;
    updateModelEntry(modelId, (entry) => ({
      ...entry,
      status: entry.installed_path ? "installed" : "not_installed",
    }));
  }

  async function refresh(): Promise<ModelInfo[]> {
    if (!isTauriRuntime()) {
      hydrated = true;
      return models;
    }

    loading = true;
    error = null;
    try {
      const listed = await listModels();
      models = listed.map((entry) => {
        const activeProgress = downloadProgressById[entry.id];
        if (
          activeProgress &&
          (activeProgress.status === "downloading" ||
            activeProgress.status === "verifying")
        ) {
          return {
            ...entry,
            status:
              activeProgress.status === "verifying"
                ? "verifying"
                : "downloading",
          };
        }
        return entry;
      });
      hydrated = true;
      return models;
    } catch (err) {
      error =
        err instanceof Error ? err.message : "Failed to load AI model catalog";
      hydrated = true;
      return models;
    } finally {
      loading = false;
    }
  }

  function subscribe(): () => void {
    if (listening) {
      return () => {};
    }

    listening = true;
    const token = ++subscriptionToken;
    let disposed = false;

    void listenModelDownloadProgress((event) => {
      if (disposed || token !== subscriptionToken) {
        return;
      }
      applyDownloadProgress(event);
    }).then((unlisten) => {
      if (disposed || token !== subscriptionToken) {
        unlisten();
        return;
      }
      activeProgressUnlisten = unlisten;
    });

    void listenModelManifestUpdated((event) => {
      if (disposed || token !== subscriptionToken) {
        return;
      }
      lastManifestUpdate = event;
      if (isTauriRuntime()) {
        void refresh();
      }
    }).then((unlisten) => {
      if (disposed || token !== subscriptionToken) {
        unlisten();
        return;
      }
      activeManifestUnlisten = unlisten;
    });

    if (isTauriRuntime()) {
      void refresh();
    }

    return () => {
      if (disposed) {
        return;
      }
      disposed = true;
      if (token === subscriptionToken) {
        subscriptionToken += 1;
        listening = false;
        activeProgressUnlisten?.();
        activeProgressUnlisten = null;
        activeManifestUnlisten?.();
        activeManifestUnlisten = null;
      }
    };
  }

  async function download(modelId: string): Promise<boolean> {
    error = null;
    modelErrorsById = omitKey(modelErrorsById, modelId);
    pausedIds = omitKey(pausedIds, modelId);

    const existing = models.find((entry) => entry.id === modelId);
    const previousStatus = existing?.status ?? "not_installed";
    updateModelEntry(modelId, (entry) => ({
      ...entry,
      status: "downloading",
    }));

    try {
      await downloadModel(modelId);
      if (isTauriRuntime()) {
        await refresh();
      } else {
        updateModelEntry(modelId, (entry) => ({
          ...entry,
          status: "installed",
        }));
      }
      downloadProgressById = omitKey(downloadProgressById, modelId);
      return true;
    } catch (err) {
      const message =
        err instanceof Error ? err.message : "Failed to download AI model";
      modelErrorsById = {
        ...modelErrorsById,
        [modelId]: message,
      };
      error = message;
      downloadProgressById = omitKey(downloadProgressById, modelId);
      updateModelEntry(modelId, (entry) => ({
        ...entry,
        status: previousStatus,
      }));
      return false;
    }
  }

  async function pauseDownload(modelId: string): Promise<boolean> {
    error = null;
    busyActionById = { ...busyActionById, [modelId]: true };
    try {
      const cancelled = await cancelModelDownload(modelId);
      if (cancelled) {
        pausedIds = { ...pausedIds, [modelId]: true };
        updateModelEntry(modelId, (entry) => ({
          ...entry,
          status: entry.installed_path ? "installed" : "not_installed",
        }));
      }
      return cancelled;
    } catch (err) {
      const message =
        err instanceof Error ? err.message : "Failed to pause model download";
      modelErrorsById = { ...modelErrorsById, [modelId]: message };
      error = message;
      return false;
    } finally {
      busyActionById = omitKey(busyActionById, modelId);
    }
  }

  async function cancelDownload(modelId: string): Promise<boolean> {
    error = null;
    busyActionById = { ...busyActionById, [modelId]: true };
    try {
      const cancelled = await cancelModelDownload(modelId);
      downloadProgressById = omitKey(downloadProgressById, modelId);
      pausedIds = omitKey(pausedIds, modelId);
      updateModelEntry(modelId, (entry) => ({
        ...entry,
        status: entry.installed_path ? "installed" : "not_installed",
      }));
      return cancelled;
    } catch (err) {
      const message =
        err instanceof Error ? err.message : "Failed to cancel model download";
      modelErrorsById = { ...modelErrorsById, [modelId]: message };
      error = message;
      return false;
    } finally {
      busyActionById = omitKey(busyActionById, modelId);
    }
  }

  async function remove(modelId: string): Promise<boolean> {
    error = null;
    modelErrorsById = omitKey(modelErrorsById, modelId);
    busyActionById = { ...busyActionById, [modelId]: true };
    try {
      await deleteModel(modelId);
      downloadProgressById = omitKey(downloadProgressById, modelId);
      pausedIds = omitKey(pausedIds, modelId);
      if (isTauriRuntime()) {
        await refresh();
      } else {
        updateModelEntry(modelId, (entry) => ({
          ...entry,
          status: "not_installed",
          installed_path: null,
          bytes_on_disk: 0,
        }));
      }
      return true;
    } catch (err) {
      const message = formatModelActionError(
        err,
        "Failed to delete AI model",
      );
      modelErrorsById = { ...modelErrorsById, [modelId]: message };
      error = message;
      return false;
    } finally {
      busyActionById = omitKey(busyActionById, modelId);
    }
  }

  async function setDefault(
    feature: ModelFeature,
    modelId: string,
  ): Promise<boolean> {
    error = null;
    modelErrorsById = omitKey(modelErrorsById, modelId);
    busyActionById = { ...busyActionById, [modelId]: true };
    try {
      await setDefaultModel(feature, modelId);
      models = models.map((entry) => {
        if (entry.feature !== feature) {
          return entry;
        }
        return {
          ...entry,
          is_active_default: entry.id === modelId,
        };
      });
      if (isTauriRuntime()) {
        await refresh();
      }
      return true;
    } catch (err) {
      const message = formatModelActionError(
        err,
        "Failed to update default model",
      );
      modelErrorsById = { ...modelErrorsById, [modelId]: message };
      error = message;
      return false;
    } finally {
      busyActionById = omitKey(busyActionById, modelId);
    }
  }

  async function importLocal(
    feature: ModelFeature,
    sourcePath: string,
  ): Promise<ModelInfo | null> {
    importError = null;
    loading = true;
    try {
      const imported = await importModel(feature, sourcePath);
      if (isTauriRuntime()) {
        await refresh();
      } else {
        models = [...models.filter((entry) => entry.id !== imported.id), imported];
      }
      return imported;
    } catch (err) {
      importError = formatModelActionError(
        err,
        "Failed to import local AI model",
      );
      return null;
    } finally {
      loading = false;
    }
  }

  function getModel(modelId: string): ModelInfo | undefined {
    return models.find((entry) => entry.id === modelId);
  }

  function getProgress(
    modelId: string,
  ): ModelDownloadProgressEvent | undefined {
    return downloadProgressById[modelId];
  }

  function getModelError(modelId: string): string | null {
    return modelErrorsById[modelId] ?? null;
  }

  function isPaused(modelId: string): boolean {
    return pausedIds[modelId] === true;
  }

  function isBusy(modelId: string): boolean {
    return busyActionById[modelId] === true;
  }

  function isDownloading(modelId: string): boolean {
    const model = getModel(modelId);
    return model ? isModelBusy(model) : false;
  }

  function getModelsByFeature(feature: ModelFeature): ModelInfo[] {
    return models.filter((entry) => entry.feature === feature);
  }

  function getDefaultModel(feature: ModelFeature): ModelInfo | undefined {
    const featureModels = getModelsByFeature(feature);
    return (
      featureModels.find((entry) => entry.is_active_default) ??
      featureModels.find((entry) => entry.default) ??
      featureModels[0]
    );
  }

  function isFeatureReady(feature: ModelFeature): boolean {
    return models.some(
      (entry) => entry.feature === feature && isModelInstalled(entry),
    );
  }

  function isModelReady(modelId: string): boolean {
    const model = getModel(modelId);
    return model ? isModelInstalled(model) : false;
  }

  function setModels(nextModels: ModelInfo[]): void {
    models = nextModels;
    hydrated = true;
  }

  function clearError(modelId?: string): void {
    if (modelId) {
      modelErrorsById = omitKey(modelErrorsById, modelId);
      return;
    }
    error = null;
    importError = null;
    modelErrorsById = {};
  }

  function reset(): void {
    subscriptionToken += 1;
    activeProgressUnlisten?.();
    activeProgressUnlisten = null;
    activeManifestUnlisten?.();
    activeManifestUnlisten = null;
    listening = false;
    loading = false;
    hydrated = false;
    error = null;
    importError = null;
    lastManifestUpdate = null;
    models = [];
    downloadProgressById = {};
    pausedIds = {};
    busyActionById = {};
    modelErrorsById = {};
  }

  return {
    get models(): ModelInfo[] {
      return models;
    },
    get groupedModels(): ModelFeatureGroup[] {
      return groupedModels;
    },
    get installedModels(): ModelInfo[] {
      return installedModels;
    },
    get totalInstalledBytes(): number {
      return totalInstalledBytes;
    },
    get activeDownloadCount(): number {
      return activeDownloadCount;
    },
    get hasActiveDownloads(): boolean {
      return hasActiveDownloads;
    },
    get loading(): boolean {
      return loading;
    },
    get hydrated(): boolean {
      return hydrated;
    },
    get listening(): boolean {
      return listening;
    },
    get error(): string | null {
      return error;
    },
    get importError(): string | null {
      return importError;
    },
    get lastManifestUpdate(): ModelManifestUpdatedEvent | null {
      return lastManifestUpdate;
    },
    subscribe,
    refresh,
    download,
    pauseDownload,
    cancelDownload,
    remove,
    setDefault,
    importLocal,
    applyDownloadProgress,
    getModel,
    getProgress,
    getModelError,
    isPaused,
    isBusy,
    isDownloading,
    getModelsByFeature,
    getDefaultModel,
    isFeatureReady,
    isModelReady,
    setModels,
    clearError,
    reset,
  };
}

export const modelsStore = createModelsStore();
