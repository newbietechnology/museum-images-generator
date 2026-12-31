import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ThumbnailResultGrid from "$lib/components/thumbnail/ThumbnailResultGrid.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import {
  THUMBNAIL_MAX_EXPORT_BYTES,
  type ThumbnailResultItem,
} from "$lib/types/thumbnail";

const SAMPLE_ITEMS: ThumbnailResultItem[] = [
  {
    id: "v1",
    index: 0,
    title: "Hidden Gallery Breakthrough",
    output_path: "C:\\cache\\thumb-1.jpg",
    preview_src: "asset://localhost/thumb-1.jpg",
    width: 1280,
    height: 720,
    size_bytes: 480_000,
    aspect_ratio: "16:9",
  },
  {
    id: "v2",
    index: 1,
    title: "Oversized Preview Variant",
    output_path: "C:\\cache\\thumb-2.png",
    preview_src: "asset://localhost/thumb-2.png",
    width: 1280,
    height: 720,
    size_bytes: THUMBNAIL_MAX_EXPORT_BYTES + 1024,
    aspect_ratio: "16:9",
  },
];

describe("ThumbnailResultGrid", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders all generated cards, size warning, VLM fallback banner, and triggers actions", async () => {
    const onSave = vi.fn();
    const onSaveAll = vi.fn();
    const onEdit = vi.fn();
    const onStartOver = vi.fn();
    const onRevealPath = vi.fn();

    render(ThumbnailResultGrid, {
      props: {
        results: SAMPLE_ITEMS,
        usedVlmFallback: true,
        lastSaveResult: {
          saved_count: 1,
          saved_paths: ["C:\\exports\\thumb-1.jpg"],
          destination: "C:\\exports\\thumb-1.jpg",
          failures: [],
        },
        onSave,
        onSaveAll,
        onEdit,
        onStartOver,
        onRevealPath,
      },
    });

    expect(screen.getByText("Generated Thumbnails (2)")).toBeInTheDocument();
    expect(screen.getAllByTestId("thumbnail-result-card")).toHaveLength(2);
    expect(
      screen.getByTestId("thumbnail-result-vlm-fallback"),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/Exceeds 2 MB YouTube limit/),
    ).toBeInTheDocument();

    const saveButtons = screen.getAllByRole("button", { name: "Save File" });
    await fireEvent.click(saveButtons[0]);
    expect(onSave).toHaveBeenCalledWith(SAMPLE_ITEMS[0]);

    const editButtons = screen.getAllByRole("button", { name: "Edit" });
    await fireEvent.click(editButtons[1]);
    expect(onEdit).toHaveBeenCalledWith("v2");

    await fireEvent.click(screen.getByRole("button", { name: "Save All" }));
    expect(onSaveAll).toHaveBeenCalledOnce();

    await fireEvent.click(screen.getByRole("button", { name: "Start Over" }));
    expect(onStartOver).toHaveBeenCalledOnce();

    await fireEvent.click(
      screen.getByRole("button", { name: "Reveal in Explorer" }),
    );
    expect(onRevealPath).toHaveBeenCalledWith("C:\\exports\\thumb-1.jpg");
  });
});
