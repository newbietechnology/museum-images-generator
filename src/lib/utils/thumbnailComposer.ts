import type { MaskStroke } from "$lib/types/erase";
import type {
  CoverCropRect,
  ThumbnailAspectRatio,
  ThumbnailColorAdjustments,
  ThumbnailComposerHistory,
  ThumbnailComposerSnapshot,
  ThumbnailDisplayFont,
  ThumbnailFaceFile,
  ThumbnailFaceLayerState,
  ThumbnailHeadlineLayer,
  ThumbnailResultItem,
  ThumbnailTemplateId,
  YtColorGrade,
  YtThumbnailBlueprint,
} from "$lib/types/thumbnail";
import {
  getDefaultTemplateForRatio,
  getThumbnailDimensions,
  getThumbnailTemplateById,
} from "./thumbnail";

export const THUMBNAIL_HISTORY_LIMIT = 50;

export const THUMBNAIL_DISPLAY_FONTS: readonly ThumbnailDisplayFont[] = [
  "Inter Variable",
  "Impact",
  "Arial Black",
  "Georgia",
  "Trebuchet MS",
] as const;

export const THUMBNAIL_COLOR_GRADE_VALUES: readonly YtColorGrade[] = [
  "vibrant",
  "cinematic_warm",
  "high_contrast",
  "cool_tech",
] as const;

export const THUMBNAIL_HEADLINE_COLORS: readonly string[] = [
  "#FFFFFF",
  "#FACC15",
  "#FB7185",
  "#38BDF8",
  "#4ADE80",
  "#111827",
] as const;

export const THUMBNAIL_COLOR_GRADE_DEFAULTS: Readonly<
  Record<YtColorGrade, { brightness: number; contrast: number }>
> = {
  vibrant: { brightness: 0.04, contrast: 12 },
  cinematic_warm: { brightness: -0.02, contrast: 16 },
  high_contrast: { brightness: 0.0, contrast: 28 },
  cool_tech: { brightness: 0.02, contrast: 14 },
};

/**
 * Compute focal-point cover-crop geometry fitting `(srcW, srcH)` cleanly into `(dstW, dstH)`
 * with zero letterboxing (`focusX`/`focusY` in `[0, 1]`, defaulting to centered `0.5`).
 */
export function computeCoverCropRect(
  srcW: number,
  srcH: number,
  dstW: number,
  dstH: number,
  focusX = 0.5,
  focusY = 0.5,
): CoverCropRect {
  const safeSrcW = Math.max(1, srcW);
  const safeSrcH = Math.max(1, srcH);
  const safeDstW = Math.max(1, dstW);
  const safeDstH = Math.max(1, dstH);
  const fx = Number.isFinite(focusX) ? Math.min(1, Math.max(0, focusX)) : 0.5;
  const fy = Number.isFinite(focusY) ? Math.min(1, Math.max(0, focusY)) : 0.5;

  const scale = Math.max(safeDstW / safeSrcW, safeDstH / safeSrcH);
  const width = safeSrcW * scale;
  const height = safeSrcH * scale;
  const x = (safeDstW - width) * fx;
  const y = (safeDstH - height) * fy;

  return { x, y, width, height, scale };
}

/**
 * Inverse-map logical canvas strokes (`1280×720` or `720×1280`) into exact 1:1
 * source-image coordinates `(srcW, srcH)` so `JobKind::Inpaint` / masked AI edit never misaligns.
 */
