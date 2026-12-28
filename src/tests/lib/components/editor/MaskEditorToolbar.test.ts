import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import MaskEditorToolbar from "$lib/components/editor/MaskEditorToolbar.svelte";
import * as m from "$lib/paraglide/messages";
import { setLocale } from "$lib/paraglide/runtime";

function renderToolbar(
  overrides: Partial<{
    mode: "brush" | "eraser";
    brushSize: number;
    maskVisible: boolean;
    canUndo: boolean;
    canRedo: boolean;
    hasMask: boolean;
    disabled: boolean;
    onModeChange: (mode: "brush" | "eraser") => void;
    onBrushSizeChange: (size: number) => void;
    onToggleMaskVisibility: () => void;
    onUndo: () => void;
    onRedo: () => void;
    onClearMask: () => void;
  }> = {},
) {
  const props = {
    mode: "brush" as const,
    brushSize: 40,
    onModeChange: vi.fn(),
    onBrushSizeChange: vi.fn(),
    onUndo: vi.fn(),
    onRedo: vi.fn(),
    onClearMask: vi.fn(),
    ...overrides,
  };

  render(MaskEditorToolbar, { props });
  return props;
}

describe("MaskEditorToolbar", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders toolbar controls and switches between brush and eraser modes", async () => {
    const props = renderToolbar({ mode: "brush", brushSize: 40 });

    expect(
      screen.getByRole("toolbar", { name: m.tools_erase_toolbar_aria() }),
    ).toBeInTheDocument();

    const brushBtn = screen.getByRole("button", {
      name: m.tools_erase_brush_label(),
    });
    const eraserBtn = screen.getByRole("button", {
      name: m.tools_erase_eraser_label(),
    });

    expect(brushBtn).toHaveAttribute("aria-pressed", "true");
    expect(eraserBtn).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByText("40 px")).toBeInTheDocument();

    await fireEvent.click(eraserBtn);
    expect(props.onModeChange).toHaveBeenCalledWith("eraser");

    await fireEvent.click(brushBtn);
    expect(props.onModeChange).toHaveBeenCalledWith("brush");
  });

  it("steps and slides brush size and disables step buttons at bounds", async () => {
    const props = renderToolbar({ brushSize: 40 });

    const decreaseBtn = screen.getByRole("button", {
      name: m.tools_erase_brush_decrease_aria(),
    });
    const increaseBtn = screen.getByRole("button", {
      name: m.tools_erase_brush_increase_aria(),
    });
    const slider = screen.getByRole<HTMLInputElement>("slider", {
      name: m.tools_erase_brush_size_label(),
    });

    expect(slider.min).toBe("5");
    expect(slider.max).toBe("200");
    expect(slider.value).toBe("40");

    await fireEvent.click(decreaseBtn);
    expect(props.onBrushSizeChange).toHaveBeenCalledWith(35);

    await fireEvent.click(increaseBtn);
    expect(props.onBrushSizeChange).toHaveBeenCalledWith(45);

    await fireEvent.input(slider, { target: { value: "120" } });
    expect(props.onBrushSizeChange).toHaveBeenCalledWith(120);
  });

  it("disables decrease at minimum brush size and increase at maximum brush size", () => {
    const minView = render(MaskEditorToolbar, {
      props: {
        mode: "brush",
        brushSize: 5,
        onModeChange: vi.fn(),
        onBrushSizeChange: vi.fn(),
        onUndo: vi.fn(),
        onRedo: vi.fn(),
        onClearMask: vi.fn(),
      },
    });
    expect(
      screen.getByRole("button", { name: m.tools_erase_brush_decrease_aria() }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: m.tools_erase_brush_increase_aria() }),
    ).toBeEnabled();
    minView.unmount();

    renderToolbar({ brushSize: 200 });
    expect(
      screen.getByRole("button", { name: m.tools_erase_brush_decrease_aria() }),
    ).toBeEnabled();
    expect(
      screen.getByRole("button", { name: m.tools_erase_brush_increase_aria() }),
    ).toBeDisabled();
  });

  it("handles optional mask visibility toggle and history/clear actions", async () => {
    const withoutToggle = render(MaskEditorToolbar, {
      props: {
        mode: "brush",
        brushSize: 40,
        onModeChange: vi.fn(),
        onBrushSizeChange: vi.fn(),
        onUndo: vi.fn(),
        onRedo: vi.fn(),
        onClearMask: vi.fn(),
      },
    });
    expect(
      screen.queryByRole("button", { name: m.tools_erase_mask_hide_aria() }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: m.tools_erase_mask_show_aria() }),
    ).not.toBeInTheDocument();
    withoutToggle.unmount();

    const props = renderToolbar({
      maskVisible: false,
      canUndo: true,
      canRedo: true,
      hasMask: true,
      onToggleMaskVisibility: vi.fn(),
    });

    const visibilityBtn = screen.getByRole("button", {
      name: m.tools_erase_mask_show_aria(),
    });
    expect(visibilityBtn).toHaveAttribute("aria-pressed", "false");
    await fireEvent.click(visibilityBtn);
    expect(props.onToggleMaskVisibility).toHaveBeenCalledTimes(1);

    await fireEvent.click(
      screen.getByRole("button", { name: m.tools_erase_undo_aria() }),
    );
    expect(props.onUndo).toHaveBeenCalledTimes(1);

    await fireEvent.click(
      screen.getByRole("button", { name: m.tools_erase_redo_aria() }),
    );
    expect(props.onRedo).toHaveBeenCalledTimes(1);

    await fireEvent.click(
      screen.getByRole("button", { name: m.tools_erase_clear_mask_action() }),
    );
    expect(props.onClearMask).toHaveBeenCalledTimes(1);
  });

  it("disables all controls when disabled is true or history/mask flags are false", () => {
    const first = render(MaskEditorToolbar, {
      props: {
        mode: "brush",
        brushSize: 40,
        canUndo: false,
        canRedo: false,
        hasMask: false,
        onModeChange: vi.fn(),
        onBrushSizeChange: vi.fn(),
        onUndo: vi.fn(),
        onRedo: vi.fn(),
        onClearMask: vi.fn(),
      },
    });
    expect(
      screen.getByRole("button", { name: m.tools_erase_undo_aria() }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: m.tools_erase_redo_aria() }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: m.tools_erase_clear_mask_action() }),
    ).toBeDisabled();
    first.unmount();

    renderToolbar({
      canUndo: true,
      canRedo: true,
      hasMask: true,
      disabled: true,
      onToggleMaskVisibility: vi.fn(),
    });

    expect(
      screen.getByRole("button", { name: m.tools_erase_brush_label() }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: m.tools_erase_eraser_label() }),
    ).toBeDisabled();
    expect(
      screen.getByRole("slider", { name: m.tools_erase_brush_size_label() }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: m.tools_erase_mask_hide_aria() }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: m.tools_erase_undo_aria() }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: m.tools_erase_redo_aria() }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: m.tools_erase_clear_mask_action() }),
    ).toBeDisabled();
  });
});
