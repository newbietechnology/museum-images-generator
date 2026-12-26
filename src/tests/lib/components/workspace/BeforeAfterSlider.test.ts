import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import BeforeAfterSlider from "$lib/components/workspace/BeforeAfterSlider.svelte";
import { setLocale } from "$lib/paraglide/runtime";

describe("BeforeAfterSlider", () => {
  beforeEach(() => {
    localStorage.clear();
    void setLocale("en", { reload: false });
  });

  it("renders before/after images, badges, metadata, and updates split via keyboard", async () => {
    render(BeforeAfterSlider, {
      props: {
        beforeSrc: "asset://before.png",
        afterSrc: "asset://after.webp",
        beforeMeta: "Original · 4.2 MB",
        afterMeta: "WebP · 380 KB",
        footerMeta: "1920×1080 px · 380 KB",
      },
    });

    expect(screen.getByText("Before")).toBeInTheDocument();
    expect(screen.getByText("After")).toBeInTheDocument();
    expect(screen.getByText("Original · 4.2 MB")).toBeInTheDocument();
    expect(screen.getByText("WebP · 380 KB")).toBeInTheDocument();
    expect(screen.getByText("1920×1080 px · 380 KB")).toBeInTheDocument();

    const slider = screen.getByRole("slider", {
      name: "Compare before and after position",
    });
    expect(slider).toHaveAttribute("aria-valuenow", "50");

    await fireEvent.keyDown(slider, { key: "ArrowRight", shiftKey: true });
    expect(slider).toHaveAttribute("aria-valuenow", "60");

    await fireEvent.keyDown(slider, { key: "ArrowLeft" });
    expect(slider).toHaveAttribute("aria-valuenow", "58");

    await fireEvent.keyDown(slider, { key: "Home" });
    expect(slider).toHaveAttribute("aria-valuenow", "0");

    await fireEvent.keyDown(slider, { key: "End" });
    expect(slider).toHaveAttribute("aria-valuenow", "100");
  });

  it("supports zoom in/out, fit reset, wheel zoom, panning when zoomed, and checkerboard toggle", async () => {
    const onZoomChange = vi.fn();

    render(BeforeAfterSlider, {
      props: {
        beforeSrc: "asset://before.png",
        afterSrc: "asset://after.webp",
        checkerboard: false,
        onZoomChange,
      },
    });

    const zoomValue = screen.getByTestId("before-after-zoom-value");
    const stage = screen.getByTestId("before-after-stage");
    const beforeClip = screen.getByTestId("before-after-before-clip");
    const afterClip = screen.getByTestId("before-after-after-clip");
    const beforeLayer = screen.getByTestId("before-after-before-layer");
    const afterLayer = screen.getByTestId("before-after-after-layer");

    expect(screen.getByAltText("Before")).toHaveAttribute(
      "src",
      "asset://before.png",
    );
    expect(screen.getByAltText("After")).toHaveAttribute(
      "src",
      "asset://after.webp",
    );
    expect(beforeClip.style.clipPath).toMatch(/^inset\(0(?:px)? 50% 0(?:px)? 0(?:px)?\)$/);
    expect(afterClip.style.clipPath).toMatch(/^inset\(0(?:px)? 0(?:px)? 0(?:px)? 50%\)$/);
    expect(beforeClip.style.transform).toBe("");
    expect(afterClip.style.transform).toBe("");
    expect(beforeLayer.style.clipPath).toBe("");
    expect(afterLayer.style.clipPath).toBe("");

    expect(zoomValue).toHaveTextContent("100%");
    expect(stage.className).toContain("bg-viewport");

    await fireEvent.click(screen.getByRole("button", { name: "Zoom in" }));
    expect(zoomValue).toHaveTextContent("125%");
    expect(onZoomChange).toHaveBeenLastCalledWith(125);

    // Drag to pan while zoomed > 100% — clip wrappers stay unscaled/aligned with divider
    await fireEvent.pointerDown(stage, { button: 0, clientX: 100, clientY: 100 });
    await fireEvent.pointerMove(stage, { clientX: 140, clientY: 125 });
    await fireEvent.pointerUp(stage);
    expect(beforeLayer.style.transform).toBe(
      "translate3d(40px, 25px, 0px) scale(1.25)",
    );
    expect(afterLayer.style.transform).toBe(
      "translate3d(40px, 25px, 0px) scale(1.25)",
    );
    expect(beforeClip.style.transform).toBe("");
    expect(afterClip.style.transform).toBe("");
    expect(beforeClip.style.clipPath).toMatch(/^inset\(0(?:px)? 50% 0(?:px)? 0(?:px)?\)$/);
    expect(afterClip.style.clipPath).toMatch(/^inset\(0(?:px)? 0(?:px)? 0(?:px)? 50%\)$/);

    // Wheel zoom out back to 100% resets pan
    await fireEvent.wheel(stage, { deltaY: 100 });
    expect(zoomValue).toHaveTextContent("100%");
    expect(beforeLayer.style.transform).toBe(
      "translate3d(0px, 0px, 0px) scale(1)",
    );
    expect(afterLayer.style.transform).toBe(
      "translate3d(0px, 0px, 0px) scale(1)",
    );

    // Zoom out to 75%, then Fit back to 100%
    await fireEvent.click(screen.getByRole("button", { name: "Zoom out" }));
    expect(zoomValue).toHaveTextContent("75%");

    await fireEvent.click(screen.getByRole("button", { name: "Fit" }));
    expect(zoomValue).toHaveTextContent("100%");

    // Toggle checkerboard backdrop
    const checkerboardBtn = screen.getByRole("button", {
      name: "Toggle checkerboard backdrop",
    });
    expect(checkerboardBtn).toHaveAttribute("aria-pressed", "false");
    await fireEvent.click(checkerboardBtn);
    expect(checkerboardBtn).toHaveAttribute("aria-pressed", "true");
    expect(stage.className).toContain("bg-checkerboard");
  });
});