export function mapLogicalStrokesToSourceImage(
  strokes: readonly MaskStroke[],
  srcW: number,
  srcH: number,
  dstW: number,
  dstH: number,
  focusX = 0.5,
  focusY = 0.5,
): MaskStroke[] {
  if (strokes.length === 0) {
    return [];
  }
  const cover = computeCoverCropRect(srcW, srcH, dstW, dstH, focusX, focusY);
  const invScale = cover.scale > 0 ? 1 / cover.scale : 1;

  return strokes.map((stroke) => {
    if (stroke.shape === "rect" && stroke.points.length >= 4) {
      return {
        ...stroke,
        size: Math.max(1, stroke.size * invScale),
        points: [
          (stroke.points[0] - cover.x) * invScale,
          (stroke.points[1] - cover.y) * invScale,
          stroke.points[2] * invScale,
          stroke.points[3] * invScale,
        ],
      };
    }

    const mappedPoints: number[] = [];
    for (let i = 0; i < stroke.points.length; i += 2) {
      mappedPoints.push(
        (stroke.points[i] - cover.x) * invScale,
        (stroke.points[i + 1] - cover.y) * invScale,
      );
    }
    return {
      ...stroke,
      size: Math.max(1, stroke.size * invScale),
      points: mappedPoints,
    };
  });
}

function buildHeadlineForTemplate(
  templateId: ThumbnailTemplateId,
  aspectRatio: ThumbnailAspectRatio,
  text: string,
  prev?: Partial<ThumbnailHeadlineLayer>,
): ThumbnailHeadlineLayer {
  const dims = getThumbnailDimensions(aspectRatio);
  const template = getThumbnailTemplateById(templateId);
  const maxSafeRight = dims.width * (1 - template.safeMarginPct.right / 100);
  const maxSafeBottom = dims.height * (1 - template.safeMarginPct.bottom / 100);
  const minSafeLeft = dims.width * (template.safeMarginPct.left / 100);
  const minSafeTop = dims.height * (template.safeMarginPct.top / 100);

  const rawX = dims.width * template.headlineRect.x;
  const rawY = dims.height * template.headlineRect.y;
  const rawW = dims.width * template.headlineRect.width;

  const x = Math.max(minSafeLeft, rawX);
  const width = Math.max(160, Math.min(rawW, maxSafeRight - x));
  const y = Math.max(minSafeTop, Math.min(rawY, maxSafeBottom - 80));
  const defaultFontSize =
    aspectRatio === "9:16"
      ? 68
      : templateId === "split_comparison" || templateId === "reaction_focus"
        ? 72
        : templateId === "minimal_bold"
          ? 76
          : 84;
  const defaultAlign =
    templateId === "minimal_bold" ||
    templateId === "split_comparison" ||
    templateId === "shorts_spotlight"
      ? "center"
      : "left";

  // Keep bottom-band 16:9 headlines clear of the bottom-right YouTube timestamp badge (x>=80%, y>=82%).
  const clampedWidth =
    aspectRatio === "16:9" && y >= dims.height * 0.56
      ? Math.min(width, Math.max(160, dims.width * 0.78 - x))
      : width;

  return {
    text,
    x: Math.round(x),
    y: Math.round(y),
    width: Math.round(clampedWidth),
    fontSize: prev?.fontSize ?? defaultFontSize,
    fontFamily: prev?.fontFamily ?? "Impact",
    fill: prev?.fill ?? "#FFFFFF",
    stroke: prev?.stroke ?? "#09090B",
    strokeWidth: prev?.strokeWidth ?? 6,
    shadowBlur: prev?.shadowBlur ?? 12,
    align: prev?.align ?? defaultAlign,
    uppercase: prev?.uppercase ?? true,
    pillBg:
      prev?.pillBg !== undefined ? prev.pillBg : (template.defaultPillBg ?? null),
    behindSubject: prev?.behindSubject ?? template.supportsSubjectBehindText,
  };
}

function buildFaceLayerForTemplate(
  templateId: ThumbnailTemplateId,
  aspectRatio: ThumbnailAspectRatio,
  path: string | null,
  src: string,
  visible: boolean,
  prev?: Partial<ThumbnailFaceLayerState>,
): ThumbnailFaceLayerState {
  const dims = getThumbnailDimensions(aspectRatio);
  const template = getThumbnailTemplateById(templateId);
  const width = Math.round(dims.width * template.faceRect.width);
  const height = Math.round(dims.height * template.faceRect.height);
  const x = Math.round(dims.width * template.faceRect.x);
  const y = Math.round(dims.height * template.faceRect.y);

  return {
    path,
    src,
    visible,
    x,
    y,
    width,
    height,
    scale: prev?.scale ?? 1,
    flipX: prev?.flipX ?? false,
    rimLightStrength: prev?.rimLightStrength ?? 0.25,
  };
}

