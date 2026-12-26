import { beforeEach, describe, expect, it } from "vitest";
import { createRuntimesStore } from "$lib/stores/runtimes.svelte";
import { settingsStore } from "$lib/stores/settings.svelte";
import type { RuntimePackInfo } from "$lib/types/ipc";
import { mockInvoke, mockIsTauri } from "../../tauri-mocks";

const SAMPLE_PACKS: RuntimePackInfo[] = [
  {
    id: "llama-cpp-cpu-win-x64",
    name: "CPU llama.cpp (Windows)",
    format: "gguf",
    backend_type: "cpu",
    channel: "stable",
    version: "1.44.0",
    installed_version: null,
    description: "CPU fallback",
    release_notes: "Initial release",
    compatibility: "compatible",
    compatibility_reason: null,
    status: "not_installed",
    size_bytes: 88_000_000,
    license: "MIT",
    installed_path: null,
    entrypoint_path: null,
    is_active: false,
  },
];

describe("runtimesStore", () => {
  beforeEach(() => {
    localStorage.clear();
    settingsStore.reset();
    mockInvoke.mockReset();
    mockIsTauri.mockReturnValue(true);
  });

  it("refreshes catalog, tracks progress lifecycle, and installs a runtime pack", async () => {
    const store = createRuntimesStore();
    const installedPack: RuntimePackInfo = {
      ...SAMPLE_PACKS[0],
      status: "installed",
      installed_version: "1.44.0",
      installed_path: "C:\\runtimes\\cpu",
    };

    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "list_runtimes") {
        return Promise.resolve(SAMPLE_PACKS);
      }
      if (cmd === "install_runtime") {
        return Promise.resolve(installedPack);
      }
      return Promise.resolve(undefined);
    });

    await store.refresh("stable");
    expect(store.runtimes).toHaveLength(1);
    expect(store.hydrated).toBe(true);

    store.applyDownloadProgress({
      runtime_id: "llama-cpp-cpu-win-x64",
      version: "1.44.0",
      status: "extracting",
      bytes_downloaded: 88_000_000,
      total_bytes: 88_000_000,
      speed_bps: 0,
    });
    expect(store.runtimes[0].status).toBe("extracting");
    expect(store.getProgress("llama-cpp-cpu-win-x64")?.status).toBe(
      "extracting",
    );

    store.applyDownloadProgress({
      runtime_id: "llama-cpp-cpu-win-x64",
      version: "1.44.0",
      status: "completed",
      bytes_downloaded: 88_000_000,
      total_bytes: 88_000_000,
      speed_bps: 0,
    });
    expect(store.getProgress("llama-cpp-cpu-win-x64")).toBeUndefined();

    const ok = await store.install("llama-cpp-cpu-win-x64", "stable");
    expect(ok).toBe(true);
    expect(mockInvoke).toHaveBeenCalledWith("install_runtime", {
      runtimeId: "llama-cpp-cpu-win-x64",
      channel: "stable",
    });
  });

  it("sets active runtime and syncs returned AppSettings into settingsStore", async () => {
    const store = createRuntimesStore();
    store.setRuntimes([
      {
        ...SAMPLE_PACKS[0],
        status: "installed",
        installed_version: "1.44.0",
      },
    ]);

    mockInvoke.mockResolvedValueOnce({
      ...settingsStore.settings,
      active_runtimes: { gguf: "llama-cpp-cpu-win-x64" },
    });

    const ok = await store.setActive("gguf", "llama-cpp-cpu-win-x64");
    expect(ok).toBe(true);
    expect(settingsStore.activeRuntimes.gguf).toBe("llama-cpp-cpu-win-x64");
    expect(store.runtimes[0].is_active).toBe(true);
  });

  it("checks runtime updates and records available update count", async () => {
    const store = createRuntimesStore();
    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "check_runtime_updates") {
        return Promise.resolve([
          {
            runtime_id: "llama-cpp-cpu-win-x64",
            name: "CPU llama.cpp (Windows)",
            backend_type: "cpu",
            channel: "beta",
            installed_version: "1.42.0",
            latest_version: "1.45.0-beta.1",
            update_available: true,
            release_notes: "Beta notes",
            size_bytes: 90_000_000,
            compatibility: "compatible",
          },
        ]);
      }
      if (cmd === "list_runtimes") {
        return Promise.resolve(SAMPLE_PACKS);
      }
      return Promise.resolve(undefined);
    });

    const result = await store.checkUpdates("beta");
    expect(result).toHaveLength(1);
    expect(store.lastUpdateCheckCount).toBe(1);
    expect(mockInvoke).toHaveBeenCalledWith("check_runtime_updates", {
      channel: "beta",
    });
  });
});

