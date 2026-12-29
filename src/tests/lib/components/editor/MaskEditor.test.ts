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
      canUndo: true,
      canRedo: true,
      disabled: false,
      onModeChange: vi.fn(),
      onBrushSizeChange: vi.fn(),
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

  it("commits brush, eraser, and subsequent brush strokes cleanly across mode switches", async () => {
    const committed: MaskStroke[] = [];
    const { rerender, props } = renderEditor({
      onStrokeCommit: vi.fn((stroke: MaskStroke) => committed.push(stroke)),
    });
    const stageEl = screen.getByTestId("mask-editor-stage");

    // 1. Paint with brush
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 100, clientY: 100 });
    await fireEvent.pointerMove(stageEl, { clientX: 140, clientY: 120 });
    await fireEvent.pointerUp(stageEl, { button: 0 });
    expect(committed).toHaveLength(1);
    expect(committed[0].mode).toBe("brush");
    expect(committed[0].points.length).toBeGreaterThanOrEqual(4);

    // 2. Switch to eraser and erase
    await rerender({ ...props, mode: "eraser", strokes: [...committed] });
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 110, clientY: 105 });
    await fireEvent.pointerMove(stageEl, { clientX: 130, clientY: 115 });
    await fireEvent.pointerUp(stageEl, { button: 0 });
    expect(committed).toHaveLength(2);
    expect(committed[1].mode).toBe("eraser");

    // 3. Switch back to brush and paint again
    await rerender({ ...props, mode: "brush", strokes: [...committed] });
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 200, clientY: 200 });
    await fireEvent.pointerMove(stageEl, { clientX: 240, clientY: 220 });
    await fireEvent.pointerUp(stageEl, { button: 0 });
    expect(committed).toHaveLength(3);
    expect(committed[2].mode).toBe("brush");
  });

  it("keeps Konva Stage mounted across ResizeObserver updates and Brush/Eraser switches", async () => {
    const originalRO = globalThis.ResizeObserver;
    const callbacks: ResizeObserverCallback[] = [];
    const observeSpy = vi.fn();
    const disconnectSpy = vi.fn();
    let constructCount = 0;

    class MockResizeObserver {
      constructor(cb: ResizeObserverCallback) {
        constructCount += 1;
        callbacks.push(cb);
      }
      observe = observeSpy;
      unobserve = vi.fn();
      disconnect = disconnectSpy;
    }

    globalThis.ResizeObserver = MockResizeObserver;
    try {
      const { rerender, props, unmount } = renderEditor({ mode: "brush" });
      const initialStage = screen.getByTestId("mask-editor-stage");
      expect(constructCount).toBe(1);
      expect(observeSpy).toHaveBeenCalledTimes(1);

      for (const cb of callbacks) {
        cb([], {} as ResizeObserver);
      }
      await rerender({ ...props, mode: "eraser" });
      for (const cb of callbacks) {
        cb([], {} as ResizeObserver);
      }
      await rerender({ ...props, mode: "brush" });

      expect(screen.getByTestId("mask-editor-stage")).toBe(initialStage);
      expect(constructCount).toBe(1);
      expect(disconnectSpy).toHaveBeenCalledTimes(0);

      unmount();
      expect(disconnectSpy).toHaveBeenCalledTimes(1);
    } finally {
      globalThis.ResizeObserver = originalRO;
    }
  });

  it("exports 1:1 binary masks across 100%, 125%, and 150% DPI including EXIF-oriented portrait dimensions", () => {
    const originalDpr = window.devicePixelRatio;
    try {
      for (const dpr of [1, 1.25, 1.5]) {
        Object.defineProperty(window, "devicePixelRatio", {
          value: dpr,
          configurable: true,
        });
        const { component, unmount } = renderEditor({
          sourceWidth: 480,
          sourceHeight: 640,
          strokes: [],
        });
        const exported = (
          component as unknown as { exportMask: () => MaskExportResult }
        ).exportMask();
        expect(exported.width).toBe(480);
        expect(exported.height).toBe(640);
        expect(exported.isEmpty).toBe(true);
        unmount();
      }
    } finally {
      Object.defineProperty(window, "devicePixelRatio", {
        value: originalDpr,
        configurable: true,
      });
    }
  });

  it("omits mask visibility eye toggle and notifies zero coverage when strokes are cleared", async () => {
    const onMaskCoverageChange = vi.fn();
    const brushStroke: MaskStroke = {
      id: "stroke-1",
      mode: "brush",
      size: 40,
      points: [100, 100, 160, 160],
    };

    const { rerender, props } = renderEditor({
      strokes: [brushStroke],
      onMaskCoverageChange,
    });

    expect(
      screen.queryByRole("button", { name: /mask visibility|hide mask|show mask/i }),
    ).not.toBeInTheDocument();

    await rerender({ ...props, strokes: [] });
    expect(onMaskCoverageChange).toHaveBeenCalledWith(0);
  });
});
