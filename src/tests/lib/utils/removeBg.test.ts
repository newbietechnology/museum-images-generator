import { describe, expect, it } from "vitest";
import { DEFAULT_APP_SETTINGS } from "$lib/types/settings";
import {
  buildRemoveBgJobOptions,
  createDefaultRemoveBgOptions,
  parseRemoveBgBatchResult,
  reconcileRemoveBgOptions,
} from "$lib/utils/removeBg";

describe("removeBg utils", () => {
  it("auto-switches JPEG to PNG when switching to transparent mode and clamps numeric ranges", () => {
    const solidJpeg = reconcileRemoveBgOptions(createDefaultRemoveBgOptions(), {
      background: { mode: "solid_color", color: { r: 255, g: 255, b: 255 } },
      output_format: "jpeg",
      quality: 140,
      edge_feather_px: 45,
    });
    expect(solidJpeg.output_format).toBe("jpeg");
    expect(solidJpeg.quality).toBe(100);
    expect(solidJpeg.edge_feather_px).toBe(20);

    const backToTransparent = reconcileRemoveBgOptions(solidJpeg, {
      background: { mode: "transparent" },
    });
    expect(backToTransparent.output_format).toBe("png");

    const blockedJpeg = reconcileRemoveBgOptions(backToTransparent, {
      output_format: "jpeg",
    });
    expect(blockedJpeg.output_format).toBe("png");
  });

  it("serializes Rust-compatible RemoveBgOptions payloads", () => {
    const opts = reconcileRemoveBgOptions(createDefaultRemoveBgOptions(), {
      background: { mode: "custom_image", path: "C:\\bg\\studio.jpg" },
      output_format: "webp",
      quality: 85,
      lossless: true,
      edge_feather_px: 4,
      edge_decontaminate: true,
      preserve_folder_structure: true,
    });

    const payload = buildRemoveBgJobOptions(
      opts,
      { ...DEFAULT_APP_SETTINGS.output, filename_suffix: "_nobg" },
      "isnet-general-use",
    );

    expect(payload).toEqual({
      model_id: "isnet-general-use",
      background: { mode: "custom_image", path: "C:\\bg\\studio.jpg" },
      output_format: "webp",
      quality: 85,
      lossless: true,
      edge_feather_px: 4,
      edge_decontaminate: true,
      preserve_folder_structure: true,
      conflict_policy: "auto_rename",
      suffix_pattern: "_nobg",
    });
  });

  it("parses valid RemoveBgBatchResult payloads and rejects malformed input", () => {
    expect(parseRemoveBgBatchResult(null)).toBeNull();
    expect(parseRemoveBgBatchResult({ processed_count: "bad" })).toBeNull();

    const parsed = parseRemoveBgBatchResult({
      processed_count: 1,
      skipped_count: 0,
      failed_count: 1,
      fallback_to_cpu: true,
      total_original_bytes: 2048,
      total_output_bytes: 1024,
      items: [
        {
          input_path: "C:\\img\\a.png",
          output_path: "C:\\out\\a.png",
          model_id: "birefnet-lite",
          active_provider: "cpu",
          fallback_to_cpu: true,
          source_format: "png",
          output_format: "png",
          width: 512,
          height: 512,
          original_size_bytes: 2048,
          output_size_bytes: 1024,
          skipped: false,
          warnings: ["direct_ml_fallback_to_cpu"],
        },
        {
          input_path: "C:\\img\\corrupt.png",
          model_id: "birefnet-lite",
          fallback_to_cpu: false,
          output_format: "png",
          width: 0,
          height: 0,
          original_size_bytes: 0,
          output_size_bytes: 0,
          skipped: false,
          error_code: "ErrDecodeFailed",
          error_message: "invalid image",
        },
      ],
    });

    expect(parsed).not.toBeNull();
    expect(parsed?.fallback_to_cpu).toBe(true);
    expect(parsed?.failed_count).toBe(1);
    expect(parsed?.items).toHaveLength(2);
    expect(parsed?.items[0].warnings).toEqual(["direct_ml_fallback_to_cpu"]);
    expect(parsed?.items[1].error_code).toBe("ErrDecodeFailed");
  });
});
