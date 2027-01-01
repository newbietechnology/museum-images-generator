import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ThumbnailEditSelectionBar from "$lib/components/thumbnail/ThumbnailEditSelectionBar.svelte";
import * as m from "$lib/paraglide/messages";
import { setLocale } from "$lib/paraglide/runtime";
import type {
  ThumbnailComposerToolMode,
  ThumbnailSelectableObject,
} from "$lib/types/thumbnail";

function renderSelectionBar(
  overrides: Partial<{
    mode: ThumbnailComposerToolMode;
    selectedObject: ThumbnailSelectableObject | null;
    brushSize: number;
    maskCoverage: number;
    canUndo: boolean;
    canRedo: boolean;
    hasInpaintModel: boolean;
    hasRemoveBgModel: boolean;
    busy: boolean;
    disabled: boolean;
    onModeChange: (mode: ThumbnailComposerToolMode) => void;
    onBrushSizeChange: (size: number) => void;
    onUndo: () => void;
    onRedo: () => void;
    onClearMask: () => void;
    onDeleteSelectedObject: () => void;
    onDeleteObject: () => void;
    onRemoveBg: () => void;
    onOpenModelSettings: () => void;
  }> = {},
) {
  const props = {
    mode: "brush" as ThumbnailComposerToolMode,
    selectedObject: null as ThumbnailSelectableObject | null,
    brushSize: 40,
    maskCoverage: 0.15,
    canUndo: true,
    canRedo: false,
    hasInpaintModel: true,
    hasRemoveBgModel: true,
    busy: false,
    disabled: false,
    onModeChange: vi.fn(),
    onBrushSizeChange: vi.fn(),
    onUndo: vi.fn(),
    onRedo: vi.fn(),
    onClearMask: vi.fn(),
    onDeleteSelectedObject: vi.fn(),
    onDeleteObject: vi.fn(),
    onRemoveBg: vi.fn(),
    onOpenModelSettings: vi.fn(),
    ...overrides,
  };
  render(ThumbnailEditSelectionBar, { props });
  return props;
}

