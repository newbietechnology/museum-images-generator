import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import BatchQueueList from "$lib/components/workspace/BatchQueueList.svelte";
import BatchThumbnailGrid from "$lib/components/workspace/BatchThumbnailGrid.svelte";
import type { BatchQueueItem } from "$lib/types/workspace";

const sampleItems: BatchQueueItem[] = [
  {
    id: "C:\\photos\\hero.jpg",
    inputPath: "C:\\photos\\hero.jpg",
    outputPath: "C:\\photos\\hero_compressed.jpg",
    previewSrc: "asset://localhost/hero.jpg",
    format: "jpeg",
    width: 1920,
    height: 1080,
    originalSizeBytes: 2_097_152,
    outputSizeBytes: 524_288,
    bytesSaved: 1_572_864,
    percentSaved: 75,
    status: "completed",
  },
  {
    id: "C:\\photos\\icon.png",
    inputPath: "C:\\photos\\icon.png",
    outputPath: "C:\\photos\\icon_compressed.png",
    previewSrc: "asset://localhost/icon.png",
    format: "png",
    width: 256,
    height: 256,
    originalSizeBytes: 10_240,
    outputSizeBytes: 11_264,
    bytesSaved: -1_024,
    percentSaved: -10,
    status: "completed",
    warningText: "Output is larger than the original.",
  },
];

describe("BatchQueueList", () => {
  it("renders per-item byte & percent savings, warning text, and triggers callbacks", async () => {
    const onSelectItem = vi.fn();
    const onRemoveItem = vi.fn();
    const onReveal = vi.fn();

    render(BatchQueueList, {
      props: {
        items: sampleItems,
        selectedId: sampleItems[0].id,
        onSelectItem,
        onRemoveItem,
        onReveal,
      },
    });

    expect(screen.getByText("hero.jpg")).toBeTruthy();
    expect(screen.getByText("icon.png")).toBeTruthy();

    const deltas = screen.getAllByTestId("batch-item-delta");
    expect(deltas[0].textContent?.trim()).toBe("-75%");
    expect(deltas[1].textContent?.trim()).toBe("+10%");
    expect(
      screen.getByText("Output is larger than the original."),
    ).toBeTruthy();

    await fireEvent.click(
      screen.getByRole("button", { name: /Preview icon\.png/i }),
    );
    expect(onSelectItem).toHaveBeenCalledWith("C:\\photos\\icon.png");

    await fireEvent.click(
      screen.getByRole("button", { name: /Reveal hero\.jpg in Explorer/i }),
    );
    expect(onReveal).toHaveBeenCalledWith("C:\\photos\\hero_compressed.jpg");

    await fireEvent.click(
      screen.getByRole("button", { name: /Remove hero\.jpg from queue/i }),
    );
    expect(onRemoveItem).toHaveBeenCalledWith("C:\\photos\\hero.jpg");
  });
});

describe("BatchThumbnailGrid", () => {
  it("renders thumbnails, add-more button, and fires select/remove/add callbacks", async () => {
    const onSelectItem = vi.fn();
    const onRemoveItem = vi.fn();
    const onAddMore = vi.fn();

    render(BatchThumbnailGrid, {
      props: {
        items: sampleItems,
        selectedId: sampleItems[0].id,
        onSelectItem,
        onRemoveItem,
        onAddMore,
      },
    });

    expect(screen.getByTestId("batch-thumbnail-grid")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: /Add Images/i }));
    expect(onAddMore).toHaveBeenCalledTimes(1);

    await fireEvent.click(
      screen.getByRole("button", { name: /Preview icon\.png/i }),
    );
    expect(onSelectItem).toHaveBeenCalledWith("C:\\photos\\icon.png");

    await fireEvent.click(
      screen.getByRole("button", { name: /Remove icon\.png from queue/i }),
    );
    expect(onRemoveItem).toHaveBeenCalledWith("C:\\photos\\icon.png");
  });
});

