import { createRawSnippet } from "svelte";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ToolProcessLayout from "$lib/components/workspace/ToolProcessLayout.svelte";
import ToolResultStep from "$lib/components/workspace/ToolResultStep.svelte";
import ToolUploadStep from "$lib/components/workspace/ToolUploadStep.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import { mockIsTauri, mockRevealItemInDir } from "../../../tauri-mocks";

const stageSnippet = createRawSnippet(() => ({
  render: () => `<div data-testid="workspace-stage">Stage Content</div>`,
}));

const sidebarSnippet = createRawSnippet(() => ({
  render: () => `<div data-testid="workspace-sidebar">Sidebar Content</div>`,
}));

const bannerSnippet = createRawSnippet(() => ({
  render: () => `<div data-testid="workspace-banner">Banner Notice</div>`,
}));

describe("Shared workspace shell components", () => {
  beforeEach(() => {
    localStorage.clear();
    void setLocale("en", { reload: false });
  });

  it("renders ToolProcessLayout 3-zone chrome, batch count badge, and navigation links", () => {
    render(ToolProcessLayout, {
      props: {
        title: "Compress Image",
        modeBadge: "Batch Supported",
        batchCount: 12,
        children: stageSnippet,
        sidebar: sidebarSnippet,
        banner: bannerSnippet,
      },
    });

    expect(
      screen.getByRole("heading", { name: "Compress Image" }),
    ).toBeInTheDocument();
    expect(screen.getByText("Batch Supported")).toBeInTheDocument();
    expect(screen.getByText("Batch: 12")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Home" })).toHaveAttribute(
      "href",
      "/",
    );
    expect(screen.getByRole("link", { name: "Settings" })).toHaveAttribute(
      "href",
      "/settings",
    );
    expect(screen.getByTestId("workspace-banner")).toBeInTheDocument();
    expect(screen.getByTestId("workspace-stage")).toBeInTheDocument();
    expect(screen.getByTestId("workspace-sidebar")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Options" }),
    ).toBeInTheDocument();
  });

  it("renders ToolUploadStep with optional banner above Dropzone", () => {
    render(ToolUploadStep, {
      props: {
        banner: bannerSnippet,
        onFilesSelected: vi.fn(),
      },
    });

    expect(screen.getByTestId("workspace-banner")).toBeInTheDocument();
    expect(screen.getByText("Drag & drop images here")).toBeInTheDocument();
  });

  it("renders ToolResultStep single/batch summaries and triggers Reveal in Explorer & Process Another", async () => {
    mockIsTauri.mockReturnValue(true);
    const onProcessAnother = vi.fn();
    const onExport = vi.fn();

    const { rerender } = render(ToolResultStep, {
      props: {
        summary: {
          mode: "single",
          totalCount: 1,
          succeededCount: 1,
          failedCount: 0,
          summaryText: "Saved 91% (4.2 MB → 380 KB)",
          outputPaths: ["C:\\Out\\photo_compressed.webp"],
        },
        checkerboard: true,
        onExport,
        onProcessAnother,
        children: stageSnippet,
      },
    });

    expect(screen.getByRole("status")).toHaveTextContent(
      "Saved 91% (4.2 MB → 380 KB)",
    );
    expect(screen.getByTestId("workspace-stage")).toBeInTheDocument();

    await fireEvent.click(
      screen.getByRole("button", { name: "Reveal in Explorer" }),
    );
    await waitFor(() => {
      expect(mockRevealItemInDir).toHaveBeenCalledWith([
        "C:\\Out\\photo_compressed.webp",
      ]);
    });

    await fireEvent.click(
      screen.getByRole("button", { name: "Process Another" }),
    );
    expect(onProcessAnother).toHaveBeenCalledTimes(1);

    await fireEvent.keyDown(window, { key: "s", ctrlKey: true });
    expect(onExport).toHaveBeenCalledTimes(1);

    await rerender({
      summary: {
        mode: "batch",
        totalCount: 20,
        succeededCount: 18,
        failedCount: 2,
        outputPaths: ["C:\\Out\\a.webp"],
      },
      onProcessAnother,
      children: stageSnippet,
    });

    expect(screen.getByRole("status")).toHaveTextContent(
      "18 completed, 2 failed",
    );
  });
});
