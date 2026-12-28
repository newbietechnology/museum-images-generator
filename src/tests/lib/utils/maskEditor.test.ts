import { describe, expect, it } from "vitest";
import {
  CURSOR_CENTER_DOT_MIN_PX,
  MASK_BRUSH_DEFAULT_PX,
  MASK_BRUSH_MAX_PX,
  MASK_BRUSH_MIN_PX,
  clampBrushSize,
  getCursorRingSpec,
  stepBrushSize,
} from "$lib/utils/maskEditor";

describe("maskEditor utils", () => {
  it("clamps brush sizes to [5, 200] and falls back for non-finite input", () => {
    expect(clampBrushSize(0)).toBe(MASK_BRUSH_MIN_PX);
    expect(clampBrushSize(4.4)).toBe(MASK_BRUSH_MIN_PX);
    expect(clampBrushSize(201)).toBe(MASK_BRUSH_MAX_PX);
    expect(clampBrushSize(42.6)).toBe(43);
    expect(clampBrushSize(Number.NaN)).toBe(MASK_BRUSH_DEFAULT_PX);
    expect(clampBrushSize(Number.POSITIVE_INFINITY)).toBe(MASK_BRUSH_DEFAULT_PX);
  });

  it("steps brush size adaptively across the 50px threshold and clamps bounds", () => {
    expect(stepBrushSize(5, "decrease")).toBe(5);
    expect(stepBrushSize(45, "increase")).toBe(50);
    expect(stepBrushSize(50, "increase")).toBe(60);
    expect(stepBrushSize(60, "decrease")).toBe(50);
    expect(stepBrushSize(50, "decrease")).toBe(45);
    expect(stepBrushSize(200, "increase")).toBe(200);
  });

  it("builds dual-stroke cursor ring specs for brush and eraser modes with scale and center dot threshold", () => {
    const smallBrush = getCursorRingSpec(10, 2, "brush");
    expect(smallBrush).toEqual({
      diameterPx: 20,
      innerStroke: "#ffffff",
      innerStrokeWidth: 1.5,
      outerStroke: "#09090b",
      outerStrokeWidth: 1,
      fill: "rgba(236, 72, 153, 0.18)",
      dash: [],
      showCenterDot: false,
    });
    expect(smallBrush.diameterPx).toBeLessThan(CURSOR_CENTER_DOT_MIN_PX);

    const thresholdBrush = getCursorRingSpec(24, 1, "brush");
    expect(thresholdBrush.diameterPx).toBe(24);
    expect(thresholdBrush.showCenterDot).toBe(true);

    const eraser = getCursorRingSpec(40, 1.5, "eraser");
    expect(eraser).toEqual({
      diameterPx: 60,
      innerStroke: "#ffffff",
      innerStrokeWidth: 1.5,
      outerStroke: "#09090b",
      outerStrokeWidth: 1,
      fill: "transparent",
      dash: [4, 3],
      showCenterDot: true,
    });

    const invalidScale = getCursorRingSpec(5, 0, "eraser");
    expect(invalidScale.diameterPx).toBe(5);

    const minDiameter = getCursorRingSpec(5, 0.2, "brush");
    expect(minDiameter.diameterPx).toBe(4);
  });
});
