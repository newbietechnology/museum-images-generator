import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ThumbnailStepperHeader from "$lib/components/thumbnail/ThumbnailStepperHeader.svelte";
import * as m from "$lib/paraglide/messages";
import { setLocale } from "$lib/paraglide/runtime";

describe("ThumbnailStepperHeader", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders all 4 wizard steps in order and marks the current step with aria-current", () => {
    render(ThumbnailStepperHeader, {
      props: { currentStep: "instructions" },
    });

    const nav = screen.getByRole("navigation", {
      name: m.tools_thumbnail_stepper_aria(),
    });
    expect(nav).toBeInTheDocument();

    const items = screen.getAllByRole("listitem");
    expect(items).toHaveLength(4);
    expect(items[0]).toHaveTextContent(m.tools_thumbnail_step_url_label());
    expect(items[1]).toHaveTextContent(m.tools_thumbnail_step_face_label());
    expect(items[2]).toHaveTextContent(
      m.tools_thumbnail_step_instructions_label(),
    );
    expect(items[3]).toHaveTextContent(
      m.tools_thumbnail_step_analyzing_label(),
    );

    const activeStepButton = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_step_instructions_label(), "i"),
    });
    expect(activeStepButton).toHaveAttribute("aria-current", "step");
  });

  it("allows navigating back to completed steps while keeping future steps disabled", async () => {
    const onSelectStep = vi.fn();
    render(ThumbnailStepperHeader, {
      props: {
        currentStep: "instructions",
        onSelectStep,
      },
    });

    const urlButton = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_step_url_label(), "i"),
    });
    const faceButton = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_step_face_label(), "i"),
    });
    const analyzingButton = screen.getByRole("button", {
      name: new RegExp(m.tools_thumbnail_step_analyzing_label(), "i"),
    });

    expect(urlButton).not.toBeDisabled();
    expect(faceButton).not.toBeDisabled();
    expect(analyzingButton).toBeDisabled();

    await fireEvent.click(faceButton);
    expect(onSelectStep).toHaveBeenCalledTimes(1);
    expect(onSelectStep).toHaveBeenCalledWith("face");
  });

  it("disables all step navigation buttons when disabled is true", () => {
    const onSelectStep = vi.fn();
    render(ThumbnailStepperHeader, {
      props: {
        currentStep: "analyzing",
        disabled: true,
        onSelectStep,
      },
    });

    for (const button of screen.getAllByRole("button")) {
      expect(button).toBeDisabled();
    }
  });
});
