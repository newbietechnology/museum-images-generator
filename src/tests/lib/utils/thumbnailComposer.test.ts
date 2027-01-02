import { describe, expect, it } from "vitest";
import type { MaskStroke } from "$lib/types/erase";
import type { ThumbnailResultItem } from "$lib/types/thumbnail";
import {
  buildThumbnailAiEditPayload,
  getThumbnailExportPixelRatio,
  parseThumbnailAiEditResult,
  parseThumbnailJobResult,
} from "$lib/utils/thumbnail";
import {
  THUMBNAIL_HISTORY_LIMIT,
  applyTemplateToSnapshot,
  canRedoComposer,
  canUndoComposer,
  computeCoverCropRect,
  createComposerHistory,
  createInitialComposerSnapshot,
  estimateDataUrlBytes,
  getActiveComposerSnapshot,
  mapLogicalStrokesToSourceImage,
  pushComposerSnapshot,
  redoComposerHistory,
  stripDataUrlPrefix,
  undoComposerHistory,
} from "$lib/utils/thumbnailComposer";

const SAMPLE_ITEM: ThumbnailResultItem = {
  id: "thumb-1",
  index: 0,
  title: "SECRET MUSEUM LAB",
  output_path: "C:\\cache\\variant_01.jpg",
  preview_src: "asset://localhost/C:/cache/variant_01.jpg",
  background_path: "C:\\cache\\variant_01_bg.jpg",
  background_preview_src: "asset://localhost/C:/cache/variant_01_bg.jpg",
  face_layer_path: "C:\\cache\\variant_01_face.png",
  face_layer_preview_src: "asset://localhost/C:/cache/variant_01_face.png",
  width: 1280,
  height: 720,
  size_bytes: 340_000,
  aspect_ratio: "16:9",
  template_id: "classic_hook",
  blueprint: {
    frame_index: 0,
    headline: "SECRET MUSEUM LAB",
    template_id: "bold_left",
    face_placement: "right",
    color_grade: "vibrant",
    accent_hex: "#FACC15",
  },
};