function buildFallbackBlueprint(item: ThumbnailResultItem): YtThumbnailBlueprint {
  const templateId =
    item.template_id === "face_reaction"
      ? "split_reaction"
      : item.template_id === "minimal_bold"
        ? "bold_right"
        : item.template_id === "shorts_spotlight"
          ? "center_drama"
          : "bold_left";

  return {
    frame_index: item.index,
    headline: item.title,
    template_id: templateId,
    face_placement: item.face_layer_path ? "right" : "none",
    color_grade: "vibrant",
    accent_hex: "#FACC15",
  };
}

/** Build the initial Pass-0 composer snapshot when opening a result item in `Edit`. */
export function createInitialComposerSnapshot(
  item: ThumbnailResultItem,
  uploadedFace: ThumbnailFaceFile | null,
): ThumbnailComposerSnapshot {
  const aspectRatio = item.aspect_ratio;
  const templateId =
    item.template_id ?? getDefaultTemplateForRatio(aspectRatio).id;
  const blueprint = item.blueprint ?? buildFallbackBlueprint(item);
  const grade = blueprint.color_grade;
  const gradeDefaults = THUMBNAIL_COLOR_GRADE_DEFAULTS[grade];

  const hasLayeredBg = Boolean(item.background_path && item.background_preview_src);
  const backgroundPath = hasLayeredBg
    ? (item.background_path as string)
    : item.output_path;
  const backgroundSrc = hasLayeredBg
    ? (item.background_preview_src as string)
    : item.preview_src;

  // Avoid double-face artifact: only auto-show FaceLayer when the backend provided
  // a separated clean background + harmonized face cutout PNG.
  let faceLayer: ThumbnailFaceLayerState | null = null;
  if (item.face_layer_path && item.face_layer_preview_src) {
    faceLayer = buildFaceLayerForTemplate(
      templateId,
      aspectRatio,
      item.face_layer_path,
      item.face_layer_preview_src,
      true,
    );
  } else if (uploadedFace) {
    faceLayer = buildFaceLayerForTemplate(
      templateId,
      aspectRatio,
      uploadedFace.path,
      uploadedFace.previewSrc,
      false,
    );
  }

  const colorAdjustments: ThumbnailColorAdjustments = {
    grade,
    brightness: gradeDefaults.brightness,
    contrast: gradeDefaults.contrast,
  };

  return {
    backgroundPath,
    backgroundSrc,
    backgroundWidth: item.width,
    backgroundHeight: item.height,
    subjectPath: null,
    subjectSrc: null,
    subjectVisible: false,
    subjectTransform: { x: 0, y: 0, scale: 1 },
    aspectRatio,
    templateId,
    headline: buildHeadlineForTemplate(
      templateId,
      aspectRatio,
      blueprint.headline || item.title,
    ),
    faceLayer,
    colorAdjustments,
    blueprint,
    strokes: [],
    passIndex: 0,
  };
}

