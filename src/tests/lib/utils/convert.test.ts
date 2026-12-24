import { describe, expect, it } from "vitest";
import {
  ALLOWED_ICO_SIZES,
  CONVERT_FORMATS,
  DEFAULT_CONVERT_QUALITY,
  DEFAULT_ICO_SIZES,
} from "$lib/types/convert";
import {
  buildConvertJobOptions,
  clampConvertQuality,
  convertFormatSupportsAlpha,
  convertFormatSupportsLossless,
  convertFormatSupportsQuality,
  convertFormatSupportsStripMetadata,
  createDefaultConvertOptions,
  extensionsForConvertFormat,
  formatConvertFormatLabel,
  hexToRgb,
  isConvertFormat,
  normalizeIcoSizes,
  parseConvertBatchResult,
  rgbToHex,
  toggleIcoSize,
} from "$lib/utils/convert";

describe("convert utils", () => {
  it("exposes all 8 supported convert formats with expected capability matrices", () => {
    expect(CONVERT_FORMATS).toEqual([
      "png",
      "jpeg",
      "webp",
      "avif",
      "bmp",
      "tiff",
      "ico",
      "gif",
    ]);

    for (const fmt of CONVERT_FORMATS) {
      expect(isConvertFormat(fmt)).toBe(true);
    }
    expect(isConvertFormat("heic")).toBe(false);
    expect(isConvertFormat(null)).toBe(false);

    expect(convertFormatSupportsQuality("jpeg")).toBe(true);
    expect(convertFormatSupportsQuality("webp")).toBe(true);
    expect(convertFormatSupportsQuality("avif")).toBe(true);
    expect(convertFormatSupportsQuality("png")).toBe(false);
    expect(convertFormatSupportsQuality("ico")).toBe(false);

    expect(convertFormatSupportsAlpha("jpeg")).toBe(false);
    expect(convertFormatSupportsAlpha("bmp")).toBe(false);
    expect(convertFormatSupportsAlpha("png")).toBe(true);
    expect(convertFormatSupportsAlpha("webp")).toBe(true);
    expect(convertFormatSupportsAlpha("ico")).toBe(true);

    expect(convertFormatSupportsLossless("webp")).toBe(true);
    expect(convertFormatSupportsLossless("png")).toBe(false);

    expect(convertFormatSupportsStripMetadata("jpeg")).toBe(true);
    expect(convertFormatSupportsStripMetadata("png")).toBe(true);
    expect(convertFormatSupportsStripMetadata("webp")).toBe(false);

    expect(extensionsForConvertFormat("jpeg")).toEqual(["jpg", "jpeg"]);
    expect(extensionsForConvertFormat("tiff")).toEqual(["tif", "tiff"]);
    expect(extensionsForConvertFormat("ico")).toEqual(["ico"]);
    expect(extensionsForConvertFormat("png")).toEqual(["png"]);
  });

  it("creates default convert options matching Rust ConvertOptions::default()", () => {
    const defaults = createDefaultConvertOptions();
    expect(defaults).toEqual({
      format: "png",
      quality: DEFAULT_CONVERT_QUALITY,
      lossless: false,
      strip_metadata: false,
      ico_sizes: [...DEFAULT_ICO_SIZES],
    });
  });

  it("clamps quality to valid [1..100] bounds", () => {
    expect(clampConvertQuality(0)).toBe(1);
    expect(clampConvertQuality(120)).toBe(100);
    expect(clampConvertQuality(84.6)).toBe(85);
    expect(clampConvertQuality(Number.NaN)).toBe(DEFAULT_CONVERT_QUALITY);
  });

  it("normalizes and toggles .ico sizes while enforcing >= 1 selected valid dimension", () => {
    expect(ALLOWED_ICO_SIZES).toEqual([16, 32, 48, 64, 128, 256]);
    expect(normalizeIcoSizes([256, 16, 16, 999, 48])).toEqual([16, 48, 256]);
    expect(normalizeIcoSizes([])).toEqual([...DEFAULT_ICO_SIZES]);

    const added64 = toggleIcoSize([16, 32], 64);
    expect(added64).toEqual([16, 32, 64]);

    const removed32 = toggleIcoSize(added64, 32);
    expect(removed32).toEqual([16, 64]);

    const removed64 = toggleIcoSize(removed32, 64);
    expect(removed64).toEqual([16]);

    // Last remaining size cannot be unchecked
    expect(toggleIcoSize([16], 16)).toEqual([16]);
  });

  it("builds Rust-compatible JobPayload.options with default white alpha fill and output settings", () => {
    const fill = hexToRgb("#F0E8D8");
    expect(fill).toEqual({ r: 240, g: 232, b: 216 });
    expect(rgbToHex(fill!)).toBe("#f0e8d8");
    expect(formatConvertFormatLabel("webp")).toBe("WebP");

    const payload = buildConvertJobOptions(
      {
        ...createDefaultConvertOptions(),
        format: "jpeg",
        quality: 90,
        strip_metadata: true,
        ico_sizes: [256, 32, 16],
      },
      {
        filename_suffix: "_converted",
        conflict_policy: "auto_rename",
      },
    );

    expect(payload).toEqual({
      format: "jpeg",
      quality: 90,
      lossless: false,
      strip_metadata: true,
      alpha_fill_color: { r: 255, g: 255, b: 255 },
      ico_sizes: [16, 32, 256],
      preserve_folder_structure: false,
      suffix_pattern: "_converted",
      conflict_policy: "auto_rename",
    });
  });

  it("parses valid ConvertBatchResult payloads and rejects malformed ones", () => {
    expect(parseConvertBatchResult(null)).toBeNull();
    expect(parseConvertBatchResult({ items: "bad" })).toBeNull();

    const parsed = parseConvertBatchResult({
      processed_count: 1,
      skipped_count: 0,
      total_original_bytes: 512_000,
      total_output_bytes: 128_000,
      items: [
        {
          input_path: "C:\\img\\logo.png",
          output_path: "C:\\img\\logo_processed.ico",
          source_format: "png",
          target_format: "ico",
          width: 256,
          height: 256,
          original_size_bytes: 512_000,
          output_size_bytes: 128_000,
          ico_sizes: [16, 32, 48, 256],
          skipped: false,
          warnings: ["animated_gif_first_frame_only"],
        },
      ],
    });

    expect(parsed).not.toBeNull();
    expect(parsed?.processed_count).toBe(1);
    expect(parsed?.total_output_bytes).toBe(128_000);
    expect(parsed?.items).toHaveLength(1);
    expect(parsed?.items[0]?.target_format).toBe("ico");
    expect(parsed?.items[0]?.ico_sizes).toEqual([16, 32, 48, 256]);
    expect(parsed?.items[0]?.warnings).toEqual([
      "animated_gif_first_frame_only",
    ]);
  });
});
