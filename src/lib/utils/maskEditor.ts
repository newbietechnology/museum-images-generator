import {
  DEFAULT_ERASE_QUALITY,
  MAX_ERASE_QUALITY,
  MIN_ERASE_QUALITY,
  type CursorRingSpec,
  type EraseHistoryState,
  type EraseItemResult,
  type EraseOptions,
  type EraseOutputFormat,
  type ErasePassSnapshot,
  type EraseWarning,
  type InpaintModelProfile,
  type MaskExportResult,
  type MaskRect,
  type MaskStroke,
  type MaskToolMode,
  type Point2D,
  type StageTransform,
} from "$lib/types/erase";
import type { ExecutionProvider } from "$lib/types/settings";

export const MASK_BRUSH_MIN_PX = 5;
export const MASK_BRUSH_MAX_PX = 200;
export const MASK_BRUSH_DEFAULT_PX = 40;
export const MASK_BRUSH_STEP_THRESHOLD_PX = 50;
export const MASK_BRUSH_SMALL_STEP_PX = 5;
export const MASK_BRUSH_LARGE_STEP_PX = 10;
export const MASK_OVERLAY_OPACITY = 0.5;
export const MASK_OVERLAY_COLOR = "#ec4899";
export const CURSOR_CENTER_DOT_MIN_PX = 24;
export const MASK_BINARY_ALPHA_THRESHOLD = 128;

export const ERASE_OUTPUT_FORMAT_LABELS: Record<EraseOutputFormat, string> = {
  png: "PNG",
  webp: "WebP",
  jpeg: "JPEG",
};

/** Clamp brush size to `[5, 200]`, falling back to default for non-finite values. */
export function clampBrushSize(size: number): number {
  if (!Number.isFinite(size)) {
    return MASK_BRUSH_DEFAULT_PX;
  }
  return Math.min(
    MASK_BRUSH_MAX_PX,
    Math.max(MASK_BRUSH_MIN_PX, Math.round(size)),
  );
}

/** Step brush size by 5px below/at 50px and 10px above 50px, clamped to `[5, 200]`. */
export function stepBrushSize(
  current: number,
  direction: "increase" | "decrease",
): number {
  const clamped = clampBrushSize(current);
  const delta =
    direction === "increase"
      ? clamped < MASK_BRUSH_STEP_THRESHOLD_PX
        ? MASK_BRUSH_SMALL_STEP_PX
        : MASK_BRUSH_LARGE_STEP_PX
      : clamped <= MASK_BRUSH_STEP_THRESHOLD_PX
        ? -MASK_BRUSH_SMALL_STEP_PX
        : -MASK_BRUSH_LARGE_STEP_PX;

  return clampBrushSize(clamped + delta);
}

/** Compute dual-stroke high-contrast cursor ring specs scaled to the canvas viewport. */
export function getCursorRingSpec(
  brushSize: number,
  stageScale: number,
  mode: MaskToolMode,
): CursorRingSpec {
  const safeScale =
    Number.isFinite(stageScale) && stageScale > 0 ? stageScale : 1;
  const diameterPx = Math.max(
    4,
    Math.round(clampBrushSize(brushSize) * safeScale),
  );

  return {
    diameterPx,
    innerStroke: "#ffffff",
    innerStrokeWidth: 1.5,
    outerStroke: "#09090b",
    outerStrokeWidth: 1,
    fill: mode === "brush" ? "rgba(236, 72, 153, 0.18)" : "transparent",
    dash: mode === "brush" ? [] : [4, 3],
    showCenterDot: diameterPx >= CURSOR_CENTER_DOT_MIN_PX,
  };
}

