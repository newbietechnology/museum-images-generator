import { describe, expect, it } from "vitest";
import type { RuntimePackInfo } from "$lib/types/ipc";
import { resolveSettingsTabFromHash } from "$lib/utils/models";
import {
  filterRuntimes,
  formatGpuVendor,
  formatMemoryMb,
  formatRuntimeVersion,
  getSelectableRuntimes,
  isRuntimeBusy,
  isRuntimeInstalled,
} from "$lib/utils/runtimes";

const PACKS: RuntimePackInfo[] = [
  {
    id: "llama-cpp-rocm-win-x64",
    name: "ROCm llama.cpp (Windows)",
    format: "gguf",
    backend_type: "rocm",
    channel: "stable",
    version: "1.44.0",
    installed_version: "1.42.0",
    description: "AMD ROCm GPU pack",
    release_notes: "Faster ROCm kernels",
    compatibility: "compatible",
    compatibility_reason: null,
    status: "update_available",
    size_bytes: 260_000_000,
    license: "MIT",
    installed_path: "C:\\runtimes\\rocm",
    entrypoint_path: "C:\\runtimes\\rocm\\llama-cli.exe",
    is_active: true,
  },
  {
    id: "llama-cpp-cpu-win-x64",
    name: "CPU llama.cpp (Windows)",
    format: "gguf",
    backend_type: "cpu",
    channel: "stable",
    version: "1.44.0",
    installed_version: "1.44.0",
    description: "Universal x86_64 CPU fallback",
    release_notes: "AVX2 build",
    compatibility: "compatible",
    compatibility_reason: null,
    status: "installed",
    size_bytes: 88_000_000,
    license: "MIT",
    installed_path: "C:\\runtimes\\cpu",
    entrypoint_path: "C:\\runtimes\\cpu\\llama-cli.exe",
    is_active: false,
  },
  {
    id: "llama-cpp-cuda-win-x64",
    name: "CUDA llama.cpp (Windows)",
    format: "gguf",
    backend_type: "cuda",
    channel: "stable",
    version: "1.44.0",
    installed_version: null,
    description: "NVIDIA CUDA 12 pack",
    release_notes: "CUDA 12.6",
    compatibility: "non_compatible",
    compatibility_reason: "No NVIDIA GPU detected",
    status: "not_installed",
    size_bytes: 430_000_000,
    license: "MIT",
    installed_path: null,
    entrypoint_path: null,
    is_active: false,
  },
];

describe("runtimes utilities", () => {
  it("filters runtimes by compatibleOnly, backendType, and searchQuery", () => {
    expect(
      filterRuntimes(PACKS, {
        searchQuery: "",
        compatibleOnly: true,
        backendType: "all",
      }).map((p) => p.id),
    ).toEqual(["llama-cpp-rocm-win-x64", "llama-cpp-cpu-win-x64"]);

    expect(
      filterRuntimes(PACKS, {
        searchQuery: "",
        compatibleOnly: false,
        backendType: "cuda",
      }).map((p) => p.id),
    ).toEqual(["llama-cpp-cuda-win-x64"]);

    expect(
      filterRuntimes(PACKS, {
        searchQuery: "fallback",
        compatibleOnly: true,
        backendType: "all",
      }).map((p) => p.id),
    ).toEqual(["llama-cpp-cpu-win-x64"]);
  });

  it("returns only installed and compatible runtimes for selection", () => {
    expect(getSelectableRuntimes(PACKS, "gguf").map((p) => p.id)).toEqual([
      "llama-cpp-rocm-win-x64",
      "llama-cpp-cpu-win-x64",
    ]);
  });

  it("formats memory, versions, vendor labels, and status helpers", () => {
    expect(formatMemoryMb(65_372)).toBe("63.84 GB");
    expect(formatMemoryMb(512)).toBe("512 MB");
    expect(formatMemoryMb(null)).toBe("—");
    expect(formatRuntimeVersion("1.44.0")).toBe("v1.44.0");
    expect(formatRuntimeVersion("v1.44.0")).toBe("v1.44.0");
    expect(formatRuntimeVersion("b13718")).toBe("b13718");
    expect(formatRuntimeVersion("b13721")).toBe("b13721");
    expect(formatGpuVendor("amd")).toBe("AMD");
    expect(formatGpuVendor("nvidia")).toBe("NVIDIA");
    expect(isRuntimeInstalled(PACKS[0])).toBe(true);
    expect(isRuntimeInstalled(PACKS[2])).toBe(false);
    expect(isRuntimeBusy({ status: "extracting" })).toBe(true);
    expect(isRuntimeBusy({ status: "installed" })).toBe(false);
    expect(resolveSettingsTabFromHash("#hardware")).toBe("hardware");
  });
});

