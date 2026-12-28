import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import Dropzone from "$lib/components/workspace/Dropzone.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import {
  emitMockDragDropEvent,
  mockIsTauri,
  mockOpenDialog,
} from "../../../tauri-mocks";

describe("Dropzone", () => {
  beforeEach(() => {
    localStorage.clear();
    void setLocale("en", { reload: false });
  });

  it("renders dropzone copy, formats hint, and optional folder picker", () => {
    const { rerender } = render(Dropzone, {
      props: {
        allowFolder: false,
        onFilesSelected: vi.fn(),
      },
    });

    expect(screen.getByText("Drag & drop images here")).toBeInTheDocument();
    expect(
      screen.getByText(
        "Supported formats: PNG, JPEG, WebP, BMP, TIFF, GIF, ICO, AVIF",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Pick Files" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Pick Folder" }),
    ).not.toBeInTheDocument();

    void rerender({
      allowFolder: true,
      onFilesSelected: vi.fn(),
    });
    expect(
      screen.getByRole("button", { name: "Pick Folder" }),
    ).toBeInTheDocument();
  });

  it("opens native file picker on click and Ctrl+O and filters unsupported files", async () => {
    mockIsTauri.mockReturnValue(true);
    mockOpenDialog.mockResolvedValue([
      "C:\\Photos\\hero.png",
      "C:\\Photos\\readme.txt",
      "C:\\Photos\\thumb.webp",
    ]);

    const onFilesSelected = vi.fn();
    render(Dropzone, {
      props: {
        multiple: true,
        onFilesSelected,
      },
    });

    await fireEvent.click(screen.getByRole("button", { name: "Pick Files" }));

    await waitFor(() => {
      expect(onFilesSelected).toHaveBeenCalledWith({
        paths: ["C:\\Photos\\hero.png", "C:\\Photos\\thumb.webp"],
        skippedCount: 1,
      });
    });

    expect(screen.getByRole("status")).toHaveTextContent(
      "1 unsupported file(s) skipped",
    );

    mockOpenDialog.mockClear();
    await fireEvent.keyDown(window, { key: "o", ctrlKey: true });
    await waitFor(() => {
      expect(mockOpenDialog).toHaveBeenCalledTimes(1);
    });
  });

  it("handles native Tauri drag-enter, drag-leave, and drop events", async () => {
    mockIsTauri.mockReturnValue(true);
    const onFilesSelected = vi.fn();

    render(Dropzone, {
      props: {
        multiple: false,
        onFilesSelected,
      },
    });

    const region = screen.getByRole("region", {
      name: "Drag & drop images here",
    });

    await waitFor(() => {
      emitMockDragDropEvent({
        type: "enter",
        paths: ["C:\\a.png"],
        position: { x: 10, y: 10 },
      });
      expect(region).toHaveAttribute("data-drag-active", "true");
    });

    expect(screen.getByText("Drop images to load")).toBeInTheDocument();

    emitMockDragDropEvent({
      type: "drop",
      paths: ["C:\\a.png", "C:\\b.jpg"],
      position: { x: 10, y: 10 },
    });

    await waitFor(() => {
      expect(region).toHaveAttribute("data-drag-active", "false");
      expect(onFilesSelected).toHaveBeenCalledWith({
        paths: ["C:\\a.png"],
        skippedCount: 0,
        truncatedCount: 1,
      });
    });
  });

  it("picks a folder when allowFolder is enabled", async () => {
    mockIsTauri.mockReturnValue(true);
    mockOpenDialog.mockResolvedValue("D:\\Catalog\\Products");
    const onFolderSelected = vi.fn();

    render(Dropzone, {
      props: {
        allowFolder: true,
        onFilesSelected: vi.fn(),
        onFolderSelected,
      },
    });

    await fireEvent.click(screen.getByRole("button", { name: "Pick Folder" }));

    await waitFor(() => {
      expect(onFolderSelected).toHaveBeenCalledWith("D:\\Catalog\\Products");
    });
  });
});
