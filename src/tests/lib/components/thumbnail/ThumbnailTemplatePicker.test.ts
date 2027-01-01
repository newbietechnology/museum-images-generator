import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ThumbnailTemplatePicker from "$lib/components/thumbnail/ThumbnailTemplatePicker.svelte";
import * as m from "$lib/paraglide/messages";
import { setLocale } from "$lib/paraglide/runtime";
import type {
  ThumbnailAspectRatio,
  ThumbnailTemplateId,
} from "$lib/types/thumbnail";

function renderPicker(
  overrides: Partial<{
    aspectRatio: ThumbnailAspectRatio;
    selectedTemplateId: ThumbnailTemplateId;
    disabled: boolean;
    onAspectRatioChange: (ratio: ThumbnailAspectRatio) => void;
    onTemplateChange: (id: ThumbnailTemplateId) => void;
  }> = {},
) {
  const props = {
    aspectRatio: "16:9" as ThumbnailAspectRatio,
    selectedTemplateId: "classic_hook" as ThumbnailTemplateId,
    onAspectRatioChange: vi.fn(),
    onTemplateChange: vi.fn(),
    ...overrides,
  };
  render(ThumbnailTemplatePicker, { props });
  return props;
}

describe("ThumbnailTemplatePicker", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("switches between 16:9 (1280x720) and 9:16 (720x1280) aspect ratios", async () => {
    const props = renderPicker({ aspectRatio: "16:9" });

    const landscapeBtn = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_ratio_landscape_label(), "i"),
    });
    const shortsBtn = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_ratio_shorts_label(), "i"),
    });

    expect(landscapeBtn).toHaveAttribute("aria-pressed", "true");
    expect(shortsBtn).toHaveAttribute("aria-pressed", "false");
    expect(landscapeBtn).toHaveTextContent("1280×720");
    expect(shortsBtn).toHaveTextContent("720×1280");

    await fireEvent.click(shortsBtn);
    expect(props.onAspectRatioChange).toHaveBeenCalledWith("9:16");
  });

  it("lists 16:9 composer templates and notifies onTemplateChange", async () => {
    const props = renderPicker({
      aspectRatio: "16:9",
      selectedTemplateId: "classic_hook",
    });

    const classicBtn = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_template_classic_hook(), "i"),
    });
    const faceBtn = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_template_face_reaction(), "i"),
    });
    const minimalBtn = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_template_minimal_bold(), "i"),
    });
    const splitBtn = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_template_split_comparison(), "i"),
    });
    const focusBtn = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_template_reaction_focus(), "i"),
    });

    expect(classicBtn).toHaveAttribute("aria-pressed", "true");
    expect(faceBtn).toHaveAttribute("aria-pressed", "false");
    expect(minimalBtn).toBeInTheDocument();
    expect(splitBtn).toBeInTheDocument();
    expect(focusBtn).toBeInTheDocument();

    await fireEvent.click(splitBtn);
    expect(props.onTemplateChange).toHaveBeenCalledWith("split_comparison");
  });

  it("shows the 9:16 Shorts Spotlight template when 9:16 aspect ratio is active", () => {
    renderPicker({
      aspectRatio: "9:16",
      selectedTemplateId: "shorts_spotlight",
    });

    const shortsTemplateBtn = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_template_shorts_spotlight(), "i"),
    });
    expect(shortsTemplateBtn).toHaveAttribute("aria-pressed", "true");
    expect(
      screen.queryByRole("button", {
        name: new RegExp(m.tools_thumbnail_template_classic_hook(), "i"),
      }),
    ).not.toBeInTheDocument();
  });
});