/** Compute centered fit scale and offset for an image inside a stage viewport. */
export function computeFitTransform(
  stageWidth: number,
  stageHeight: number,
  imageWidth: number,
  imageHeight: number,
  paddingPx = 16,
): StageTransform {
  if (
    stageWidth <= 0 ||
    stageHeight <= 0 ||
    imageWidth <= 0 ||
    imageHeight <= 0
  ) {
    return { scale: 1, x: 0, y: 0 };
  }

  const availW = Math.max(1, stageWidth - paddingPx * 2);
  const availH = Math.max(1, stageHeight - paddingPx * 2);
  const scale = Math.min(availW / imageWidth, availH / imageHeight);
  const x = (stageWidth - imageWidth * scale) / 2;
  const y = (stageHeight - imageHeight * scale) / 2;

  return { scale, x, y };
}

/** Map a pointer coordinate in stage CSS pixels into 1:1 source image pixels. */
export function screenToImagePoint(
  screenPoint: Point2D,
  transform: StageTransform,
): Point2D {
  const safeScale =
    Number.isFinite(transform.scale) && transform.scale > 0
      ? transform.scale
      : 1;
  return {
    x: (screenPoint.x - transform.x) / safeScale,
    y: (screenPoint.y - transform.y) / safeScale,
  };
}

/** Create the initial Pass-0 snapshot history for a newly loaded image. */
export function createInitialEraseHistory(
  imagePath: string,
  previewSrc: string,
): EraseHistoryState {
  return {
    entries: [
      {
        imagePath,
        previewSrc,
        strokes: [],
        passIndex: 0,
      },
    ],
    index: 0,
  };
}

/** Return the currently active history snapshot. */
export function getActiveEraseSnapshot(
  history: EraseHistoryState,
): ErasePassSnapshot {
  return history.entries[history.index] ?? history.entries[0];
}

export function canUndoEraseHistory(history: EraseHistoryState): boolean {
  return history.index > 0;
}

export function canRedoEraseHistory(history: EraseHistoryState): boolean {
  return history.index < history.entries.length - 1;
}

/** Push a newly committed brush/eraser stroke onto the unified history stack. */
export function pushMaskStroke(
  history: EraseHistoryState,
  stroke: MaskStroke,
): EraseHistoryState {
  const active = getActiveEraseSnapshot(history);
  const next: ErasePassSnapshot = {
    ...active,
    strokes: [...active.strokes, stroke],
  };
  const entries = [...history.entries.slice(0, history.index + 1), next];
  return { entries, index: entries.length - 1 };
}

/** Push a cleared-mask snapshot on the current pass so clearing remains undoable. */
export function clearActiveMaskStrokes(
  history: EraseHistoryState,
): EraseHistoryState {
  const active = getActiveEraseSnapshot(history);
  if (active.strokes.length === 0) {
    return history;
  }
  const next: ErasePassSnapshot = {
    ...active,
    strokes: [],
  };
  const entries = [...history.entries.slice(0, history.index + 1), next];
  return { entries, index: entries.length - 1 };
}

/** Push a completed inpaint pass as the new active canvas image with empty mask strokes. */
export function pushInpaintPass(
  history: EraseHistoryState,
  nextImagePath: string,
  nextPreviewSrc: string,
  resultMeta: EraseItemResult,
): EraseHistoryState {
  const active = getActiveEraseSnapshot(history);
  const next: ErasePassSnapshot = {
    imagePath: nextImagePath,
    previewSrc: nextPreviewSrc,
    strokes: [],
    passIndex: active.passIndex + 1,
    resultMeta,
  };
  const entries = [...history.entries.slice(0, history.index + 1), next];
  return { entries, index: entries.length - 1 };
}

export function undoEraseHistory(
  history: EraseHistoryState,
): EraseHistoryState {
  if (!canUndoEraseHistory(history)) {
    return history;
  }
  return { ...history, index: history.index - 1 };
}

export function redoEraseHistory(
  history: EraseHistoryState,
): EraseHistoryState {
  if (!canRedoEraseHistory(history)) {
    return history;
  }
  return { ...history, index: history.index + 1 };
}

/**
 * Render vector strokes onto an exact 1:1 `(sourceWidth, sourceHeight)` offscreen canvas
 * (`pixelRatio: 1`) independent of viewport zoom or `window.devicePixelRatio`.
 */
