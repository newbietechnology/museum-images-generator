import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import EnhanceOptionsPanel from "$lib/components/enhance/EnhanceOptionsPanel.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import type { UpscaleOptions } from "$lib/types/enhance";
import type { ModelInfo } from "$lib/types/ipc";
import {
  createDefaultUpscaleOptions,
  evaluateUpscaleSizeGuard,
} from "$lib/utils/enhance";

function makeUpscaleModel(overrides: Partial<ModelInfo> = {}): ModelInfo {
  return {
    id: "realesr-general-x4v3",
    name: "Real-ESRGAN General x4v3",
    version: "1.0.0",
    feature: "upscale",
    format: "onnx",
    license: "BSD-3-Clause",
    size_bytes: 4_866_417,
    sha256: "abc123",
    url: "https://example.com/realesr-general-x4v3.onnx",
    default: true,
    is_active_default: true,
    min_ram_mb: 2048,
    status: "installed",
    installed_path: "C:\\models\\realesr-general-x4v3.onnx",
    bytes_on_disk: 4_866_417,
    ...overrides,
  };
}

describe("EnhanceOptionsPanel", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders 2x–10x scale buttons, resolution/tile estimate, and emits scale/format patches", async () => {
    const onOptionsChange = vi.fn();
    const options: UpscaleOptions = createDefaultUpscaleOptions();

    render(EnhanceOptionsPanel, {
      props: {
        options,
        models: [
          makeUpscaleModel(),
          makeUpscaleModel({
            id: "realesrgan-x4plus",
            name: "Real-ESRGAN x4plus",
            default: false,
            is_active_default: false,
            status: "not_installed",
            installed_path: null,
            bytes_on_disk: 0,
          }),
        ],
        resolvedModelId: "realesr-general-x4v3",
        sizeGuard: evaluateUpscaleSizeGuard(1000, 500, 4),
        maxOutputDimension: 16_384,
        isOutputCapExceeded: false,
        onOptionsChange,
      },
    });

    expect(screen.getByTestId("enhance-scale-badge")).toHaveTextContent("4x");
    expect(screen.getByTestId("enhance-resolution-card")).toHaveTextContent(
      "1000 × 500 → 4000 × 2000 px",
    );
    expect(screen.getByTestId("enhance-resolution-card")).toHaveTextContent(
      "~2 tiles · 512px tiled inference",
    );

    await fireEvent.click(screen.getByRole("button", { name: "8x" }));
    expect(onOptionsChange).toHaveBeenCalledWith({ scale: 8 });

    await fireEvent.click(screen.getByRole("radio", { name: "WebP" }));
    expect(onOptionsChange).toHaveBeenCalledWith({ output_format: "webp" });
  });

  it("shows WebP lossless + quality controls and surfaces hard output cap alert", async () => {
    const onOptionsChange = vi.fn();
    const options: UpscaleOptions = {
      ...createDefaultUpscaleOptions(),
      scale: 4,
      output_format: "webp",
      quality: 85,
      lossless: false,
    };

    render(EnhanceOptionsPanel, {
      props: {
        options,
        models: [makeUpscaleModel()],
        resolvedModelId: "realesr-general-x4v3",
        sizeGuard: evaluateUpscaleSizeGuard(4096, 2000, 4),
        maxOutputDimension: 16_383,
        isOutputCapExceeded: true,
        onOptionsChange,
      },
    });

    const alert = screen.getByTestId("enhance-output-cap-alert");
    expect(alert).toHaveTextContent("16384×8000 px");
    expect(alert).toHaveTextContent("16383 px");
    expect(alert).toHaveTextContent("WebP");

    const losslessCheckbox = screen.getByRole("checkbox", {
      name: "Lossless WebP",
    });
    await fireEvent.click(losslessCheckbox);
    expect(onOptionsChange).toHaveBeenCalledWith({ lossless: true });
  });
});
