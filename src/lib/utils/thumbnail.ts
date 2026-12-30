import {
  THUMBNAIL_DEFAULT_COUNT,
  THUMBNAIL_DIMENSIONS,
  THUMBNAIL_FACE_EXTENSIONS,
  THUMBNAIL_MAX_COUNT,
  THUMBNAIL_MAX_EXPORT_BYTES,
  THUMBNAIL_MIN_COUNT,
  THUMBNAIL_NEAR_LIMIT_RATIO,
  THUMBNAIL_WIZARD_STEPS,
  type DeleteObjectDisabledReason,
  type EditSelectionActionContext,
  type EditSelectionActionState,
  type ExportSizeEvaluation,
  type ExportSizeStatus,
  type RemoveBgDisabledReason,
  type ThumbnailAspectRatio,
  type ThumbnailDimensions,
  type ThumbnailTemplateId,
  type ThumbnailTemplateSpec,
  type ThumbnailWizardStep,
  type YoutubeUrlValidationResult,
} from "$lib/types/thumbnail";

const YOUTUBE_VIDEO_ID_PATTERN = /^[A-Za-z0-9_-]{11}$/;
const YOUTUBE_WATCH_HOSTS = new Set([
  "youtube.com",
  "www.youtube.com",
  "m.youtube.com",
]);
const YOUTUBE_SHORT_HOSTS = new Set(["youtu.be", "www.youtu.be"]);
const FACE_EXTENSION_SET = new Set(THUMBNAIL_FACE_EXTENSIONS);

const THUMBNAIL_TEMPLATES: readonly ThumbnailTemplateSpec[] = [
  {
    id: "classic_hook",
    aspectRatio: "16:9",
    width: THUMBNAIL_DIMENSIONS["16:9"].width,
    height: THUMBNAIL_DIMENSIONS["16:9"].height,
    safeMarginPct: { top: 6, right: 6, bottom: 10, left: 6 },
    headlineRect: { x: 0.06, y: 0.14, width: 0.52, height: 0.48 },
    faceRect: { x: 0.58, y: 0.1, width: 0.36, height: 0.84 },
    supportsSubjectBehindText: true,
  },
  {
    id: "face_reaction",
    aspectRatio: "16:9",
    width: THUMBNAIL_DIMENSIONS["16:9"].width,
    height: THUMBNAIL_DIMENSIONS["16:9"].height,
    safeMarginPct: { top: 6, right: 6, bottom: 10, left: 6 },
    headlineRect: { x: 0.46, y: 0.18, width: 0.48, height: 0.44 },
    faceRect: { x: 0.06, y: 0.08, width: 0.38, height: 0.86 },
    supportsSubjectBehindText: false,
  },
  {
    id: "minimal_bold",
    aspectRatio: "16:9",
    width: THUMBNAIL_DIMENSIONS["16:9"].width,
    height: THUMBNAIL_DIMENSIONS["16:9"].height,
    safeMarginPct: { top: 8, right: 8, bottom: 12, left: 8 },
    headlineRect: { x: 0.08, y: 0.58, width: 0.84, height: 0.28 },
    faceRect: { x: 0.3, y: 0.08, width: 0.4, height: 0.52 },
    supportsSubjectBehindText: true,
  },
  {
    id: "shorts_spotlight",
    aspectRatio: "9:16",
    width: THUMBNAIL_DIMENSIONS["9:16"].width,
    height: THUMBNAIL_DIMENSIONS["9:16"].height,
    safeMarginPct: { top: 12, right: 14, bottom: 20, left: 8 },
    headlineRect: { x: 0.08, y: 0.12, width: 0.78, height: 0.22 },
    faceRect: { x: 0.14, y: 0.36, width: 0.7, height: 0.44 },
    supportsSubjectBehindText: true,
  },
] as const;

/** Clamp thumbnail output count strictly to `[1, 10]`, falling back to `5` for non-finite inputs. */
export function clampThumbnailCount(count: number): number {
  if (!Number.isFinite(count)) {
    return THUMBNAIL_DEFAULT_COUNT;
  }
  return Math.min(
    THUMBNAIL_MAX_COUNT,
    Math.max(THUMBNAIL_MIN_COUNT, Math.round(count)),
  );
}

/** Validate and normalize standard, mobile, `youtu.be`, and Shorts YouTube URLs. */
export function validateYoutubeUrl(raw: string): YoutubeUrlValidationResult {
  const trimmed = raw.trim();
  if (!trimmed) {
    return { valid: false, reason: "empty" };
  }

  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return { valid: false, reason: "invalid_url" };
  }

  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    return { valid: false, reason: "invalid_url" };
  }

  const host = parsed.hostname.toLowerCase();
  const segments = parsed.pathname.split("/").filter(Boolean);

  if (YOUTUBE_SHORT_HOSTS.has(host)) {
    const candidate = segments[0] ?? "";
    if (!YOUTUBE_VIDEO_ID_PATTERN.test(candidate)) {
      return { valid: false, reason: "missing_video_id" };
    }
    return {
      valid: true,
      videoId: candidate,
      normalizedUrl: `https://www.youtube.com/watch?v=${candidate}`,
      isShorts: false,
    };
  }

  if (!YOUTUBE_WATCH_HOSTS.has(host)) {
    return { valid: false, reason: "unsupported_host" };
  }

  if (segments[0] === "shorts") {
    const candidate = segments[1] ?? "";
    if (!YOUTUBE_VIDEO_ID_PATTERN.test(candidate)) {
      return { valid: false, reason: "missing_video_id" };
    }
    return {
      valid: true,
      videoId: candidate,
      normalizedUrl: `https://www.youtube.com/shorts/${candidate}`,
      isShorts: true,
    };
  }

  if (segments[0] === "watch" || segments.length === 0) {
    const candidate = parsed.searchParams.get("v") ?? "";
    if (!YOUTUBE_VIDEO_ID_PATTERN.test(candidate)) {
      return { valid: false, reason: "missing_video_id" };
    }
    return {
      valid: true,
      videoId: candidate,
      normalizedUrl: `https://www.youtube.com/watch?v=${candidate}`,
      isShorts: false,
    };
  }

  return { valid: false, reason: "missing_video_id" };
}

