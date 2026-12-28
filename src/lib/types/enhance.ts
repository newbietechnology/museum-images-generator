/**
 * Shared TypeScript types for the Upscale / Enhance tool (`UpscaleSizeGuardModal`).
 */

export type UpscaleFactor = 2 | 4 | 6 | 8 | 10;

export type UpscaleGuardTier = "none" | "warn" | "confirm";

export interface UpscaleSizeGuardEvaluation {
  tier: UpscaleGuardTier;
  sourceWidth: number;
  sourceHeight: number;
  outputWidth: number;
  outputHeight: number;
  estimatedTiles: number;
  canDowngradeTo2x: boolean;
}
