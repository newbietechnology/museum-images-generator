import { describe, expect, it } from "vitest";
import { DEFAULT_APP_SETTINGS } from "$lib/types/settings";
import type { JobProgressEvent } from "$lib/types/ipc";
import {
  UPSCALE_CONFIRM_DIM_PX,
  UPSCALE_SCALE_STEPS,
  UPSCALE_WARN_DIM_PX,
  buildUpscaleJobOptions,
  clampUpscaleQuality,
  createDefaultUpscaleOptions,
  estimateUpscaleTiles,
  evaluateUpscaleSizeGuard,
  exceedsUpscaleOutputCap,
  extractUpscaleTileProgress,
  maxOutputDimensionForFormat,
  parseUpscaleItemResult,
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

  it("enforces 16,384 px cap for PNG/JPEG and 16,383 px cap for WebP", () => {
    expect(maxOutputDimensionForFormat("png")).toBe(16_384);
    expect(maxOutputDimensionForFormat("jpeg")).toBe(16_384);
    expect(maxOutputDimensionForFormat("webp")).toBe(16_383);

    expect(exceedsUpscaleOutputCap(16_384, 8192, "png")).toBe(false);
    expect(exceedsUpscaleOutputCap(16_385, 8192, "png")).toBe(true);
    expect(exceedsUpscaleOutputCap(16_383, 8192, "webp")).toBe(false);
    expect(exceedsUpscaleOutputCap(16_384, 8192, "webp")).toBe(true);
  });

  it("serializes UpscaleOptions payload and clamps quality for Rust JobKind::Upscale", () => {
    expect(clampUpscaleQuality(150)).toBe(100);
    expect(clampUpscaleQuality(0)).toBe(1);
    expect(clampUpscaleQuality(Number.NaN)).toBe(90);

    const defaults = createDefaultUpscaleOptions();
    const payload = buildUpscaleJobOptions(
      { ...defaults, scale: 6, output_format: "webp", quality: 88, lossless: true },
      DEFAULT_APP_SETTINGS.output,
      "realesrgan-x4plus",
    );

    expect(payload).toEqual({
      scale: "6x",
      output_format: "webp",
      quality: 88,
      lossless: true,
      conflict_policy: DEFAULT_APP_SETTINGS.output.conflict_policy,
      model_id: "realesrgan-x4plus",
      suffix_pattern: DEFAULT_APP_SETTINGS.output.filename_suffix,
    });
  });

  it("parses UpscaleItemResult and extracts tile progress from job_upscale_tile events", () => {
    expect(parseUpscaleItemResult(null)).toBeNull();
    expect(parseUpscaleItemResult({ input_path: "a.png" })).toBeNull();

    const parsed = parseUpscaleItemResult({
      input_path: "C:\\in.png",
      output_path: "C:\\out.png",
      scale: "4x",
      has_alpha: true,
      model_id: "realesr-general-x4v3",
      model_profile: "general_x4v3",
      active_provider: "direct_ml",
      fallback_to_cpu: false,
      source_format: "png",
      output_format: "png",
      source_width: 512,
      source_height: 512,
      output_width: 2048,
      output_height: 2048,
      tile_count: 4,
      tile_size_used: 512,
      tile_pad_used: 24,
      original_size_bytes: 120_000,
      output_size_bytes: 480_000,
      skipped: false,
      warnings: ["tile_size_halved_on_vram_oom", "ignored_unknown_warning"],
    });

    expect(parsed?.output_width).toBe(2048);
    expect(parsed?.warnings).toEqual(["tile_size_halved_on_vram_oom"]);

    const job: JobProgressEvent = {
      job_id: "u1",
      kind: "upscale",
      status: "running",
      progress: 0.5,
      message_key: "job_upscale_tile",
      message_params: { tile: 8, total: 16, label: "Tile 8/16" },
      item_index: 8,
      item_total: 16,
    };
    expect(extractUpscaleTileProgress(job)).toEqual({ current: 8, total: 16 });
    expect(extractUpscaleTileProgress(undefined)).toBeNull();
  });
});
