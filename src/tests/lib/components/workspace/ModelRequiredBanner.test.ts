import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ModelRequiredBanner from "$lib/components/workspace/ModelRequiredBanner.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import { modelsStore } from "$lib/stores/models.svelte";
import type { ModelInfo } from "$lib/types/ipc";
import { mockInvoke, mockIsTauri, resetTauriMocks } from "../../../tauri-mocks";

function createRemoveBgModel(overrides: Partial<ModelInfo> = {}): ModelInfo {
  return {
    id: "birefnet-lite",
    name: "BiRefNet-lite",
    version: "1.0.0",
    feature: "remove_bg",
    format: "onnx",
    license: "MIT",
    size_bytes: 184_549_376,
    sha256: "abc123",
    url: "https://example.com/birefnet-lite.onnx",
    default: true,
    is_active_default: true,
    min_ram_mb: 2048,
    status: "not_installed",
    installed_path: null,
    bytes_on_disk: 0,
    ...overrides,
  };
}

describe("ModelRequiredBanner", () => {
  beforeEach(() => {
    resetTauriMocks();
    modelsStore.reset();
    void setLocale("en", { reload: false });
    mockIsTauri.mockReturnValue(true);
  });

  afterEach(() => {
    modelsStore.reset();
  });

  it("renders missing model warning, triggers 1-click download, and shows progress", async () => {
    modelsStore.setModels([createRemoveBgModel()]);
    mockInvoke.mockResolvedValue({ model_id: "birefnet-lite", status: "started" });

    const onDownloadComplete = vi.fn();
    render(ModelRequiredBanner, {
      props: {
        feature: "remove_bg",
        requiredModelId: "birefnet-lite",
        onDownloadComplete,
      },
    });

    const banner = screen.getByTestId("model-required-banner");
    expect(banner).toHaveAttribute("data-state", "missing");
    expect(screen.getByText("AI Model Required")).toBeInTheDocument();
    expect(screen.getByText(/BiRefNet-lite · MIT/)).toBeInTheDocument();
    expect(
      screen.getByRole("link", { name: /Open Model Settings/i }),
    ).toHaveAttribute("href", "/settings#models");

    await fireEvent.click(screen.getByRole("button", { name: /Download Now/i }));
    expect(mockInvoke).toHaveBeenCalledWith("download_model", {
      modelId: "birefnet-lite",
    });

    modelsStore.applyDownloadProgress({
      model_id: "birefnet-lite",
      bytes_downloaded: 77_594_624,
      total_bytes: 184_549_376,
      speed_bps: 10_000_000,
      status: "downloading",
    });

    const downloadingBanner = await screen.findByTestId("model-required-banner");
    expect(downloadingBanner).toHaveAttribute("data-state", "downloading");
    const progressBar = screen.getByRole("progressbar");
    expect(progressBar).toHaveAttribute("aria-valuenow", "42");

    modelsStore.applyDownloadProgress({
      model_id: "birefnet-lite",
      bytes_downloaded: 184_549_376,
      total_bytes: 184_549_376,
      speed_bps: 0,
      status: "completed",
    });

    await vi.waitFor(() => {
      expect(screen.queryByTestId("model-required-banner")).not.toBeInTheDocument();
    });
    expect(onDownloadComplete).toHaveBeenCalledWith("birefnet-lite");
  });

  it("does not render when a model for the feature is already installed", () => {
    modelsStore.setModels([
      createRemoveBgModel({
        status: "installed",
        installed_path: "C:\\models\\birefnet-lite.onnx",
        bytes_on_disk: 184_549_376,
      }),
    ]);

    render(ModelRequiredBanner, {
      props: { feature: "remove_bg" },
    });

    expect(screen.queryByTestId("model-required-banner")).not.toBeInTheDocument();
  });
});
