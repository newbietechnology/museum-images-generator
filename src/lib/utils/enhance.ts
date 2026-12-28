import type {
  UpscaleFactor,
  UpscaleGuardTier,
  UpscaleSizeGuardEvaluation,
} from "$lib/types/enhance";

export const UPSCALE_WARN_DIM_PX = 2048;
export const UPSCALE_CONFIRM_DIM_PX = 4096;
export const UPSCALE_DEFAULT_TILE_PX = 512;
export const UPSCALE_SCALE_STEPS: readonly UpscaleFactor[] = [2, 4, 6, 8, 10];

function sanitizeDimension(value: number): number {
  if (!Number.isFinite(value)) {
    return 0;
  }
  return Math.max(0, Math.round(value));
}

/** Estimate total tiled inference passes for a given image and tile size. */
export function estimateUpscaleTiles(
  width: number,
  height: number,
  tileSize = UPSCALE_DEFAULT_TILE_PX,
): number {
  if (
    !Number.isFinite(width) ||
    !Number.isFinite(height) ||
    !Number.isFinite(tileSize) ||
    width <= 0 ||
    height <= 0 ||
    tileSize <= 0
  ) {
    return 0;
  }
  return Math.ceil(width / tileSize) * Math.ceil(height / tileSize);
}

/** Evaluate whether an upscale job needs a warning banner, confirmation modal, or neither. */
export function evaluateUpscaleSizeGuard(
  sourceWidth: number,
  sourceHeight: number,
  scale: UpscaleFactor,
): UpscaleSizeGuardEvaluation {
  const w = sanitizeDimension(sourceWidth);
  const h = sanitizeDimension(sourceHeight);
  const maxDim = Math.max(w, h);
  const tier: UpscaleGuardTier =
    maxDim > UPSCALE_CONFIRM_DIM_PX
      ? "confirm"
      : maxDim > UPSCALE_WARN_DIM_PX
        ? "warn"
        : "none";

  return {
    tier,
    sourceWidth: w,
    sourceHeight: h,
    outputWidth: w * scale,
    outputHeight: h * scale,
    estimatedTiles: estimateUpscaleTiles(w, h),
    canDowngradeTo2x: scale > 2,
  };
}
