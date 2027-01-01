import { describe, expect, it } from "vitest";
import type { ModelInfo } from "$lib/types/ipc";
import {
  calculateDownloadPercent,
  calculateInstalledBytes,
  filterModels,
  formatTransferSpeed,
  getExpectedImportExtension,
  getModelHardwareRecommendation,
  groupModelsByFeature,
  isExecutionProvider,
  isModelBusy,
  isModelInstalled,
  isModelQualityTier,
  matchesModelCategory,
  resolveSettingsTabFromHash,
} from "$lib/utils/models";

function makeModel(overrides: Partial<ModelInfo> = {}): ModelInfo {
  return {
    id: "birefnet-lite",
    name: "BiRefNet-lite",
    feature: "remove_bg",
    version: "1.0.0",
    format: "onnx",
    url: "https://example.com/model.onnx",
    sha256: "a".repeat(64),
    size_bytes: 100_000_000,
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

describe("model utility helpers", () => {
  it("validates ExecutionProvider and ModelQualityTier type guards", () => {
    expect(isExecutionProvider("auto")).toBe(true);
    expect(isExecutionProvider("direct_ml")).toBe(true);
    expect(isExecutionProvider("cpu")).toBe(true);
    expect(isExecutionProvider("cuda")).toBe(false);

    expect(isModelQualityTier("eco")).toBe(true);
    expect(isModelQualityTier("balanced")).toBe(true);
    expect(isModelQualityTier("ultra")).toBe(true);
    expect(isModelQualityTier("turbo")).toBe(false);
  });

  it("resolves /settings hash fragments to valid tabs", () => {
    expect(resolveSettingsTabFromHash("#models")).toBe("model");
    expect(resolveSettingsTabFromHash("#model")).toBe("model");
    expect(resolveSettingsTabFromHash("#runtime")).toBe("runtime");
    expect(resolveSettingsTabFromHash("#RUNTIMES")).toBe("runtime");
    expect(resolveSettingsTabFromHash("#ABOUT")).toBe("about");
    expect(resolveSettingsTabFromHash("#general")).toBe("general");
    expect(resolveSettingsTabFromHash("#unknown")).toBeNull();
    expect(resolveSettingsTabFromHash("")).toBeNull();
  });

  it("calculates clamped download percentages and transfer speeds", () => {
    expect(calculateDownloadPercent(0, 100)).toBe(0);
    expect(calculateDownloadPercent(50, 200)).toBe(25);
    expect(calculateDownloadPercent(250, 200)).toBe(100);
    expect(calculateDownloadPercent(50, 0)).toBe(0);

    expect(formatTransferSpeed(0)).toBe("");
    expect(formatTransferSpeed(-5)).toBe("");
    expect(formatTransferSpeed(512 * 1024)).toBe("512 KB/s");
    expect(formatTransferSpeed(12.5 * 1024 * 1024)).toBe("12.5 MB/s");
  });

  it("checks installed/busy states, sums installed bytes, and groups in canonical feature order", () => {
    const models: ModelInfo[] = [
      makeModel({
        id: "smolvlm",
        feature: "yt_context_vlm",
        status: "not_installed",
        size_bytes: 400_000_000,
      }),
      makeModel({
        id: "birefnet-lite",
        feature: "remove_bg",
        status: "installed",
        size_bytes: 110_000_000,
        bytes_on_disk: 114_000_000,
      }),
      makeModel({
        id: "realesr",
        feature: "upscale",
        status: "update_available",
        size_bytes: 5_000_000,
        bytes_on_disk: 0,
      }),
      makeModel({
        id: "isnet",
        feature: "remove_bg",
        status: "downloading",
      }),
    ];

    expect(isModelInstalled(models[1])).toBe(true);
    expect(isModelInstalled(models[2])).toBe(true);
    expect(isModelInstalled(models[0])).toBe(false);
    expect(isModelBusy(models[3])).toBe(true);
    expect(isModelBusy(models[1])).toBe(false);

    expect(calculateInstalledBytes(models)).toBe(119_000_000);

    const grouped = groupModelsByFeature(models);
    expect(grouped.map((g) => g.feature)).toEqual([
      "remove_bg",
      "upscale",
      "yt_context_vlm",
    ]);
    expect(grouped[0].models.map((m) => m.id)).toEqual([
      "birefnet-lite",
      "isnet",
    ]);
  });

  it("filters models by category pill and case-insensitive search query", () => {
    const models: ModelInfo[] = [
      makeModel({
        id: "birefnet-lite",
        name: "BiRefNet-lite",
        feature: "remove_bg",
        license: "MIT",
      }),
      makeModel({
        id: "realesr-general-x4v3",
        name: "Real-ESRGAN General x4v3",
        feature: "upscale",
        license: "BSD-3-Clause",
      }),
      makeModel({
        id: "smolvlm-500m-instruct",
        name: "SmolVLM-500M-Instruct",
        feature: "yt_context_vlm",
        format: "gguf",
        license: "Apache-2.0",
      }),
    ];

    expect(matchesModelCategory("yt_face_scoring", "thumbnail")).toBe(true);
    expect(matchesModelCategory("yt_context_vlm", "thumbnail")).toBe(true);
    expect(matchesModelCategory("yt_generative", "thumbnail")).toBe(true);
    expect(matchesModelCategory("remove_bg", "thumbnail")).toBe(false);

    expect(filterModels(models, "all", "")).toHaveLength(3);
    expect(filterModels(models, "remove_bg", "").map((m) => m.id)).toEqual([
      "birefnet-lite",
    ]);
    expect(filterModels(models, "thumbnail", "").map((m) => m.id)).toEqual([
      "smolvlm-500m-instruct",
    ]);
    expect(filterModels(models, "all", "gguf").map((m) => m.id)).toEqual([
      "smolvlm-500m-instruct",
    ]);
    expect(filterModels(models, "upscale", "birefnet")).toHaveLength(0);
  });

  it("maps each model feature to its strict import extension (.onnx or .gguf)", () => {
    expect(getExpectedImportExtension("remove_bg")).toBe("onnx");
    expect(getExpectedImportExtension("upscale")).toBe("onnx");
    expect(getExpectedImportExtension("erase_object")).toBe("onnx");
    expect(getExpectedImportExtension("yt_face_scoring")).toBe("onnx");
    expect(getExpectedImportExtension("yt_context_vlm")).toBe("gguf");
    expect(getExpectedImportExtension("yt_transcript")).toBe("gguf");
    expect(getExpectedImportExtension("yt_generative")).toBe("gguf");
  });

  it("recommends GPU VRAM or CPU-only cores based on model feature and size", () => {
    expect(
      getModelHardwareRecommendation({
        feature: "yt_generative",
        size_bytes: 3_800_000_000,
        min_ram_mb: 4096,
      }),
    ).toEqual({ device: "gpu", minVramGb: 6, minCpuCores: 6 });

    expect(
      getModelHardwareRecommendation({
        feature: "yt_transcript",
        size_bytes: 77_691_713,
        min_ram_mb: 2048,
      }),
    ).toEqual({ device: "gpu", minVramGb: 2, minCpuCores: 4 });

    expect(
      getModelHardwareRecommendation({
        feature: "yt_face_scoring",
        size_bytes: 232_589,
        min_ram_mb: 2048,
      }),
    ).toEqual({ device: "cpu", minVramGb: null, minCpuCores: 2 });

    expect(
      getModelHardwareRecommendation({
        feature: "yt_context_vlm",
        size_bytes: 175_054_528,
        min_ram_mb: 4096,
      }),
    ).toEqual({ device: "cpu", minVramGb: null, minCpuCores: 4 });

    expect(
      getModelHardwareRecommendation({
        feature: "upscale",
        size_bytes: 4_866_417,
        min_ram_mb: 4096,
      }),
    ).toEqual({ device: "gpu", minVramGb: 2, minCpuCores: 4 });

    expect(
      getModelHardwareRecommendation({
        feature: "remove_bg",
        size_bytes: 489_666_272,
        min_ram_mb: 4096,
      }),
    ).toEqual({ device: "gpu", minVramGb: 6, minCpuCores: 6 });
  });
});
