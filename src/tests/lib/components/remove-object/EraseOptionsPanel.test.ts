import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import EraseOptionsPanel from "$lib/components/remove-object/EraseOptionsPanel.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import type { ModelInfo } from "$lib/types/ipc";
import { createDefaultEraseOptions } from "$lib/utils/maskEditor";

function makeEraseModel(
  id: string,
  name: string,
  status: ModelInfo["status"] = "installed",
): ModelInfo {
  return {
    id,
    name,
    version: "1.0.0",
    feature: "erase_object",
    format: "onnx",
    license: id === "lama" ? "Apache-2.0" : "MIT",
    size_bytes: id === "lama" ? 200_000_000 : 30_000_000,
    sha256: "abc123",
    url: `https://example.com/${id}.onnx`,
    default: id === "migan",
    is_active_default: id === "migan",
    min_ram_mb: 2048,
    status,
    installed_path: status === "installed" ? `C:\\models\\${id}.onnx` : null,
    bytes_on_disk: status === "installed" ? 30_000_000 : 0,
  };
}

describe("EraseOptionsPanel", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders a Select dropdown for 3+ models, gates uninstalled entries, and updates format/lossless controls", async () => {
    const onOptionsChange = vi.fn();
    const models = [
      makeEraseModel("migan", "MI-GAN", "installed"),
      makeEraseModel("lama-onnx", "LaMa ONNX", "installed"),
      makeEraseModel("lama-manga-onnx", "LaMa Manga ONNX", "not_installed"),
    ];

    const { rerender } = render(EraseOptionsPanel, {
      props: {
        options: createDefaultEraseOptions(),
        models,
        resolvedModelId: "migan",
        passIndex: 0,
        maskCoverage: 0.1,
        isLamaInstalled: true,
        onOptionsChange,
        onSwitchToLama: vi.fn(),
        onChangeImage: vi.fn(),
      },
    });

    const modelTrigger = screen.getByRole("combobox", {
      name: /inpainting model/i,
    });
    expect(modelTrigger).toHaveTextContent("MI-GAN");

    await fireEvent.click(modelTrigger);

    const installedLamaOption = screen.getByRole("option", {
      name: "LaMa ONNX",
    });
    const uninstalledMangaOption = screen.getByRole("option", {
      name: /LaMa Manga ONNX/i,
    });
    expect(uninstalledMangaOption).toHaveAttribute("data-disabled");

    await fireEvent.pointerUp(uninstalledMangaOption);
    await fireEvent.click(uninstalledMangaOption);
    expect(onOptionsChange).not.toHaveBeenCalled();

    await fireEvent.pointerMove(installedLamaOption);
    await fireEvent.pointerDown(installedLamaOption);
    await fireEvent.pointerUp(installedLamaOption);
    await fireEvent.click(installedLamaOption);
    expect(onOptionsChange).toHaveBeenCalledWith({ model_id: "lama-onnx" });

    await fireEvent.click(screen.getByRole("button", { name: "WebP" }));
    expect(onOptionsChange).toHaveBeenCalledWith({ output_format: "webp" });

    await rerender({
      options: { ...createDefaultEraseOptions(), output_format: "webp" },
      models,
      resolvedModelId: "migan",
      passIndex: 1,
      maskCoverage: 0.1,
      isLamaInstalled: true,
      onOptionsChange,
      onSwitchToLama: vi.fn(),
      onChangeImage: vi.fn(),
    });

    expect(screen.getByText("Pass 1")).toBeInTheDocument();
    const losslessCheckbox = screen.getByRole("checkbox", {
      name: /lossless webp/i,
    });
    await fireEvent.click(losslessCheckbox);
    expect(onOptionsChange).toHaveBeenCalledWith({ lossless: true });
  });

  it("shows large-mask warning (> 50%) with Switch to LaMa action when MI-GAN is active and LaMa is installed", async () => {
    const onSwitchToLama = vi.fn();
    const models = [
      makeEraseModel("migan", "MI-GAN", "installed"),
      makeEraseModel("lama", "LaMa", "installed"),
    ];

    render(EraseOptionsPanel, {
      props: {
        options: createDefaultEraseOptions(),
        models,
        resolvedModelId: "migan",
        passIndex: 0,
        maskCoverage: 0.62,
        isLamaInstalled: true,
        onOptionsChange: vi.fn(),
        onSwitchToLama,
        onChangeImage: vi.fn(),
      },
    });

    expect(screen.getByTestId("erase-large-mask-warning")).toHaveTextContent(
      /62%/,
    );
    await fireEvent.click(
      screen.getByRole("button", { name: /switch to lama/i }),
    );
    expect(onSwitchToLama).toHaveBeenCalledTimes(1);
  });
});