describe("ThumbnailEditSelectionBar", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders Selection tools beside Selection actions with no mask visibility eye toggle", async () => {
    const props = renderSelectionBar();

    const toolsGroup = screen.getByRole("group", {
      name: m.tools_thumbnail_selection_tools_aria(),
    });
    const actionsGroup = screen.getByRole("group", {
      name: m.tools_thumbnail_selection_actions_aria(),
    });

    const brushBtn = within(toolsGroup).getByRole("button", {
      name: new RegExp(m.tools_thumbnail_brush_label(), "i"),
    });
    const eraserBtn = within(toolsGroup).getByRole("button", {
      name: new RegExp(m.tools_thumbnail_eraser_label(), "i"),
    });
    expect(brushBtn).toHaveAttribute("aria-pressed", "true");
    expect(eraserBtn).toHaveAttribute("aria-pressed", "false");

    await fireEvent.click(eraserBtn);
    expect(props.onModeChange).toHaveBeenCalledWith("eraser");

    const deleteBtn = within(actionsGroup).getByRole("button", {
      name: m.tools_thumbnail_delete_object_action(),
    });
    const removeBgBtn = within(actionsGroup).getByRole("button", {
      name: m.tools_thumbnail_remove_bg_action(),
    });

    expect(deleteBtn).not.toBeDisabled();
    expect(removeBgBtn).not.toBeDisabled();

    await fireEvent.click(deleteBtn);
    await fireEvent.click(removeBgBtn);
    expect(props.onDeleteObject).toHaveBeenCalledTimes(1);
    expect(props.onRemoveBg).toHaveBeenCalledTimes(1);

    // MaskEditor invariant: zero mask visibility eye toggle
    expect(
      screen.queryByRole("button", { name: /mask.*visibility|eye|hide mask/i }),
    ).not.toBeInTheDocument();
  });

  it("steps brush size using adaptive 5px/10px increments and exposes Clear Mask", async () => {
    const props = renderSelectionBar({ brushSize: 45, maskCoverage: 0.2 });

    const decreaseBtn = screen.getByRole("button", {
      name: m.tools_erase_brush_decrease_aria(),
    });
    const increaseBtn = screen.getByRole("button", {
      name: m.tools_erase_brush_increase_aria(),
    });

    await fireEvent.click(decreaseBtn);
    expect(props.onBrushSizeChange).toHaveBeenCalledWith(40);

    await fireEvent.click(increaseBtn);
    expect(props.onBrushSizeChange).toHaveBeenCalledWith(50);

    const clearBtn = screen.getByRole("button", {
      name: m.tools_erase_clear_mask_action(),
    });
    await fireEvent.click(clearBtn);
    expect(props.onClearMask).toHaveBeenCalledTimes(1);
  });

  it("disables Delete Object with aria-describedby when maskCoverage is 0 while keeping Remove BG active", () => {
    renderSelectionBar({ maskCoverage: 0 });

    const deleteBtn = screen.getByRole("button", {
      name: m.tools_thumbnail_delete_object_action(),
    });
    const removeBgBtn = screen.getByRole("button", {
      name: m.tools_thumbnail_remove_bg_action(),
    });

    expect(deleteBtn).toBeDisabled();
    const describedById = deleteBtn.getAttribute("aria-describedby");
    expect(describedById).toBeTruthy();
    const hintEl = document.getElementById(describedById!);
    expect(hintEl).toHaveTextContent(m.tools_thumbnail_delete_empty_hint());

    expect(removeBgBtn).not.toBeDisabled();
  });

  it("disables only the affected action with missing-model hint when ONNX models are absent", async () => {
    const props = renderSelectionBar({
      maskCoverage: 0.25,
      hasInpaintModel: false,
      hasRemoveBgModel: true,
    });

    const deleteBtn = screen.getByRole("button", {
      name: m.tools_thumbnail_delete_object_action(),
    });
    const removeBgBtn = screen.getByRole("button", {
      name: m.tools_thumbnail_remove_bg_action(),
    });

    expect(deleteBtn).toBeDisabled();
    const describedById = deleteBtn.getAttribute("aria-describedby");
    expect(describedById).toBeTruthy();
    expect(document.getElementById(describedById!)).toHaveTextContent(
      m.tools_thumbnail_model_missing_hint({ model: "LaMa / MI-GAN" }),
    );
    expect(removeBgBtn).not.toBeDisabled();

    const settingsBtn = screen.getByRole("button", {
      name: m.common_state_model_settings_action(),
    });
    await fireEvent.click(settingsBtn);
    expect(props.onOpenModelSettings).toHaveBeenCalledTimes(1);
  });

  it("exposes Select Area (M) and Hand (H) tools and disables brush sizing in Hand mode", async () => {
    const props = renderSelectionBar({ mode: "hand" });

    const toolsGroup = screen.getByRole("group", {
      name: m.tools_thumbnail_selection_tools_aria(),
    });
    const areaBtn = within(toolsGroup).getByRole("button", {
      name: new RegExp(m.tools_thumbnail_select_area_label(), "i"),
    });
    const handBtn = within(toolsGroup).getByRole("button", {
      name: new RegExp(m.tools_thumbnail_hand_label(), "i"),
    });

    expect(handBtn).toHaveAttribute("aria-pressed", "true");
    expect(
      screen.getByLabelText(m.tools_erase_brush_size_label()),
    ).toBeDisabled();

    await fireEvent.click(areaBtn);
    expect(props.onModeChange).toHaveBeenCalledWith("marquee");
  });

  it("exposes Select Object (V) tool and contextual Remove Selected action", async () => {
    const props = renderSelectionBar({
      mode: "select",
      selectedObject: "headline",
    });

    const toolsGroup = screen.getByRole("group", {
      name: m.tools_thumbnail_selection_tools_aria(),
    });
    const selectBtn = within(toolsGroup).getByRole("button", {
      name: new RegExp(`^${m.tools_thumbnail_select_object_label()}$`, "i"),
    });
    expect(selectBtn).toHaveAttribute("aria-pressed", "true");
    expect(
      screen.getByLabelText(m.tools_erase_brush_size_label()),
    ).toBeDisabled();

    const removeSelectedBtn = screen.getByRole("button", {
      name: m.tools_thumbnail_delete_selected_action(),
    });
    await fireEvent.click(removeSelectedBtn);
    expect(props.onDeleteSelectedObject).toHaveBeenCalledTimes(1);
  });
});
