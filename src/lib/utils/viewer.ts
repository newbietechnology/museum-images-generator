/**
 * Pure, stateless math and formatting helpers for workspace image viewers
 * (`BeforeAfterSlider`) and background job progress indicators (`JobProgress`).
 */

export const VIEWER_MIN_ZOOM = 25;
export const VIEWER_MAX_ZOOM = 400;
export const VIEWER_DEFAULT_ZOOM = 100;
export const VIEWER_ZOOM_STEP = 25;

/**
 * Clamps a zoom percentage into `[25, 400]` and rounds to the nearest integer.
 */
export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) {
    return VIEWER_DEFAULT_ZOOM;
  }
  return Math.round(Math.min(VIEWER_MAX_ZOOM, Math.max(VIEWER_MIN_ZOOM, zoom)));
}

/**
 * Steps zoom up or down by `VIEWER_ZOOM_STEP` (25%) while staying within `[25, 400]`.
 */
export function stepZoom(
  currentZoom: number,
  direction: "in" | "out",
  step: number = VIEWER_ZOOM_STEP,
): number {
  const delta = direction === "in" ? step : -step;
  return clampZoom(currentZoom + delta);
}

/**
 * Clamps a before/after split divider percentage into `[0, 100]`.
 */
export function clampSplitPercent(percent: number): number {
  if (!Number.isFinite(percent)) {
    return 50;
  }
  return Math.min(100, Math.max(0, percent));
}

/**
 * Converts a normalized job progress ratio (`0.0`..`1.0`) into an integer
 * percentage in `[0, 100]`.
 */
export function clampProgressPercent(progress: number): number {
  if (!Number.isFinite(progress)) {
    return 0;
  }
  return Math.round(Math.min(1, Math.max(0, progress)) * 100);
}

/**
 * Formats an elapsed duration in whole seconds as `MM:SS` (or `H:MM:SS` when >= 1 hour).
 */
export function formatElapsedDuration(totalSeconds: number): string {
  const safeSeconds =
    Number.isFinite(totalSeconds) && totalSeconds > 0
      ? Math.floor(totalSeconds)
      : 0;
  const hours = Math.floor(safeSeconds / 3600);
  const minutes = Math.floor((safeSeconds % 3600) / 60);
  const seconds = safeSeconds % 60;

  const mm = String(minutes).padStart(2, "0");
  const ss = String(seconds).padStart(2, "0");

  if (hours > 0) {
    return `${hours}:${mm}:${ss}`;
  }
  return `${mm}:${ss}`;
}
