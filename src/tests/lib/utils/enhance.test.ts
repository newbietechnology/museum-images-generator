import { describe, expect, it } from "vitest";
import {
  UPSCALE_CONFIRM_DIM_PX,
  UPSCALE_SCALE_STEPS,
  UPSCALE_WARN_DIM_PX,
  estimateUpscaleTiles,
  evaluateUpscaleSizeGuard,
} from "$lib/utils/enhance";

describe("enhance utils", () => {
  it("estimates tile counts for exact multiples, non-multiples, and invalid dimensions", () => {
    expect(estimateUpscaleTiles(1024, 512)).toBe(2);
    expect(estimateUpscaleTiles(1025, 513)).toBe(6);
    expect(estimateUpscaleTiles(1000, 1000, 250)).toBe(16);
    expect(estimateUpscaleTiles(0, 512)).toBe(0);
    expect(estimateUpscaleTiles(512, -10)).toBe(0);
    expect(estimateUpscaleTiles(512, 512, 0)).toBe(0);
    expect(estimateUpscaleTiles(Number.NaN, 512)).toBe(0);
    expect(estimateUpscaleTiles(512, Number.POSITIVE_INFINITY)).toBe(0);
  });

  it("evaluates upscale size guard tiers and downgrade eligibility", () => {
    expect(evaluateUpscaleSizeGuard(UPSCALE_WARN_DIM_PX, 1536, 2)).toEqual({
      tier: "none",
      sourceWidth: 2048,
      sourceHeight: 1536,
      outputWidth: 4096,
      outputHeight: 3072,
      estimatedTiles: 12,
      canDowngradeTo2x: false,
    });

    expect(evaluateUpscaleSizeGuard(2049, 1024, 4)).toEqual({
      tier: "warn",
      sourceWidth: 2049,
      sourceHeight: 1024,
      outputWidth: 8196,
      outputHeight: 4096,
      estimatedTiles: 10,
      canDowngradeTo2x: true,
    });

    expect(evaluateUpscaleSizeGuard(UPSCALE_CONFIRM_DIM_PX, 2000, 2)).toEqual({
      tier: "warn",
      sourceWidth: 4096,
      sourceHeight: 2000,
      outputWidth: 8192,
      outputHeight: 4000,
      estimatedTiles: 32,
      canDowngradeTo2x: false,
    });

    expect(evaluateUpscaleSizeGuard(4097, 3000, 4)).toEqual({
      tier: "confirm",
      sourceWidth: 4097,
      sourceHeight: 3000,
      outputWidth: 16388,
      outputHeight: 12000,
      estimatedTiles: 54,
      canDowngradeTo2x: true,
    });

    expect(UPSCALE_SCALE_STEPS).toEqual([2, 4, 6, 8, 10]);

    expect(evaluateUpscaleSizeGuard(4097, 3000, 10)).toEqual({
      tier: "confirm",
      sourceWidth: 4097,
      sourceHeight: 3000,
      outputWidth: 40970,
      outputHeight: 30000,
      estimatedTiles: 54,
      canDowngradeTo2x: true,
    });

    expect(evaluateUpscaleSizeGuard(2049, 1024, 6)).toEqual({
      tier: "warn",
      sourceWidth: 2049,
      sourceHeight: 1024,
      outputWidth: 12294,
      outputHeight: 6144,
      estimatedTiles: 10,
      canDowngradeTo2x: true,
    });

    expect(evaluateUpscaleSizeGuard(-100, Number.NaN, 8)).toEqual({
      tier: "none",
      sourceWidth: 0,
      sourceHeight: 0,
      outputWidth: 0,
      outputHeight: 0,
      estimatedTiles: 0,
      canDowngradeTo2x: true,
    });
  });
});
