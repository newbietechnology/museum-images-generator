import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import MaskEditor from "$lib/components/editor/MaskEditor.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import type { MaskExportResult, MaskStroke } from "$lib/types/erase";

describe("MaskEditor", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  function renderEditor(overrides: Record<string, unknown> = {}) {
    const props = {
      imageSrc: "asset://vase.png",
      sourceWidth: 1000,
      sourceHeight: 800,
      strokes: [] as MaskStroke[],
      mode: "brush" as const,
      brushSize: 40,
      maskVisible: true,
      canUndo: true,
      canRedo: true,
      disabled: false,
      onModeChange: vi.fn(),
      onBrushSizeChange: vi.fn(),
      onToggleMaskVisibility: vi.fn(),
      onStrokeCommit: vi.fn(),
      onUndo: vi.fn(),
      onRedo: vi.fn(),
      onClearMask: vi.fn(),
      ...overrides,
    };
    const result = render(MaskEditor, { props });
    return { ...result, props };
  }

  it("renders floating MaskEditorToolbar, canvas stage, and zoom/pan footer", () => {
    renderEditor();

    expect(
      screen.getByRole("toolbar", { name: /mask editor controls/i }),
    ).toBeInTheDocument();
    expect(screen.getByTestId("mask-editor-stage")).toBeInTheDocument();
    expect(screen.getByTestId("mask-editor-zoom-value")).toHaveTextContent(
      "100%",
    );
    expect(screen.getByRole("button", { name: /fit \(0\)/i })).toBeInTheDocument();
  });

  it("handles keyboard shortcuts (B, E, [, ], Ctrl+Z, Ctrl+Y, 0) and ignores input focus", async () => {
    const { props } = renderEditor({ brushSize: 40 });

    await fireEvent.keyDown(window, { key: "e" });
    expect(props.onModeChange).toHaveBeenCalledWith("eraser");

    await fireEvent.keyDown(window, { key: "b" });
    expect(props.onModeChange).toHaveBeenCalledWith("brush");

    await fireEvent.keyDown(window, { key: "[" });
    expect(props.onBrushSizeChange).toHaveBeenCalledWith(35);

    await fireEvent.keyDown(window, { key: "]" });
    expect(props.onBrushSizeChange).toHaveBeenCalledWith(45);

    await fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    expect(props.onUndo).toHaveBeenCalledTimes(1);

    await fireEvent.keyDown(window, { key: "y", ctrlKey: true });
    expect(props.onRedo).toHaveBeenCalledTimes(1);

    // Zoom in via button then reset with '0'
    await fireEvent.click(screen.getByRole("button", { name: /zoom in/i }));
    expect(screen.getByTestId("mask-editor-zoom-value")).toHaveTextContent(
      "125%",
    );
    await fireEvent.keyDown(window, { key: "0" });
    expect(screen.getByTestId("mask-editor-zoom-value")).toHaveTextContent(
      "100%",
    );

    // Shortcuts must not fire when focused on an input element
    const rangeInput = screen.getByRole("slider", { name: /brush size/i });
    await fireEvent.keyDown(rangeInput, { key: "e" });
    expect(props.onModeChange).toHaveBeenCalledTimes(2);
  });

  it("exports 1:1 source-resolution mask independent of devicePixelRatio", () => {
    const originalDpr = window.devicePixelRatio;
    Object.defineProperty(window, "devicePixelRatio", {
      value: 1.5,
      configurable: true,
    });

    try {
      const { component } = renderEditor({
        sourceWidth: 640,
        sourceHeight: 480,
        strokes: [],
      });
      const exported = (
        component as unknown as { exportMask: () => MaskExportResult }
      ).exportMask();
      expect(exported.width).toBe(640);
      expect(exported.height).toBe(480);
      expect(exported.isEmpty).toBe(true);
    } finally {
      Object.defineProperty(window, "devicePixelRatio", {
        value: originalDpr,
        configurable: true,
      });
    }
  });
});
