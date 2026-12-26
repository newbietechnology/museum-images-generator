import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  checkRuntimeUpdates,
  installRuntime,
  isIpcAppError,
  isTauriRuntime,
  listRuntimes,
  listenRuntimeDownloadProgress,
  resolveAppError,
  setActiveRuntime,
} from "$lib/ipc";
import type {
  RuntimeChannel,
  RuntimeDownloadProgressEvent,
  RuntimeFormat,
  RuntimePackInfo,
  RuntimeUpdateInfo,
} from "$lib/types/ipc";
import { isRuntimeBusy, isRuntimeInstalled } from "$lib/utils/runtimes";
import { settingsStore } from "./settings.svelte";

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

function formatRuntimeError(err: unknown, fallback: string): string {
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

export function createRuntimesStore() {
  let runtimes = $state<RuntimePackInfo[]>([]);
  let updates = $state<RuntimeUpdateInfo[]>([]);
  let downloadProgressById = $state<
    Record<string, RuntimeDownloadProgressEvent>
  >({});
  let busyActionById = $state<Record<string, boolean>>({});
  let runtimeErrorsById = $state<Record<string, string>>({});
  let loading = $state(false);
  let checkingUpdates = $state(false);
  let hydrated = $state(false);
  let listening = $state(false);
  let error = $state<string | null>(null);
  let lastUpdateCheckCount = $state<number | null>(null);

  let activeProgressUnlisten: UnlistenFn | null = null;
  let subscriptionToken = 0;

  const installedRuntimes = $derived<RuntimePackInfo[]>(
    runtimes.filter((entry) => isRuntimeInstalled(entry)),
  );

  const activeDownloadCount = $derived<number>(
    runtimes.filter((entry) => isRuntimeBusy(entry)).length,
  );

  function updateRuntimeEntry(
    runtimeId: string,
    updater: (pack: RuntimePackInfo) => RuntimePackInfo,
  ): void {
    let changed = false;
    const next = runtimes.map((entry) => {
      if (entry.id !== runtimeId) {
        return entry;
      }
      changed = true;
      return updater(entry);
    });
    if (changed) {
      runtimes = next;
    }
  }

  function applyDownloadProgress(event: RuntimeDownloadProgressEvent): void {
    const runtimeId = event.runtime_id;

    if (
      event.status === "downloading" ||
      event.status === "verifying" ||
      event.status === "extracting"
    ) {
      runtimeErrorsById = omitKey(runtimeErrorsById, runtimeId);
      downloadProgressById = {
        ...downloadProgressById,
        [runtimeId]: event,
      };
      const activeStatus = event.status;
      updateRuntimeEntry(runtimeId, (entry) => ({
        ...entry,
        status: activeStatus,
      }));
      return;
    }

    if (event.status === "completed") {
      downloadProgressById = omitKey(downloadProgressById, runtimeId);
      runtimeErrorsById = omitKey(runtimeErrorsById, runtimeId);
      updateRuntimeEntry(runtimeId, (entry) => ({
        ...entry,
        status: "installed",
        installed_version: event.version || entry.version,
      }));
      if (isTauriRuntime()) {
        void refresh(settingsStore.runtimeUpdateChannel);
      }
      return;
    }

    downloadProgressById = omitKey(downloadProgressById, runtimeId);
    if (event.status === "failed") {
      const resolved = resolveAppError(event.error_code ?? "ErrUnknown");
      runtimeErrorsById = {
        ...runtimeErrorsById,
        [runtimeId]: resolved.message,
      };
      error = resolved.message;
    }
    updateRuntimeEntry(runtimeId, (entry) => ({
      ...entry,
      status: entry.installed_path ? "installed" : "not_installed",
    }));
  }

  async function refresh(
    channel?: RuntimeChannel,
  ): Promise<RuntimePackInfo[]> {
    if (!isTauriRuntime()) {
      hydrated = true;
      return runtimes;
    }

    loading = true;
    error = null;
    try {
      const listed = await listRuntimes(channel);
      runtimes = listed.map((entry) => {
        const activeProgress = downloadProgressById[entry.id];
        if (
          activeProgress &&
          (activeProgress.status === "downloading" ||
            activeProgress.status === "verifying" ||
            activeProgress.status === "extracting")
        ) {
          return {
            ...entry,
            status: activeProgress.status,
          };
        }
        return entry;
      });
      hydrated = true;
      return runtimes;
    } catch (err) {
      error = formatRuntimeError(err, "Failed to load runtime packs");
      hydrated = true;
      return runtimes;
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

    void listenRuntimeDownloadProgress((event) => {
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
      }
    };
  }

  async function install(
    runtimeId: string,
    channel?: RuntimeChannel,
  ): Promise<boolean> {
    error = null;
    runtimeErrorsById = omitKey(runtimeErrorsById, runtimeId);
    busyActionById = { ...busyActionById, [runtimeId]: true };

    const existing = runtimes.find((entry) => entry.id === runtimeId);
    const previousStatus = existing?.status ?? "not_installed";
    updateRuntimeEntry(runtimeId, (entry) => ({
      ...entry,
      status: "downloading",
    }));

    try {
      const installed = await installRuntime(runtimeId, channel);
      downloadProgressById = omitKey(downloadProgressById, runtimeId);
      updateRuntimeEntry(runtimeId, () => installed);
      if (isTauriRuntime()) {
        await refresh(channel ?? settingsStore.runtimeUpdateChannel);
      }
      return true;
    } catch (err) {
      const message = formatRuntimeError(
        err,
        "Failed to install runtime pack",
      );
      runtimeErrorsById = { ...runtimeErrorsById, [runtimeId]: message };
      error = message;
      downloadProgressById = omitKey(downloadProgressById, runtimeId);
      updateRuntimeEntry(runtimeId, (entry) => ({
        ...entry,
        status: previousStatus,
      }));
      return false;
    } finally {
      busyActionById = omitKey(busyActionById, runtimeId);
    }
  }

  async function setActive(
    format: RuntimeFormat,
    runtimeId: string,
  ): Promise<boolean> {
    error = null;
    runtimeErrorsById = omitKey(runtimeErrorsById, runtimeId);
    busyActionById = { ...busyActionById, [runtimeId]: true };

    try {
      const updatedSettings = await setActiveRuntime(format, runtimeId);
      settingsStore.syncFromBackend(updatedSettings);
      runtimes = runtimes.map((entry) => {
        if (entry.format !== format) {
          return entry;
        }
        return {
          ...entry,
          is_active: entry.id === runtimeId,
        };
      });
      return true;
    } catch (err) {
      const message = formatRuntimeError(
        err,
        "Failed to set active runtime pack",
      );
      runtimeErrorsById = { ...runtimeErrorsById, [runtimeId]: message };
      error = message;
      return false;
    } finally {
      busyActionById = omitKey(busyActionById, runtimeId);
    }
  }

  async function checkUpdates(
    channel: RuntimeChannel,
  ): Promise<RuntimeUpdateInfo[] | null> {
    error = null;
    checkingUpdates = true;
    try {
      const result = await checkRuntimeUpdates(channel);
      updates = result;
      lastUpdateCheckCount = result.filter(
        (entry) => entry.update_available,
      ).length;
      if (isTauriRuntime()) {
        await refresh(channel);
      }
      return result;
    } catch (err) {
      error = formatRuntimeError(err, "Failed to check runtime updates");
      return null;
    } finally {
      checkingUpdates = false;
    }
  }

  function getProgress(
    runtimeId: string,
  ): RuntimeDownloadProgressEvent | undefined {
    return downloadProgressById[runtimeId];
  }

  function getRuntimeError(runtimeId: string): string | null {
    return runtimeErrorsById[runtimeId] ?? null;
  }

  function isBusy(runtimeId: string): boolean {
    return busyActionById[runtimeId] === true;
  }

  function setRuntimes(nextRuntimes: RuntimePackInfo[]): void {
    runtimes = nextRuntimes;
    hydrated = true;
  }

  function clearError(runtimeId?: string): void {
    if (runtimeId) {
      runtimeErrorsById = omitKey(runtimeErrorsById, runtimeId);
      return;
    }
    error = null;
    runtimeErrorsById = {};
  }

  function reset(): void {
    subscriptionToken += 1;
    activeProgressUnlisten?.();
    activeProgressUnlisten = null;
    listening = false;
    loading = false;
    checkingUpdates = false;
    hydrated = false;
    error = null;
    lastUpdateCheckCount = null;
    runtimes = [];
    updates = [];
    downloadProgressById = {};
    busyActionById = {};
    runtimeErrorsById = {};
  }

  return {
    get runtimes(): RuntimePackInfo[] {
      return runtimes;
    },
    get installedRuntimes(): RuntimePackInfo[] {
      return installedRuntimes;
    },
    get updates(): RuntimeUpdateInfo[] {
      return updates;
    },
    get activeDownloadCount(): number {
      return activeDownloadCount;
    },
    get loading(): boolean {
      return loading;
    },
    get checkingUpdates(): boolean {
      return checkingUpdates;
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
    get lastUpdateCheckCount(): number | null {
      return lastUpdateCheckCount;
    },
    subscribe,
    refresh,
    install,
    setActive,
    checkUpdates,
    applyDownloadProgress,
    getProgress,
    getRuntimeError,
    isBusy,
    setRuntimes,
    clearError,
    reset,
  };
}

export const runtimesStore = createRuntimesStore();