describe("thumbnailComposer pure helpers", () => {
  it("computes exact cover-crop rects for 16:9 -> 16:9 and 16:9 -> 9:16", () => {
    const identity = computeCoverCropRect(1280, 720, 1280, 720);
    expect(identity).toEqual({ x: 0, y: 0, width: 1280, height: 720, scale: 1 });

    // 1280x720 cover-fitted inside 720x1280 scales by 1280/720 = 1.7778
    const portrait = computeCoverCropRect(1280, 720, 720, 1280);
    expect(portrait.scale).toBeCloseTo(1280 / 720, 4);
    expect(portrait.height).toBeCloseTo(1280, 2);
    expect(portrait.width).toBeCloseTo(1280 * (1280 / 720), 2);
    expect(portrait.x).toBeLessThan(0);
    expect(portrait.y).toBeCloseTo(0, 4);
  });

  it("inverse-maps 9:16 logical strokes to 1:1 1280x720 source image coordinates (Review Focus #1)", () => {
    const centerStroke: MaskStroke = {
      id: "s1",
      mode: "brush",
      size: 64,
      points: [360, 640, 360, 720],
    };

    const mapped = mapLogicalStrokesToSourceImage(
      [centerStroke],
      1280,
      720,
      720,
      1280,
    );

    expect(mapped).toHaveLength(1);
    // Center of 720x1280 maps to exact center of 1280x720 source image (640, 360)
    expect(mapped[0].points[0]).toBeCloseTo(640, 2);
    expect(mapped[0].points[1]).toBeCloseTo(360, 2);
    expect(mapped[0].points[2]).toBeCloseTo(640, 2);
    expect(mapped[0].points[3]).toBeCloseTo(405, 2);
    expect(mapped[0].size).toBeCloseTo(64 / (1280 / 720), 2);
  });

  it("initializes layered snapshot from blueprint and reflows 16:9 -> 9:16 Shorts safe margins", () => {
    const initial = createInitialComposerSnapshot(SAMPLE_ITEM, null);
    expect(initial.backgroundPath).toBe("C:\\cache\\variant_01_bg.jpg");
    expect(initial.faceLayer?.visible).toBe(true);
    expect(initial.headline.text).toBe("SECRET MUSEUM LAB");
    expect(initial.colorAdjustments.grade).toBe("vibrant");

    const shorts = applyTemplateToSnapshot(initial, "9:16", "shorts_spotlight");
    expect(shorts.aspectRatio).toBe("9:16");
    expect(shorts.templateId).toBe("shorts_spotlight");
    // Shorts safe margins: right >= 14% of 720 (100.8px), bottom >= 20% of 1280 (256px)
    expect(shorts.headline.x + shorts.headline.width).toBeLessThanOrEqual(
      720 * 0.86 + 1,
    );
    expect(shorts.headline.y).toBeLessThan(1280 * 0.8);
  });

  it("manages immutable undo/redo history with branch truncation and cap", () => {
    const initial = createInitialComposerSnapshot(SAMPLE_ITEM, null);
    let history = createComposerHistory(initial);
    expect(canUndoComposer(history)).toBe(false);
    expect(canRedoComposer(history)).toBe(false);

    const s1 = { ...initial, headline: { ...initial.headline, text: "EDIT 1" } };
    const s2 = { ...initial, headline: { ...initial.headline, text: "EDIT 2" } };
    history = pushComposerSnapshot(history, s1);
    history = pushComposerSnapshot(history, s2);
    expect(canUndoComposer(history)).toBe(true);
    expect(getActiveComposerSnapshot(history).headline.text).toBe("EDIT 2");

    history = undoComposerHistory(history);
    expect(getActiveComposerSnapshot(history).headline.text).toBe("EDIT 1");
    expect(canRedoComposer(history)).toBe(true);

    history = redoComposerHistory(history);
    expect(getActiveComposerSnapshot(history).headline.text).toBe("EDIT 2");

    // Branch truncation after undo
    history = undoComposerHistory(history);
    const sBranch = { ...initial, headline: { ...initial.headline, text: "BRANCH" } };
    history = pushComposerSnapshot(history, sBranch);
    expect(canRedoComposer(history)).toBe(false);
    expect(getActiveComposerSnapshot(history).headline.text).toBe("BRANCH");

    // Cap enforcement
    for (let i = 0; i < THUMBNAIL_HISTORY_LIMIT + 10; i += 1) {
      history = pushComposerSnapshot(history, {
        ...initial,
        headline: { ...initial.headline, text: `STEP ${i}` },
      });
    }
    expect(history.entries.length).toBeLessThanOrEqual(THUMBNAIL_HISTORY_LIMIT);
  });

  it("estimates Base64 data URL bytes and strips prefixes accurately", () => {
    const raw = "data:image/png;base64,SGVsbG8="; // "Hello" = 5 bytes
    expect(stripDataUrlPrefix(raw)).toBe("SGVsbG8=");
    expect(estimateDataUrlBytes(raw)).toBe(5);
    expect(estimateDataUrlBytes("")).toBe(0);
  });

  it("maintains exact 1280x720 / 720x1280 export pixelRatio across 100%/125%/150% DPI widths (Review Focus #2)", () => {
    for (const width of [640, 800, 960]) {
      const ratio16 = getThumbnailExportPixelRatio("16:9", width);
      expect(Math.round(width * ratio16)).toBe(1280);
      const ratio9 = getThumbnailExportPixelRatio("9:16", width);
      expect(Math.round(width * ratio9)).toBe(720);
    }
  });

  it("parses blueprint/layered fields and builds/parses Edit With AI payloads", () => {
    const parsedJob = parseThumbnailJobResult({
      session_id: "sess-abc",
      items: [
        {
          id: "thumb-1",
          index: 0,
          title: "HOOK",
          output_path: "C:\\out\\v1.jpg",
          background_path: "C:\\out\\v1_bg.jpg",
          face_layer_path: "C:\\out\\v1_face.png",
          width: 1280,
          height: 720,
          size_bytes: 200_000,
          aspect_ratio: "16:9",
          template_id: "classic_hook",
          blueprint: SAMPLE_ITEM.blueprint,
        },
      ],
      used_vlm_fallback: false,
      warnings: [],
    });

    expect(parsedJob?.session_id).toBe("sess-abc");
    expect(parsedJob?.items[0].background_path).toBe("C:\\out\\v1_bg.jpg");
    expect(parsedJob?.items[0].face_layer_path).toBe("C:\\out\\v1_face.png");
    expect(parsedJob?.items[0].blueprint?.headline).toBe("SECRET MUSEUM LAB");

    const aiPayload = buildThumbnailAiEditPayload({
      sessionId: "sess-abc",
      blueprint: SAMPLE_ITEM.blueprint!,
      previewPath: "C:\\out\\v1.jpg",
      sourceFramePath: "C:\\out\\v1_bg.jpg",
      instruction: "Add glowing artifact in selected area",
      aspectRatio: "9:16",
      language: "id",
      hasCustomFace: true,
      maskPngBase64: "data:image/png;base64,iVBORw0KGgo=",
      maskBounds: { x: 100, y: 120, width: 220, height: 180 },
      generativeMode: true,
    });
    expect(aiPayload.inputs).toEqual(["C:\\out\\v1.jpg"]);
    expect(aiPayload.options?.mode).toBe("ai_edit");
    expect(aiPayload.options?.aspect_ratio).toBe("9:16");
    expect(aiPayload.options?.mask_png_base64).toBe(
      "data:image/png;base64,iVBORw0KGgo=",
    );
    expect(aiPayload.options?.mask_bounds).toEqual({
      x: 100,
      y: 120,
      width: 220,
      height: 180,
    });
    expect(aiPayload.options?.generative_mode).toBe(true);

    const parsedEdit = parseThumbnailAiEditResult({
      blueprint: {
        ...SAMPLE_ITEM.blueprint,
        headline: "RAHASIA MUSEUM!",
      },
      output_path: "C:\\out\\ai_edit_1.jpg",
      width: 720,
      height: 1280,
      size_bytes: 180_000,
      model_id: "flux2-klein-4b",
      used_cpu_fallback: false,
      used_generative_mode: true,
    });
    expect(parsedEdit?.blueprint.headline).toBe("RAHASIA MUSEUM!");
    expect(parsedEdit?.output_path).toBe("C:\\out\\ai_edit_1.jpg");
    expect(parsedEdit?.used_generative_mode).toBe(true);
  });

  it("inverse-maps rectangular area selection strokes and reflows Split Comparison / Reaction Focus safely", () => {
    const rectStroke: MaskStroke = {
      id: "r1",
      mode: "brush",
      size: 1,
      shape: "rect",
      points: [180, 320, 360, 400],
    };
    const mapped = mapLogicalStrokesToSourceImage(
      [rectStroke],
      1280,
      720,
      720,
      1280,
    );
    expect(mapped[0].shape).toBe("rect");
    expect(mapped[0].points[2]).toBeCloseTo(360 / (1280 / 720), 2);
    expect(mapped[0].points[3]).toBeCloseTo(400 / (1280 / 720), 2);

    const initial = createInitialComposerSnapshot(SAMPLE_ITEM, null);
    const split = applyTemplateToSnapshot(initial, "16:9", "split_comparison");
    expect(split.templateId).toBe("split_comparison");
    expect(split.headline.align).toBe("center");
    expect(split.headline.pillBg).toBe("#FACC15");

    const focus = applyTemplateToSnapshot(initial, "16:9", "reaction_focus");
    expect(focus.templateId).toBe("reaction_focus");
    expect(focus.headline.y + 80).toBeLessThan(720 * 0.82);

    const leftFocus = computeCoverCropRect(1920, 720, 1280, 720, 0.2, 0.5);
    const rightFocus = computeCoverCropRect(1920, 720, 1280, 720, 0.8, 0.5);
    expect(leftFocus.x).toBeGreaterThan(rightFocus.x);
  });
});