export function exportBinaryMaskFromStrokes(
  strokes: readonly MaskStroke[],
  sourceWidth: number,
  sourceHeight: number,
  createCanvas: () => HTMLCanvasElement = () =>
    document.createElement("canvas"),
): MaskExportResult {
  const width = Math.max(1, Math.round(sourceWidth));
  const height = Math.max(1, Math.round(sourceHeight));

  if (strokes.length === 0) {
    return {
      dataUrl: "",
      width,
      height,
      erasedPixelCount: 0,
      coverageRatio: 0,
      isEmpty: true,
      bounds: null,
    };
  }

  const canvas = createCanvas();
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    return {
      dataUrl: "",
      width,
      height,
      erasedPixelCount: 0,
      coverageRatio: 0,
      isEmpty: true,
      bounds: null,
    };
  }

  ctx.clearRect(0, 0, width, height);
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.strokeStyle = "#ffffff";
  ctx.fillStyle = "#ffffff";

  for (const stroke of strokes) {
    ctx.globalCompositeOperation =
      stroke.mode === "eraser" ? "destination-out" : "source-over";

    if (stroke.shape === "rect") {
      if (stroke.points.length < 4) {
        continue;
      }
      const [rx, ry, rw, rh] = stroke.points;
      if (rw > 0 && rh > 0) {
        ctx.fillRect(rx, ry, rw, rh);
      }
      continue;
    }

    if (stroke.points.length < 2) {
      continue;
    }
    ctx.lineWidth = clampBrushSize(stroke.size);

    if (stroke.points.length === 2) {
      ctx.beginPath();
      ctx.arc(
        stroke.points[0],
        stroke.points[1],
        ctx.lineWidth / 2,
        0,
        Math.PI * 2,
      );
      ctx.fill();
    } else {
      ctx.beginPath();
      ctx.moveTo(stroke.points[0], stroke.points[1]);
      for (let i = 2; i < stroke.points.length; i += 2) {
        ctx.lineTo(stroke.points[i], stroke.points[i + 1]);
      }
      ctx.stroke();
    }
  }

  const imageData = ctx.getImageData(0, 0, width, height);
  const data = imageData.data;
  let erasedPixelCount = 0;
  let minX = width;
  let minY = height;
  let maxX = -1;
  let maxY = -1;
  for (let px = 0; px < width * height; px += 1) {
    const alpha = data[px * 4 + 3];
    if (alpha >= MASK_BINARY_ALPHA_THRESHOLD) {
      erasedPixelCount += 1;
      const x = px % width;
      const y = Math.floor(px / width);
      if (x < minX) minX = x;
      if (y < minY) minY = y;
      if (x > maxX) maxX = x;
      if (y > maxY) maxY = y;
    }
  }

  const totalPixels = width * height;
  const coverageRatio = totalPixels > 0 ? erasedPixelCount / totalPixels : 0;
  const isEmpty = erasedPixelCount === 0;
  const bounds: MaskRect | null =
    isEmpty || maxX < minX || maxY < minY
      ? null
      : {
          x: minX,
          y: minY,
          width: maxX - minX + 1,
          height: maxY - minY + 1,
        };

  return {
    dataUrl: isEmpty ? "" : canvas.toDataURL("image/png"),
    width,
    height,
    erasedPixelCount,
    coverageRatio,
    isEmpty,
    bounds,
  };
}

export function createDefaultEraseOptions(): EraseOptions {
  return {
    model_id: null,
    output_format: "png",
    quality: DEFAULT_ERASE_QUALITY,
    lossless: false,
  };
}

export function clampEraseQuality(quality: number): number {
  if (!Number.isFinite(quality)) {
    return DEFAULT_ERASE_QUALITY;
  }
  return Math.min(
    MAX_ERASE_QUALITY,
    Math.max(MIN_ERASE_QUALITY, Math.round(quality)),
  );
}

export function eraseFormatSupportsQuality(format: EraseOutputFormat): boolean {
  return format === "webp" || format === "jpeg";
}

export function eraseFormatSupportsLossless(
  format: EraseOutputFormat,
): boolean {
  return format === "webp";
}

