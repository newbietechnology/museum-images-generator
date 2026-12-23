import { describe, expect, it } from "vitest";
import {
  BALANCED_DEFAULT_QUALITY,
  MAX_COMPRESSION_DEFAULT_QUALITY,
  MAX_COMPRESS_QUALITY,
} from "$lib/types/compress";
import {
  applyCompressPreset,
  buildCompressJobOptions,
  clampCompressQuality,
  createDefaultCompressOptions,
  formatPercentDelta,
  formatSavedPercentNumber,
  parseCompressBatchResult,
} from "$lib/utils/compress";

describe("compress utils", () => {
  it("applies preset defaults cleanly", () => {
    const base = createDefaultCompressOptions();

    const max = applyCompressPreset(base, "max_compression");
    expect(max.preset).toBe("max_compression");
    expect(max.quality).toBe(MAX_COMPRESSION_DEFAULT_QUALITY);
    expect(max.lossless).toBe(false);

    const lossless = applyCompressPreset(max, "lossless");
    expect(lossless.preset).toBe("lossless");
    expect(lossless.quality).toBe(MAX_COMPRESS_QUALITY);
    expect(lossless.lossless).toBe(true);

    const balanced = applyCompressPreset(lossless, "balanced");
    expect(balanced.preset).toBe("balanced");
    expect(balanced.quality).toBe(BALANCED_DEFAULT_QUALITY);
    expect(balanced.lossless).toBe(false);
  });

  it("clamps quality to valid [1..100] bounds", () => {
    expect(clampCompressQuality(0)).toBe(1);
    expect(clampCompressQuality(150)).toBe(100);
    expect(clampCompressQuality(74.6)).toBe(75);
    expect(clampCompressQuality(Number.NaN)).toBe(BALANCED_DEFAULT_QUALITY);
  });

  it("builds Rust-compatible same-format JobPayload.options without removed fields", () => {
    const options = {
      ...createDefaultCompressOptions(),
      quality: 72,
      strip_metadata: true,
    };

    const payload = buildCompressJobOptions(options);
    expect(payload).toEqual({
      preset: "balanced",
      quality: 72,
      lossless: false,
      strip_metadata: true,
      max_dimension: null,
      suffix_pattern: null,
      conflict_policy: null,
    });
    expect("format" in payload).toBe(false);
    expect("alpha_fill_color" in payload).toBe(false);
    expect("keep_original_if_smaller" in payload).toBe(false);
  });

  it("formats signed percent deltas and unsigned saved numbers", () => {
    expect(formatPercentDelta(72.44)).toBe("-72.4%");
    expect(formatPercentDelta(50.0)).toBe("-50%");
    expect(formatPercentDelta(-8.3)).toBe("+8.3%");
    expect(formatPercentDelta(0)).toBe("0%");

    expect(formatSavedPercentNumber(91.0)).toBe("91");
    expect(formatSavedPercentNumber(42.55)).toBe("42.6");
    expect(formatSavedPercentNumber(-5)).toBe("0");
  });

  it("parses valid CompressBatchResult payloads and rejects malformed ones", () => {
    expect(parseCompressBatchResult(null)).toBeNull();
    expect(parseCompressBatchResult({ items: "not-an-array" })).toBeNull();

    const parsed = parseCompressBatchResult({
      processed_count: 1,
      skipped_count: 0,
      total_original_bytes: 1_000_000,
      total_compressed_bytes: 250_000,
      total_bytes_saved: 750_000,
      total_percent_saved: 75.0,
      items: [
        {
          input_path: "C:\\img\\photo.jpg",
          output_path: "C:\\img\\photo_compressed.jpg",
          format: "jpeg",
          width: 1920,
          height: 1080,
          original_size_bytes: 1_000_000,
          compressed_size_bytes: 250_000,
          bytes_saved: 750_000,
          percent_saved: 75.0,
          kept_original: false,
          skipped: false,
          warnings: [],
        },
      ],
    });

    expect(parsed).not.toBeNull();
    expect(parsed?.processed_count).toBe(1);
    expect(parsed?.total_percent_saved).toBe(75);
    expect(parsed?.items).toHaveLength(1);
    expect(parsed?.items[0].format).toBe("jpeg");
  });
});