/** Check whether a local path has a supported custom face image extension (`JPEG`, `PNG`, `WebP`). */
export function isSupportedFaceFile(filePath: string): boolean {
  const trimmed = filePath.trim();
  if (!trimmed) {
    return false;
  }
  const baseName = trimmed.split(/[\\/]/).pop() ?? "";
  const dotIndex = baseName.lastIndexOf(".");
  if (dotIndex <= 0 || dotIndex === baseName.length - 1) {
    return false;
  }
  const ext = baseName.slice(dotIndex + 1).toLowerCase();
  return FACE_EXTENSION_SET.has(ext);
}

/** Return logical pixel dimensions for `16:9` (`1280×720`) or `9:16` (`720×1280`). */
export function getThumbnailDimensions(
  aspectRatio: ThumbnailAspectRatio,
): ThumbnailDimensions {
  return THUMBNAIL_DIMENSIONS[aspectRatio];
}

/** List composer templates, optionally filtered to a target aspect ratio. */
export function getThumbnailTemplates(
  aspectRatio?: ThumbnailAspectRatio,
): readonly ThumbnailTemplateSpec[] {
  if (!aspectRatio) {
    return THUMBNAIL_TEMPLATES;
  }
  return THUMBNAIL_TEMPLATES.filter(
    (template) => template.aspectRatio === aspectRatio,
  );
}

/** Look up a composer template by canonical ID. */
export function getThumbnailTemplateById(
  id: ThumbnailTemplateId,
): ThumbnailTemplateSpec {
  const found = THUMBNAIL_TEMPLATES.find((template) => template.id === id);
  return found ?? THUMBNAIL_TEMPLATES[0];
}

/** Return the default composer template for a given aspect ratio. */
export function getDefaultTemplateForRatio(
  aspectRatio: ThumbnailAspectRatio,
): ThumbnailTemplateSpec {
  return getThumbnailTemplates(aspectRatio)[0] ?? THUMBNAIL_TEMPLATES[0];
}

/**
 * Compute exact Konva `pixelRatio` so exported thumbnails match `1280×720` (`16:9`)
 * or `720×1280` (`9:16`) regardless of viewport zoom or Windows DPI scaling.
 */
export function getThumbnailExportPixelRatio(
  aspectRatio: ThumbnailAspectRatio,
  stageDisplayWidth: number,
): number {
  if (!Number.isFinite(stageDisplayWidth) || stageDisplayWidth <= 0) {
    return 1;
  }
  return THUMBNAIL_DIMENSIONS[aspectRatio].width / stageDisplayWidth;
}

/** Evaluate exported file byte size against YouTube's strict `2 MiB` (`2,097,152 B`) cap. */
export function evaluateExportSizeStatus(bytes: number): ExportSizeEvaluation {
  const normalizedBytes =
    Number.isFinite(bytes) && bytes > 0 ? Math.round(bytes) : 0;
  const ratio = normalizedBytes / THUMBNAIL_MAX_EXPORT_BYTES;

  let status: ExportSizeStatus = "ok";
  if (normalizedBytes >= THUMBNAIL_MAX_EXPORT_BYTES) {
    status = "over_limit";
  } else if (ratio >= THUMBNAIL_NEAR_LIMIT_RATIO) {
    status = "near_limit";
  }

  return {
    bytes: normalizedBytes,
    maxBytes: THUMBNAIL_MAX_EXPORT_BYTES,
    ratio,
    status,
    requiresJpegOptimization: status === "over_limit",
  };
}

/**
 * Evaluate `Edit` Selection Action availability (`Delete Object` via `JobKind::Inpaint`,
 * `Remove BG` via `JobKind::RemoveBg`) with zero-coverage and missing-model guards.
 */
export function evaluateEditSelectionActions(
  ctx: EditSelectionActionContext,
): EditSelectionActionState {
  if (ctx.busy) {
    return {
      canDeleteObject: false,
      deleteDisabledReason: "busy",
      canRemoveBg: false,
      removeBgDisabledReason: "busy",
    };
  }

  const coverage = Number.isFinite(ctx.maskCoverage) ? ctx.maskCoverage : 0;

  let deleteDisabledReason: DeleteObjectDisabledReason | null = null;
  if (!ctx.hasInpaintModel) {
    deleteDisabledReason = "model_missing";
  } else if (coverage <= 0) {
    deleteDisabledReason = "empty_mask";
  }

  const removeBgDisabledReason: RemoveBgDisabledReason | null =
    ctx.hasRemoveBgModel ? null : "model_missing";

  return {
    canDeleteObject: deleteDisabledReason === null,
    deleteDisabledReason,
    canRemoveBg: removeBgDisabledReason === null,
    removeBgDisabledReason,
  };
}

/** Map a 4-step wizard state to its 0-based step index. */
export function getThumbnailWizardStepIndex(step: ThumbnailWizardStep): number {
  return THUMBNAIL_WIZARD_STEPS.indexOf(step);
}