export function extensionsForEraseFormat(format: EraseOutputFormat): string[] {
  switch (format) {
    case "png":
      return ["png"];
    case "webp":
      return ["webp"];
    case "jpeg":
      return ["jpg", "jpeg"];
  }
}

export function buildInpaintJobOptions(
  options: EraseOptions,
  maskPngBase64: string,
): Record<string, unknown> {
  const payload: Record<string, unknown> = {
    output_format: options.output_format,
    quality: clampEraseQuality(options.quality),
    lossless: options.output_format === "webp" ? options.lossless : false,
    mask_png_base64: maskPngBase64,
  };
  if (options.model_id) {
    payload.model_id = options.model_id;
  }
  return payload;
}

function parseEraseWarnings(raw: unknown): EraseWarning[] {
  if (!Array.isArray(raw)) {
    return [];
  }
  const out: EraseWarning[] = [];
  for (const entry of raw) {
    if (!entry || typeof entry !== "object") {
      continue;
    }
    const obj = entry as Record<string, unknown>;
    if (obj.code === "cpu_fallback" && typeof obj.reason === "string") {
      out.push({ code: "cpu_fallback", reason: obj.reason });
    } else if (
      obj.code === "large_mask_for_mi_gan" &&
      typeof obj.coverage_ratio === "number"
    ) {
      out.push({
        code: "large_mask_for_mi_gan",
        coverage_ratio: obj.coverage_ratio,
      });
    } else if (obj.code === "animated_gif_first_frame_only") {
      out.push({ code: "animated_gif_first_frame_only" });
    } else if (obj.code === "multi_page_tiff_first_page_only") {
      out.push({ code: "multi_page_tiff_first_page_only" });
    }
  }
  return out;
}

function parseMaskRect(raw: unknown): MaskRect {
  if (!raw || typeof raw !== "object") {
    return { x: 0, y: 0, width: 0, height: 0 };
  }
  const obj = raw as Record<string, unknown>;
  return {
    x: typeof obj.x === "number" ? obj.x : 0,
    y: typeof obj.y === "number" ? obj.y : 0,
    width: typeof obj.width === "number" ? obj.width : 0,
    height: typeof obj.height === "number" ? obj.height : 0,
  };
}

export function parseEraseItemResult(
  raw: Record<string, unknown> | null | undefined,
): EraseItemResult | null {
  if (!raw || typeof raw.input_path !== "string") {
    return null;
  }
  const outputFormat: EraseOutputFormat =
    raw.output_format === "webp" || raw.output_format === "jpeg"
      ? raw.output_format
      : "png";
  const modelProfile: InpaintModelProfile =
    raw.model_profile === "la_ma" ? "la_ma" : "mi_gan";
  const activeProvider: ExecutionProvider =
    raw.active_provider === "direct_ml" || raw.active_provider === "cpu"
      ? raw.active_provider
      : "auto";

  return {
    input_path: raw.input_path,
    output_path: typeof raw.output_path === "string" ? raw.output_path : null,
    model_id: typeof raw.model_id === "string" ? raw.model_id : "migan",
    model_profile: modelProfile,
    active_provider: activeProvider,
    fallback_to_cpu: Boolean(raw.fallback_to_cpu),
    source_format:
      typeof raw.source_format === "string" ? raw.source_format : "png",
    output_format: outputFormat,
    width: typeof raw.width === "number" ? raw.width : 0,
    height: typeof raw.height === "number" ? raw.height : 0,
    has_alpha: Boolean(raw.has_alpha),
    mask_coverage:
      typeof raw.mask_coverage === "number" ? raw.mask_coverage : 0,
    crop_rect: parseMaskRect(raw.crop_rect),
    original_size_bytes:
      typeof raw.original_size_bytes === "number" ? raw.original_size_bytes : 0,
    output_size_bytes:
      typeof raw.output_size_bytes === "number" ? raw.output_size_bytes : 0,
    skipped: Boolean(raw.skipped),
    warnings: parseEraseWarnings(raw.warnings),
  };
}
