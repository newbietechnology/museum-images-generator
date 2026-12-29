import { describe, expect, it, vi } from "vitest";
import {
  CURSOR_CENTER_DOT_MIN_PX,
  MASK_BRUSH_DEFAULT_PX,
  MASK_BRUSH_MAX_PX,
  MASK_BRUSH_MIN_PX,
  buildInpaintJobOptions,
  canRedoEraseHistory,
  canUndoEraseHistory,
  clampBrushSize,
  clearActiveMaskStrokes,
  computeFitTransform,
  createDefaultEraseOptions,
  createInitialEraseHistory,
  exportBinaryMaskFromStrokes,
  extensionsForEraseFormat,
  getActiveEraseSnapshot,
  getCursorRingSpec,
  parseEraseItemResult,
  pushInpaintPass,
  pushMaskStroke,
  redoEraseHistory,
  screenToImagePoint,
  stepBrushSize,
  undoEraseHistory,
} from "$lib/utils/maskEditor";
import type { EraseItemResult, MaskStroke } from "$lib/types/erase";

describe("maskEditor utils", () => {
  it("clamps brush sizes to [5, 200] and falls back for non-finite input", () => {
    expect(clampBrushSize(0)).toBe(MASK_BRUSH_MIN_PX);
    expect(clampBrushSize(4.4)).toBe(MASK_BRUSH_MIN_PX);
    expect(clampBrushSize(201)).toBe(MASK_BRUSH_MAX_PX);
    expect(clampBrushSize(42.6)).toBe(43);
    expect(clampBrushSize(Number.NaN)).toBe(MASK_BRUSH_DEFAULT_PX);
    expect(clampBrushSize(Number.POSITIVE_INFINITY)).toBe(MASK_BRUSH_DEFAULT_PX);
  });

  it("steps brush size adaptively across the 50px threshold and clamps bounds", () => {
    expect(stepBrushSize(5, "decrease")).toBe(5);
    expect(stepBrushSize(45, "increase")).toBe(50);
    expect(stepBrushSize(50, "increase")).toBe(60);
    expect(stepBrushSize(60, "decrease")).toBe(50);
    expect(stepBrushSize(50, "decrease")).toBe(45);
    expect(stepBrushSize(200, "increase")).toBe(200);
  });

  it("builds dual-stroke cursor ring specs for brush and eraser modes with scale and center dot threshold", () => {
    const smallBrush = getCursorRingSpec(10, 2, "brush");
    expect(smallBrush).toEqual({
      diameterPx: 20,
      innerStroke: "#ffffff",
      innerStrokeWidth: 1.5,
      outerStroke: "#09090b",
      outerStrokeWidth: 1,
      fill: "rgba(236, 72, 153, 0.18)",
      dash: [],
      showCenterDot: false,
    });
    expect(smallBrush.diameterPx).toBeLessThan(CURSOR_CENTER_DOT_MIN_PX);

    const thresholdBrush = getCursorRingSpec(24, 1, "brush");
    expect(thresholdBrush.diameterPx).toBe(24);
    expect(thresholdBrush.showCenterDot).toBe(true);

    const eraser = getCursorRingSpec(40, 1.5, "eraser");
    expect(eraser).toEqual({
      diameterPx: 60,
      innerStroke: "#ffffff",
      innerStrokeWidth: 1.5,
      outerStroke: "#09090b",
      outerStrokeWidth: 1,
      fill: "transparent",
      dash: [4, 3],
      showCenterDot: true,
    });

    const invalidScale = getCursorRingSpec(5, 0, "eraser");
    expect(invalidScale.diameterPx).toBe(5);

    const minDiameter = getCursorRingSpec(5, 0.2, "brush");
    expect(minDiameter.diameterPx).toBe(4);
  });

  it("computes centered viewport fit transform and maps zoomed/panned screen points to 1:1 image coords", () => {
    const fit = computeFitTransform(800, 600, 1600, 800, 20);
    // Available: 760 x 560 -> scale = min(760/1600, 560/800) = 0.475
    expect(fit.scale).toBeCloseTo(0.475, 4);
    expect(fit.x).toBeCloseTo(20, 4);
    expect(fit.y).toBeCloseTo(110, 4);

    // Zoomed 1.5x with pan offset (100, 50)
    const imgPt = screenToImagePoint(
      { x: 250, y: 200 },
      { scale: 1.5, x: 100, y: 50 },
    );
    expect(imgPt).toEqual({ x: 100, y: 100 });
  });

  it("tracks unified brush strokes and multi-pass inpaint results across undo/redo", () => {
    let history = createInitialEraseHistory("C:\\img\\vase.png", "asset://vase");
    expect(canUndoEraseHistory(history)).toBe(false);
    expect(canRedoEraseHistory(history)).toBe(false);
    expect(getActiveEraseSnapshot(history).passIndex).toBe(0);

    const strokeA: MaskStroke = {
      id: "s1",
      mode: "brush",
      size: 40,
      points: [10, 10, 50, 50],
    };
    history = pushMaskStroke(history, strokeA);
    expect(getActiveEraseSnapshot(history).strokes).toHaveLength(1);
    expect(canUndoEraseHistory(history)).toBe(true);

    const pass1Meta: EraseItemResult = {
      input_path: "C:\\img\\vase.png",
      output_path: "C:\\cache\\vase_pass1.png",
      model_id: "migan",
      model_profile: "mi_gan",
      active_provider: "direct_ml",
      fallback_to_cpu: false,
      source_format: "png",
      output_format: "png",
      width: 1000,
      height: 800,
      has_alpha: false,
      mask_coverage: 0.12,
      crop_rect: { x: 0, y: 0, width: 512, height: 512 },
      original_size_bytes: 100_000,
      output_size_bytes: 98_000,
      skipped: false,
      warnings: [],
    };
    history = pushInpaintPass(
      history,
      "C:\\cache\\vase_pass1.png",
      "asset://vase_pass1",
      pass1Meta,
    );
    expect(getActiveEraseSnapshot(history).passIndex).toBe(1);
    expect(getActiveEraseSnapshot(history).imagePath).toBe("C:\\cache\\vase_pass1.png");
    expect(getActiveEraseSnapshot(history).strokes).toHaveLength(0);

    // Undo reverts to Pass 0 with its painted stroke intact
    history = undoEraseHistory(history);
    expect(getActiveEraseSnapshot(history).passIndex).toBe(0);
    expect(getActiveEraseSnapshot(history).imagePath).toBe("C:\\img\\vase.png");
    expect(getActiveEraseSnapshot(history).strokes).toEqual([strokeA]);
    expect(canRedoEraseHistory(history)).toBe(true);

    // Redo restores Pass 1
    history = redoEraseHistory(history);
    expect(getActiveEraseSnapshot(history).passIndex).toBe(1);

    // Undo then paint a new stroke truncates redo branch
    history = undoEraseHistory(history);
    history = pushMaskStroke(history, {
      id: "s2",
      mode: "eraser",
      size: 20,
      points: [10, 10, 30, 30],
    });
    expect(canRedoEraseHistory(history)).toBe(false);
    expect(getActiveEraseSnapshot(history).strokes).toHaveLength(2);

    // Clearing mask pushes an empty-stroke snapshot on the current pass
    history = clearActiveMaskStrokes(history);
    expect(getActiveEraseSnapshot(history).strokes).toHaveLength(0);
    expect(canUndoEraseHistory(history)).toBe(true);
  });

  it("exports 1:1 source-resolution binary masks and detects all-erased empty masks", () => {
    const createMockCanvas = (alphaPattern: number[]) => () => {
      const ctx = {
        clearRect: vi.fn(),
        beginPath: vi.fn(),
        moveTo: vi.fn(),
        lineTo: vi.fn(),
        arc: vi.fn(),
        fill: vi.fn(),
        stroke: vi.fn(),
        lineCap: "round",
        lineJoin: "round",
        lineWidth: 1,
        strokeStyle: "#ffffff",
        fillStyle: "#ffffff",
        globalCompositeOperation: "source-over",
        getImageData: vi.fn(() => {
          const data = new Uint8ClampedArray(alphaPattern.length * 4);
          for (let i = 0; i < alphaPattern.length; i += 1) {
            data[i * 4 + 3] = alphaPattern[i];
          }
          return { data, width: 2, height: 2 } as unknown as ImageData;
        }),
      };
      return {
        width: 0,
        height: 0,
        getContext: vi.fn(() => ctx),
        toDataURL: vi.fn(() => "data:image/png;base64,AAAA"),
      } as unknown as HTMLCanvasElement;
    };

    const painted = exportBinaryMaskFromStrokes(
      [{ id: "s1", mode: "brush", size: 20, points: [0, 0, 1, 1] }],
      2,
      2,
      createMockCanvas([255, 255, 0, 0]),
    );
    expect(painted.width).toBe(2);
    expect(painted.height).toBe(2);
    expect(painted.erasedPixelCount).toBe(2);
    expect(painted.coverageRatio).toBeCloseTo(0.5, 4);
    expect(painted.isEmpty).toBe(false);
    expect(painted.dataUrl).toBe("data:image/png;base64,AAAA");

    // Brush then eraser leaving 0 alpha pixels -> isEmpty: true
    const erasedAll = exportBinaryMaskFromStrokes(
      [
        { id: "s1", mode: "brush", size: 20, points: [0, 0, 1, 1] },
        { id: "s2", mode: "eraser", size: 20, points: [0, 0, 1, 1] },
      ],
      2,
      2,
      createMockCanvas([0, 0, 0, 0]),
    );
    expect(erasedAll.isEmpty).toBe(true);
    expect(erasedAll.erasedPixelCount).toBe(0);
    expect(erasedAll.coverageRatio).toBe(0);
  });

  it("builds EraseJobOptions and parses EraseItemResult with warnings", () => {
    const defaults = createDefaultEraseOptions();
    expect(defaults.output_format).toBe("png");
    expect(extensionsForEraseFormat("jpeg")).toEqual(["jpg", "jpeg"]);

    const jobOpts = buildInpaintJobOptions(
      { ...defaults, model_id: "lama", output_format: "webp", quality: 85, lossless: false },
      "data:image/png;base64,BBBB",
    );
    expect(jobOpts).toEqual({
      model_id: "lama",
      output_format: "webp",
      quality: 85,
      lossless: false,
      mask_png_base64: "data:image/png;base64,BBBB",
    });

    const parsed = parseEraseItemResult({
      input_path: "C:\\in.png",
      output_path: "C:\\out.png",
      model_id: "migan",
      model_profile: "mi_gan",
      active_provider: "cpu",
      fallback_to_cpu: true,
      source_format: "png",
      output_format: "png",
      width: 800,
      height: 600,
      has_alpha: false,
      mask_coverage: 0.62,
      crop_rect: { x: 0, y: 0, width: 512, height: 512 },
      original_size_bytes: 50_000,
      output_size_bytes: 49_000,
      skipped: false,
      warnings: [
        { code: "cpu_fallback", reason: "dml error" },
        { code: "large_mask_for_mi_gan", coverage_ratio: 0.62 },
      ],
    });
    expect(parsed?.fallback_to_cpu).toBe(true);
    expect(parsed?.warnings).toHaveLength(2);
    expect(parseEraseItemResult(null)).toBeNull();
  });
});
