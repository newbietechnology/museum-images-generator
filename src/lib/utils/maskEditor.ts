import type { CursorRingSpec, MaskToolMode } from "$lib/types/erase";

export const MASK_BRUSH_MIN_PX = 5;
export const MASK_BRUSH_MAX_PX = 200;
export const MASK_BRUSH_DEFAULT_PX = 40;
export const MASK_BRUSH_STEP_THRESHOLD_PX = 50;
export const MASK_BRUSH_SMALL_STEP_PX = 5;
export const MASK_BRUSH_LARGE_STEP_PX = 10;
export const MASK_OVERLAY_OPACITY = 0.5;
export const MASK_OVERLAY_COLOR = "#ec4899";
export const CURSOR_CENTER_DOT_MIN_PX = 24;

/** Clamp brush size to `[5, 200]`, falling back to default for non-finite values. */
export function clampBrushSize(size: number): number {
  if (!Number.isFinite(size)) {
    return MASK_BRUSH_DEFAULT_PX;
  }
  return Math.min(
    MASK_BRUSH_MAX_PX,
    Math.max(MASK_BRUSH_MIN_PX, Math.round(size)),
  );
}

/** Step brush size by 5px below/at 50px and 10px above 50px, clamped to `[5, 200]`. */
export function stepBrushSize(
  current: number,
  direction: "increase" | "decrease",
): number {
  const clamped = clampBrushSize(current);
  const delta =
    direction === "increase"
      ? clamped < MASK_BRUSH_STEP_THRESHOLD_PX
        ? MASK_BRUSH_SMALL_STEP_PX
        : MASK_BRUSH_LARGE_STEP_PX
      : clamped <= MASK_BRUSH_STEP_THRESHOLD_PX
        ? -MASK_BRUSH_SMALL_STEP_PX
        : -MASK_BRUSH_LARGE_STEP_PX;

  return clampBrushSize(clamped + delta);
}

/** Compute dual-stroke high-contrast cursor ring specs scaled to the canvas viewport. */
export function getCursorRingSpec(
  brushSize: number,
  stageScale: number,
  mode: MaskToolMode,
): CursorRingSpec {
  const safeScale =
    Number.isFinite(stageScale) && stageScale > 0 ? stageScale : 1;
  const diameterPx = Math.max(
    4,
    Math.round(clampBrushSize(brushSize) * safeScale),
  );

  return {
    diameterPx,
    innerStroke: "#ffffff",
    innerStrokeWidth: 1.5,
    outerStroke: "#09090b",
    outerStrokeWidth: 1,
    fill: mode === "brush" ? "rgba(236, 72, 153, 0.18)" : "transparent",
    dash: mode === "brush" ? [] : [4, 3],
    showCenterDot: diameterPx >= CURSOR_CENTER_DOT_MIN_PX,
  };
}
