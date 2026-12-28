import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import SettingsModelTab from "$lib/components/settings/SettingsModelTab.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import type { ModelFeature, ModelInfo } from "$lib/types/ipc";

function makeModel(index: number, feature: ModelFeature = "upscale"): ModelInfo {
  return {
    id: `model-${index}`,
    name: `Model ${index}`,
    feature,
    version: "1.0.0",
    format: feature === "yt_context_vlm" ? "gguf" : "onnx",
    url: `https://example.com/model-${index}.onnx`,
    sha256: "a".repeat(64),
    size_bytes: 10_000_000,
    license: "MIT",
    default: index === 1,
    is_active_default: index === 1,
    min_ram_mb: 4096,
    status: "not_installed",
    installed_path: null,
    bytes_on_disk: 0,
  };
}

function baseProps(models: ModelInfo[]) {
  return {
    storageDir: "C:\\models",
    models,
    modelQualityTier: "balanced" as const,
    getProgress: () => undefined,
    getModelError: () => null,
    isPaused: () => false,
    isBusy: () => false,
    onModelQualityTierChange: vi.fn(),
    onChangeFolder: vi.fn(),
    onImportModel: vi.fn(),
    onDownload: vi.fn(),
    onPause: vi.fn(),
    onCancel: vi.fn(),
    onDelete: vi.fn(),
    onRevealLocation: vi.fn(),
    onSetDefault: vi.fn(),
  };
}

describe("SettingsModelTab pagination", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("paginates models at 5 per page, navigates between pages, and resets to page 1 when filtering", async () => {
    const models: ModelInfo[] = [
      makeModel(1, "remove_bg"),
      makeModel(2, "upscale"),
      makeModel(3, "upscale"),
      makeModel(4, "upscale"),
      makeModel(5, "upscale"),
      makeModel(6, "upscale"),
      makeModel(7, "erase_object"),
    ];

    render(SettingsModelTab, { props: baseProps(models) });

    // Page 1 shows models 1–5
    expect(screen.getByText("Showing 1–5 of 7 models")).toBeInTheDocument();
    expect(screen.getByRole("article", { name: "Model 1" })).toBeInTheDocument();
    expect(screen.getByRole("article", { name: "Model 5" })).toBeInTheDocument();
    expect(
      screen.queryByRole("article", { name: "Model 6" }),
    ).not.toBeInTheDocument();

    // Navigate to Page 2 via Next
    await fireEvent.click(
      screen.getByRole("button", { name: "Go to next page" }),
    );
    expect(screen.getByText("Showing 6–7 of 7 models")).toBeInTheDocument();
    expect(screen.getByRole("article", { name: "Model 6" })).toBeInTheDocument();
    expect(screen.getByRole("article", { name: "Model 7" })).toBeInTheDocument();
    expect(
      screen.queryByRole("article", { name: "Model 1" }),
    ).not.toBeInTheDocument();

    // Filtering by category resets to Page 1 and hides pagination when <= 5 match
    await fireEvent.click(screen.getByRole("button", { name: "Remove BG" }));
    expect(screen.getByRole("article", { name: "Model 1" })).toBeInTheDocument();
    expect(
      screen.queryByRole("navigation", { name: "Model catalog pagination" }),
    ).not.toBeInTheDocument();

    // Back to All -> page 2 -> search resets to page 1
    await fireEvent.click(
      screen.getByRole("button", { name: "All Models (7)" }),
    );
    await fireEvent.click(
      screen.getByRole("button", { name: "Go to next page" }),
    );
    expect(screen.getByRole("article", { name: "Model 6" })).toBeInTheDocument();

    const searchInput = screen.getByRole("searchbox", {
      name: "Search AI models",
    });
    await fireEvent.input(searchInput, { target: { value: "Model 1" } });
    expect(screen.getByRole("article", { name: "Model 1" })).toBeInTheDocument();
    expect(
      screen.queryByRole("navigation", { name: "Model catalog pagination" }),
    ).not.toBeInTheDocument();
  });

  it("hides pagination controls when 5 or fewer models are present", () => {
    const models = Array.from({ length: 5 }, (_, i) => makeModel(i + 1));
    render(SettingsModelTab, { props: baseProps(models) });

    expect(screen.getByRole("article", { name: "Model 5" })).toBeInTheDocument();
    expect(
      screen.queryByRole("navigation", { name: "Model catalog pagination" }),
    ).not.toBeInTheDocument();
  });
});
