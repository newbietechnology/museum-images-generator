import { describe, expect, it } from "vitest";
import {
  THUMBNAIL_DEFAULT_COUNT,
  THUMBNAIL_DIMENSIONS,
  THUMBNAIL_MAX_COUNT,
  THUMBNAIL_MAX_EXPORT_BYTES,
  THUMBNAIL_MIN_COUNT,
} from "$lib/types/thumbnail";
import {
  clampThumbnailCount,
  evaluateEditSelectionActions,
  evaluateExportSizeStatus,
  getDefaultTemplateForRatio,
  getThumbnailDimensions,
  getThumbnailExportPixelRatio,
  getThumbnailTemplateById,
  getThumbnailTemplates,
  getThumbnailWizardStepIndex,
  isSupportedFaceFile,
  validateYoutubeUrl,
} from "$lib/utils/thumbnail";

describe("thumbnail utils", () => {
  describe("validateYoutubeUrl", () => {
    it("accepts standard watch, mobile, youtu.be, and shorts URLs", () => {
      expect(
        validateYoutubeUrl("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
      ).toEqual({
        valid: true,
        videoId: "dQw4w9WgXcQ",
        normalizedUrl: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        isShorts: false,
      });

      expect(
        validateYoutubeUrl("https://m.youtube.com/watch?v=dQw4w9WgXcQ&t=42s"),
      ).toEqual({
        valid: true,
        videoId: "dQw4w9WgXcQ",
        normalizedUrl: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        isShorts: false,
      });

      expect(
        validateYoutubeUrl("  https://youtu.be/dQw4w9WgXcQ?si=token123  "),
      ).toEqual({
        valid: true,
        videoId: "dQw4w9WgXcQ",
        normalizedUrl: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        isShorts: false,
      });

      expect(
        validateYoutubeUrl(
          "https://www.youtube.com/shorts/AbC_123-xyz?feature=share",
        ),
      ).toEqual({
        valid: true,
        videoId: "AbC_123-xyz",
        normalizedUrl: "https://www.youtube.com/shorts/AbC_123-xyz",
        isShorts: true,
      });
    });

    it("rejects empty, malformed, spoofed-host, and missing-ID URLs", () => {
      expect(validateYoutubeUrl("   ")).toEqual({
        valid: false,
        reason: "empty",
      });
      expect(validateYoutubeUrl("not a url")).toEqual({
        valid: false,
        reason: "invalid_url",
      });
      expect(validateYoutubeUrl("javascript:alert(1)")).toEqual({
        valid: false,
        reason: "invalid_url",
      });
      expect(
        validateYoutubeUrl("https://youtube.com.evil.com/watch?v=dQw4w9WgXcQ"),
      ).toEqual({
        valid: false,
        reason: "unsupported_host",
      });
      expect(validateYoutubeUrl("https://vimeo.com/123456789")).toEqual({
        valid: false,
        reason: "unsupported_host",
      });
      expect(validateYoutubeUrl("https://www.youtube.com/watch?v=short")).toEqual({
        valid: false,
        reason: "missing_video_id",
      });
      expect(validateYoutubeUrl("https://www.youtube.com/")).toEqual({
        valid: false,
        reason: "missing_video_id",
      });
    });
  });

  describe("isSupportedFaceFile", () => {
    it("accepts only JPEG, PNG, and WebP face photos (case-insensitive)", () => {
      expect(isSupportedFaceFile("C:\\Users\\creator\\portrait.jpg")).toBe(true);
      expect(isSupportedFaceFile("portrait.JPEG")).toBe(true);
      expect(isSupportedFaceFile("/tmp/face_photo.png")).toBe(true);
      expect(isSupportedFaceFile("face.WebP")).toBe(true);
    });

    it("rejects legacy prototype non-image or animated extensions", () => {
      expect(isSupportedFaceFile("clip.mp4")).toBe(false);
      expect(isSupportedFaceFile("deck.pdf")).toBe(false);
      expect(isSupportedFaceFile("mockup.psd")).toBe(false);
      expect(isSupportedFaceFile("reaction.gif")).toBe(false);
      expect(isSupportedFaceFile("vector.svg")).toBe(false);
      expect(isSupportedFaceFile("README")).toBe(false);
      expect(isSupportedFaceFile("")).toBe(false);
    });
  });

  describe("clampThumbnailCount", () => {
    it("clamps output count strictly to integer 1..10 with default 5", () => {
      expect(THUMBNAIL_MIN_COUNT).toBe(1);
      expect(THUMBNAIL_MAX_COUNT).toBe(10);
      expect(THUMBNAIL_DEFAULT_COUNT).toBe(5);

      expect(clampThumbnailCount(0)).toBe(1);
      expect(clampThumbnailCount(-3)).toBe(1);
      expect(clampThumbnailCount(11)).toBe(10);
      expect(clampThumbnailCount(99)).toBe(10);
      expect(clampThumbnailCount(4.6)).toBe(5);
      expect(clampThumbnailCount(2.2)).toBe(2);
      expect(clampThumbnailCount(Number.NaN)).toBe(5);
      expect(clampThumbnailCount(Number.POSITIVE_INFINITY)).toBe(5);
    });
  });

  describe("composer dimensions, templates & DPI export ratio", () => {
    it("returns canonical 1280x720 (16:9) and 720x1280 (9:16) dimensions", () => {
      expect(THUMBNAIL_DIMENSIONS["16:9"]).toEqual({ width: 1280, height: 720 });
      expect(THUMBNAIL_DIMENSIONS["9:16"]).toEqual({ width: 720, height: 1280 });
      expect(getThumbnailDimensions("16:9")).toEqual({ width: 1280, height: 720 });
      expect(getThumbnailDimensions("9:16")).toEqual({ width: 720, height: 1280 });
    });

    it("provides valid 16:9 and 9:16 composer templates with bounded safe zones", () => {
      const all = getThumbnailTemplates();
      const landscape = getThumbnailTemplates("16:9");
      const shorts = getThumbnailTemplates("9:16");

      expect(all.length).toBeGreaterThanOrEqual(4);
      expect(landscape.map((t) => t.id)).toEqual([
        "classic_hook",
        "face_reaction",
        "minimal_bold",
      ]);
      expect(shorts.map((t) => t.id)).toEqual(["shorts_spotlight"]);
      expect(getDefaultTemplateForRatio("16:9").id).toBe("classic_hook");
      expect(getDefaultTemplateForRatio("9:16").id).toBe("shorts_spotlight");

      const shortsTemplate = getThumbnailTemplateById("shorts_spotlight");
      expect(shortsTemplate.safeMarginPct.bottom).toBeGreaterThanOrEqual(18);
      expect(shortsTemplate.safeMarginPct.right).toBeGreaterThanOrEqual(12);

      for (const template of all) {
        for (const rect of [template.headlineRect, template.faceRect]) {
          expect(rect.x).toBeGreaterThanOrEqual(0);
          expect(rect.y).toBeGreaterThanOrEqual(0);
          expect(rect.width).toBeGreaterThan(0);
          expect(rect.height).toBeGreaterThan(0);
          expect(rect.x + rect.width).toBeLessThanOrEqual(1);
          expect(rect.y + rect.height).toBeLessThanOrEqual(1);
        }
      }
    });

    it("computes exact DPI-independent export pixelRatio and guards invalid widths", () => {
      expect(getThumbnailExportPixelRatio("16:9", 640)).toBe(2);
      expect(getThumbnailExportPixelRatio("9:16", 360)).toBe(2);
      expect(getThumbnailExportPixelRatio("16:9", 853)).toBeCloseTo(
        1280 / 853,
        6,
      );
      expect(getThumbnailExportPixelRatio("16:9", 0)).toBe(1);
      expect(getThumbnailExportPixelRatio("9:16", -120)).toBe(1);
      expect(getThumbnailExportPixelRatio("16:9", Number.NaN)).toBe(1);
    });
  });

  describe("evaluateExportSizeStatus", () => {
    it("classifies < 1.8 MB ok, 1.8..2 MB near_limit, and >= 2 MB over_limit", () => {
      expect(THUMBNAIL_MAX_EXPORT_BYTES).toBe(2 * 1024 * 1024);

      expect(evaluateExportSizeStatus(1_000_000)).toMatchObject({
        bytes: 1_000_000,
        status: "ok",
        requiresJpegOptimization: false,
      });

      expect(evaluateExportSizeStatus(1_950_000)).toMatchObject({
        bytes: 1_950_000,
        status: "near_limit",
        requiresJpegOptimization: false,
      });

      expect(evaluateExportSizeStatus(THUMBNAIL_MAX_EXPORT_BYTES)).toMatchObject({
        bytes: THUMBNAIL_MAX_EXPORT_BYTES,
        status: "over_limit",
        requiresJpegOptimization: true,
      });

      expect(evaluateExportSizeStatus(2_500_000)).toMatchObject({
        bytes: 2_500_000,
        status: "over_limit",
        requiresJpegOptimization: true,
      });

      expect(evaluateExportSizeStatus(-10)).toMatchObject({
        bytes: 0,
        status: "ok",
        requiresJpegOptimization: false,
      });
    });
  });

  describe("evaluateEditSelectionActions", () => {
    it("disables Delete Object on empty mask while keeping Remove BG enabled", () => {
      expect(
        evaluateEditSelectionActions({
          maskCoverage: 0,
          hasInpaintModel: true,
          hasRemoveBgModel: true,
        }),
      ).toEqual({
        canDeleteObject: false,
        deleteDisabledReason: "empty_mask",
        canRemoveBg: true,
        removeBgDisabledReason: null,
      });
    });

    it("disables only the affected action when an ONNX model is missing", () => {
      expect(
        evaluateEditSelectionActions({
          maskCoverage: 0.2,
          hasInpaintModel: false,
          hasRemoveBgModel: true,
        }),
      ).toEqual({
        canDeleteObject: false,
        deleteDisabledReason: "model_missing",
        canRemoveBg: true,
        removeBgDisabledReason: null,
      });

      expect(
        evaluateEditSelectionActions({
          maskCoverage: 0.2,
          hasInpaintModel: true,
          hasRemoveBgModel: false,
        }),
      ).toEqual({
        canDeleteObject: true,
        deleteDisabledReason: null,
        canRemoveBg: false,
        removeBgDisabledReason: "model_missing",
      });
    });

    it("disables both actions while busy and enables both when ready", () => {
      expect(
        evaluateEditSelectionActions({
          maskCoverage: 0.25,
          hasInpaintModel: true,
          hasRemoveBgModel: true,
          busy: true,
        }),
      ).toEqual({
        canDeleteObject: false,
        deleteDisabledReason: "busy",
        canRemoveBg: false,
        removeBgDisabledReason: "busy",
      });

      expect(
        evaluateEditSelectionActions({
          maskCoverage: 0.15,
          hasInpaintModel: true,
          hasRemoveBgModel: true,
          busy: false,
        }),
      ).toEqual({
        canDeleteObject: true,
        deleteDisabledReason: null,
        canRemoveBg: true,
        removeBgDisabledReason: null,
      });
    });
  });

  describe("getThumbnailWizardStepIndex", () => {
    it("maps wizard steps to 0-based order", () => {
      expect(getThumbnailWizardStepIndex("url")).toBe(0);
      expect(getThumbnailWizardStepIndex("face")).toBe(1);
      expect(getThumbnailWizardStepIndex("instructions")).toBe(2);
      expect(getThumbnailWizardStepIndex("analyzing")).toBe(3);
    });
  });
});