/** Reflow headline & face layer cleanly into a new aspect ratio (`16:9` / `9:16`) and template. */
export function applyTemplateToSnapshot(
  snapshot: ThumbnailComposerSnapshot,
  aspectRatio: ThumbnailAspectRatio,
  templateId: ThumbnailTemplateId,
): ThumbnailComposerSnapshot {
  const nextTemplate =
    getThumbnailTemplateById(templateId).aspectRatio === aspectRatio
      ? templateId
      : getDefaultTemplateForRatio(aspectRatio).id;

  const templateSpec = getThumbnailTemplateById(nextTemplate);
  const nextHeadline = buildHeadlineForTemplate(
    nextTemplate,
    aspectRatio,
    snapshot.headline.text,
    {
      fontFamily: snapshot.headline.fontFamily,
      fill: snapshot.headline.fill,
      stroke: snapshot.headline.stroke,
      strokeWidth: snapshot.headline.strokeWidth,
      shadowBlur: snapshot.headline.shadowBlur,
      uppercase: snapshot.headline.uppercase,
      pillBg:
        templateSpec.defaultPillBg !== undefined
          ? templateSpec.defaultPillBg
          : snapshot.headline.pillBg,
      behindSubject: snapshot.headline.behindSubject,
    },
  );

  const nextFace = snapshot.faceLayer
    ? buildFaceLayerForTemplate(
        nextTemplate,
        aspectRatio,
        snapshot.faceLayer.path,
        snapshot.faceLayer.src,
        snapshot.faceLayer.visible,
        {
          scale: snapshot.faceLayer.scale,
          flipX: snapshot.faceLayer.flipX,
          rimLightStrength: snapshot.faceLayer.rimLightStrength,
        },
      )
    : null;

  return {
    ...snapshot,
    aspectRatio,
    templateId: nextTemplate,
    headline: nextHeadline,
    faceLayer: nextFace,
    subjectTransform: { x: 0, y: 0, scale: 1 },
    strokes: [],
  };
}

export function createComposerHistory(
  initial: ThumbnailComposerSnapshot,
): ThumbnailComposerHistory {
  return { entries: [initial], index: 0 };
}

export function getActiveComposerSnapshot(
  history: ThumbnailComposerHistory,
): ThumbnailComposerSnapshot {
  return history.entries[history.index] ?? history.entries[0];
}

export function canUndoComposer(history: ThumbnailComposerHistory): boolean {
  return history.index > 0;
}

export function canRedoComposer(history: ThumbnailComposerHistory): boolean {
  return history.index < history.entries.length - 1;
}

export function pushComposerSnapshot(
  history: ThumbnailComposerHistory,
  next: ThumbnailComposerSnapshot,
): ThumbnailComposerHistory {
  const truncated = history.entries.slice(0, history.index + 1);
  truncated.push(next);
  if (truncated.length > THUMBNAIL_HISTORY_LIMIT) {
    const trimmed = truncated.slice(truncated.length - THUMBNAIL_HISTORY_LIMIT);
    return { entries: trimmed, index: trimmed.length - 1 };
  }
  return { entries: truncated, index: truncated.length - 1 };
}

export function undoComposerHistory(
  history: ThumbnailComposerHistory,
): ThumbnailComposerHistory {
  if (!canUndoComposer(history)) {
    return history;
  }
  return { ...history, index: history.index - 1 };
}

export function redoComposerHistory(
  history: ThumbnailComposerHistory,
): ThumbnailComposerHistory {
  if (!canRedoComposer(history)) {
    return history;
  }
  return { ...history, index: history.index + 1 };
}

/** Strip a `data:image/...;base64,` prefix if present, returning pure Base64 text. */
export function stripDataUrlPrefix(dataUrl: string): string {
  const trimmed = dataUrl.trim();
  const commaIdx = trimmed.indexOf(",");
  if (commaIdx >= 0 && trimmed.slice(0, commaIdx).includes(";base64")) {
    return trimmed.slice(commaIdx + 1);
  }
  return trimmed;
}

/** Estimate exact decoded byte length of a Base64 string or `data:` URL. */
export function estimateDataUrlBytes(dataUrl: string): number {
  const b64 = stripDataUrlPrefix(dataUrl).replace(/\s+/g, "");
  if (b64.length === 0) {
    return 0;
  }
  let padding = 0;
  if (b64.endsWith("==")) {
    padding = 2;
  } else if (b64.endsWith("=")) {
    padding = 1;
  }
  return Math.max(0, Math.floor((b64.length * 3) / 4) - padding);
}
