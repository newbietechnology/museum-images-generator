import type { JobPayload, JobProgressEvent } from "$lib/types/ipc";
import {
  THUMBNAIL_DEFAULT_COUNT,
  THUMBNAIL_DIMENSIONS,
  THUMBNAIL_FACE_EXTENSIONS,
  THUMBNAIL_LOCAL_VIDEO_EXTENSIONS,
  THUMBNAIL_MAX_COUNT,
  THUMBNAIL_MAX_EXPORT_BYTES,
  THUMBNAIL_MAX_TIMELINE_TAKES,
  THUMBNAIL_MIN_COUNT,
  THUMBNAIL_NEAR_LIMIT_RATIO,
  THUMBNAIL_WIZARD_STEPS,
  type DeleteObjectDisabledReason,
  type EditSelectionActionContext,
  type EditSelectionActionState,
  type ExportSizeEvaluation,
  type ExportSizeStatus,
  type RemoveBgDisabledReason,
  type ThumbnailAiEditOptions,
  type ThumbnailAiEditResult,
  type ThumbnailAnalyzeJobResult,
  type ThumbnailAnalyzeOptions,
  type ThumbnailAnalyzeStage,
  type ThumbnailAspectRatio,
  type ThumbnailDimensions,
  type ThumbnailResultItem,
  type ThumbnailTemplateId,
  type ThumbnailTemplateSpec,
  type ThumbnailWizardStep,
  type YoutubeUrlValidationResult,
  type YtBlueprintFacePlacement,
  type YtBlueprintTemplateId,
  type YtColorGrade,
  type YtThumbnailBlueprint,
  type YtThumbnailQuality,
  type YtThumbnailVariant,
} from "$lib/types/thumbnail";

const YOUTUBE_VIDEO_ID_PATTERN = /^[A-Za-z0-9_-]{11}$/;
const YOUTUBE_WATCH_HOSTS = new Set([
  "youtube.com",
  "www.youtube.com",
  "m.youtube.com",
]);
const YOUTUBE_SHORT_HOSTS = new Set(["youtu.be", "www.youtu.be"]);
const FACE_EXTENSION_SET = new Set(THUMBNAIL_FACE_EXTENSIONS);
const LOCAL_VIDEO_EXTENSION_SET = new Set(THUMBNAIL_LOCAL_VIDEO_EXTENSIONS);

const THUMBNAIL_TEMPLATES: readonly ThumbnailTemplateSpec[] = [
  {
    // Subject Right + Bold Hook Left (avoids bottom-right YouTube timestamp corner)
    id: "classic_hook",
    aspectRatio: "16:9",
    width: THUMBNAIL_DIMENSIONS["16:9"].width,
    height: THUMBNAIL_DIMENSIONS["16:9"].height,
    safeMarginPct: { top: 6, right: 6, bottom: 10, left: 6 },
    headlineRect: { x: 0.05, y: 0.14, width: 0.5, height: 0.48 },
    faceRect: { x: 0.57, y: 0.08, width: 0.36, height: 0.72 },
    supportsSubjectBehindText: true,
    backgroundFocus: { x: 0.62, y: 0.45 },
  },
  {
    // Subject Left + Bold Hook Right (keeps headline above bottom-right timestamp corner)
    id: "face_reaction",
    aspectRatio: "16:9",
    width: THUMBNAIL_DIMENSIONS["16:9"].width,
    height: THUMBNAIL_DIMENSIONS["16:9"].height,
    safeMarginPct: { top: 6, right: 6, bottom: 10, left: 6 },
    headlineRect: { x: 0.46, y: 0.14, width: 0.48, height: 0.46 },
    faceRect: { x: 0.05, y: 0.08, width: 0.38, height: 0.84 },
    supportsSubjectBehindText: false,
    backgroundFocus: { x: 0.38, y: 0.45 },
  },
  {
    // Centered Big Face + Bottom Banner (stops at x=0.78 to keep bottom-right timestamp clear)
    id: "minimal_bold",
    aspectRatio: "16:9",
    width: THUMBNAIL_DIMENSIONS["16:9"].width,
    height: THUMBNAIL_DIMENSIONS["16:9"].height,
    safeMarginPct: { top: 6, right: 20, bottom: 12, left: 6 },
    headlineRect: { x: 0.06, y: 0.62, width: 0.72, height: 0.24 },
    faceRect: { x: 0.3, y: 0.06, width: 0.4, height: 0.54 },
    supportsSubjectBehindText: true,
    backgroundFocus: { x: 0.5, y: 0.42 },
    defaultPillBg: "#111827",
  },
  {
    // Split Comparison / Before-After with top banner and clear bottom-right timestamp corner
    id: "split_comparison",
    aspectRatio: "16:9",
    width: THUMBNAIL_DIMENSIONS["16:9"].width,
    height: THUMBNAIL_DIMENSIONS["16:9"].height,
    safeMarginPct: { top: 6, right: 6, bottom: 18, left: 6 },
    headlineRect: { x: 0.06, y: 0.07, width: 0.88, height: 0.2 },
    faceRect: { x: 0.06, y: 0.32, width: 0.38, height: 0.6 },
    focusRect: { x: 0.54, y: 0.32, width: 0.4, height: 0.48 },
    splitDivider: true,
    supportsSubjectBehindText: false,
    backgroundFocus: { x: 0.5, y: 0.5 },
    defaultPillBg: "#FACC15",
  },
  {
    // Reaction Face + Focus Zone (highlights subject zone cleanly above bottom-right timestamp)
    id: "reaction_focus",
    aspectRatio: "16:9",
    width: THUMBNAIL_DIMENSIONS["16:9"].width,
    height: THUMBNAIL_DIMENSIONS["16:9"].height,
    safeMarginPct: { top: 6, right: 6, bottom: 18, left: 6 },
    headlineRect: { x: 0.42, y: 0.07, width: 0.52, height: 0.24 },
    faceRect: { x: 0.05, y: 0.14, width: 0.33, height: 0.78 },
    focusRect: { x: 0.46, y: 0.35, width: 0.44, height: 0.44 },
    supportsSubjectBehindText: false,
    backgroundFocus: { x: 0.68, y: 0.5 },
  },
  {
    // Shorts 9:16 Vertical Hook (clears Shorts right action buttons and bottom caption bar)
    id: "shorts_spotlight",
    aspectRatio: "9:16",
    width: THUMBNAIL_DIMENSIONS["9:16"].width,
    height: THUMBNAIL_DIMENSIONS["9:16"].height,
    safeMarginPct: { top: 12, right: 14, bottom: 20, left: 8 },
    headlineRect: { x: 0.08, y: 0.12, width: 0.78, height: 0.22 },
    faceRect: { x: 0.14, y: 0.36, width: 0.7, height: 0.44 },
    supportsSubjectBehindText: true,
    backgroundFocus: { x: 0.5, y: 0.45 },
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

/** Check whether a local path has a supported Step 1 `Video Edit` extension (`MP4`, `MKV`, `WebM`, `MOV`). */
export function isSupportedLocalVideoFile(filePath: string): boolean {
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
  return LOCAL_VIDEO_EXTENSION_SET.has(ext);
}

/** Normalize and cap manual timeline take timestamps to `0..=6` finite non-negative seconds. */
export function normalizeManualTakeTimestamps(
  timestamps: readonly number[] | undefined,
): number[] {
  if (!timestamps || timestamps.length === 0) {
    return [];
  }
  const valid: number[] = [];
  for (const ts of timestamps) {
    if (typeof ts === "number" && Number.isFinite(ts) && ts >= 0) {
      valid.push(Math.round(ts * 1000) / 1000);
      if (valid.length >= THUMBNAIL_MAX_TIMELINE_TAKES) {
        break;
      }
    }
  }
  return valid;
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

const OFFICIAL_QUALITY_PRIORITY: readonly YtThumbnailQuality[] = [
  "maxres",
  "sd",
  "hq",
  "mq",
];

const ANALYZE_STAGE_KEYS: Readonly<Record<string, ThumbnailAnalyzeStage>> = {
  staging_video: "staging_video",
  job_yt_staging_video: "staging_video",
  downloading_video: "downloading_video",
  job_yt_downloading_video: "downloading_video",
  scanning_frames: "scanning_frames",
  job_yt_scanning_frames: "scanning_frames",
  extracting_context: "extracting_context",
  job_yt_extracting_context: "extracting_context",
  scoring_frames: "scoring_frames",
  job_yt_scoring_frames: "scoring_frames",
  analyzing_vlm: "analyzing_vlm",
  job_yt_analyzing_vlm: "analyzing_vlm",
  harmonizing_face: "harmonizing_face",
  job_yt_harmonizing_face: "harmonizing_face",
  rendering_variants: "rendering_variants",
  job_yt_rendering_variants: "rendering_variants",
};

/** Format video duration in seconds as `M:SS` or `H:MM:SS`. */
export function formatVideoDuration(durationSec: number): string {
  if (!Number.isFinite(durationSec) || durationSec <= 0) {
    return "0:00";
  }
  const total = Math.floor(durationSec);
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const paddedSec = String(seconds).padStart(2, "0");
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, "0")}:${paddedSec}`;
  }
  return `${minutes}:${paddedSec}`;
}

/** Pick the highest-resolution official YouTube thumbnail variant available. */
export function pickBestOfficialThumbnail(
  thumbnails: readonly YtThumbnailVariant[],
): YtThumbnailVariant | null {
  for (const quality of OFFICIAL_QUALITY_PRIORITY) {
    const match = thumbnails.find((entry) => entry.quality === quality);
    if (match) {
      return match;
    }
  }
  return thumbnails[0] ?? null;
}

/** Build a typed `JobPayload` for `enqueueJob("yt_analyze", ...)`. */
export function buildThumbnailAnalyzePayload(
  options: ThumbnailAnalyzeOptions,
): JobPayload {
  const localVideoPath = options.local_video_path?.trim() || null;
  const sessionId = options.session_id?.trim() || null;
  const rawUrl = options.url?.trim() || "";
  const validated = rawUrl ? validateYoutubeUrl(rawUrl) : null;
  const normalizedUrl = validated?.valid ? validated.normalizedUrl : rawUrl;
  const facePath = options.face_path?.trim() || null;
  const trimmedInstructions = options.instructions.trim();
  const manualTakes = normalizeManualTakeTimestamps(
    options.manual_take_timestamps,
  );

  const primaryInput = localVideoPath ?? normalizedUrl;

  return {
    // YtAnalyze is single-source (non-batch); optional face_path & timeline takes travel in options.
    inputs: [primaryInput],
    options: {
      ...(localVideoPath
        ? { local_video_path: localVideoPath }
        : { url: normalizedUrl }),
      ...(sessionId ? { session_id: sessionId } : {}),
      ...(manualTakes.length > 0
        ? { manual_take_timestamps: manualTakes }
        : {}),
      face_path: facePath,
      instructions: trimmedInstructions,
      output_count: clampThumbnailCount(options.output_count),
      ...(options.metadata ? { video_id: options.metadata.id } : {}),
    },
  };
}

/** Extract a known `/thumbnail` analyzing stage from a `job://progress` event. */
export function extractThumbnailStageKey(
  job: JobProgressEvent | undefined,
): ThumbnailAnalyzeStage | null {
  if (!job) {
    return null;
  }
  const key = job.message_key.trim().toLowerCase();
  if (key in ANALYZE_STAGE_KEYS) {
    return ANALYZE_STAGE_KEYS[key];
  }
  const paramStage = job.message_params?.stage;
  if (typeof paramStage === "string") {
    const normalized = paramStage.trim().toLowerCase();
    if (normalized in ANALYZE_STAGE_KEYS) {
      return ANALYZE_STAGE_KEYS[normalized];
    }
  }
  return null;
}

function asNonEmptyString(value: unknown): string | null {
  if (typeof value === "string" && value.trim().length > 0) {
    return value.trim();
  }
  return null;
}

function asNonNegativeNumber(value: unknown, fallback: number): number {
  if (typeof value === "number" && Number.isFinite(value) && value >= 0) {
    return value;
  }
  return fallback;
}

function asAspectRatio(value: unknown): ThumbnailAspectRatio {
  return value === "9:16" ? "9:16" : "16:9";
}

function asTemplateId(value: unknown): ThumbnailTemplateId | undefined {
  if (
    value === "classic_hook" ||
    value === "face_reaction" ||
    value === "minimal_bold" ||
    value === "split_comparison" ||
    value === "reaction_focus" ||
    value === "shorts_spotlight"
  ) {
    return value;
  }
  return undefined;
}

/** Map a backend VLM blueprint template ID to the matching frontend composer template. */
export function mapBlueprintTemplateToComposerTemplate(
  blueprintTemplate: YtBlueprintTemplateId,
  aspectRatio: ThumbnailAspectRatio,
): ThumbnailTemplateId {
  if (aspectRatio === "9:16") {
    return "shorts_spotlight";
  }
  switch (blueprintTemplate) {
    case "bold_left":
      return "classic_hook";
    case "bold_right":
      return "face_reaction";
    case "split_reaction":
      return "reaction_focus";
    case "center_drama":
      return "minimal_bold";
  }
}

function asBlueprintTemplateId(value: unknown): YtBlueprintTemplateId {
  if (
    value === "bold_left" ||
    value === "bold_right" ||
    value === "split_reaction" ||
    value === "center_drama"
  ) {
    return value;
  }
  return "bold_left";
}

function asBlueprintFacePlacement(value: unknown): YtBlueprintFacePlacement {
  if (value === "left" || value === "right" || value === "none") {
    return value;
  }
  return "none";
}

function asColorGrade(value: unknown): YtColorGrade {
  if (
    value === "vibrant" ||
    value === "cinematic_warm" ||
    value === "high_contrast" ||
    value === "cool_tech"
  ) {
    return value;
  }
  return "vibrant";
}

function parseBlueprint(
  raw: unknown,
  fallbackHeadline: string,
): YtThumbnailBlueprint | undefined {
  if (!raw || typeof raw !== "object") {
    return undefined;
  }
  const obj = raw as Record<string, unknown>;
  const headline = asNonEmptyString(obj.headline) ?? fallbackHeadline;
  const accentHex = asNonEmptyString(obj.accent_hex) ?? "#FACC15";
  const frameIndex = asNonNegativeNumber(obj.frame_index, 0);
  return {
    frame_index: Math.floor(frameIndex),
    headline,
    template_id: asBlueprintTemplateId(obj.template_id),
    face_placement: asBlueprintFacePlacement(obj.face_placement),
    color_grade: asColorGrade(obj.color_grade),
    accent_hex: accentHex,
  };
}

/** Build a typed `JobPayload` for `enqueueJob("yt_analyze", ...)` in `ai_edit` mode. */
export function buildThumbnailAiEditPayload(
  options: ThumbnailAiEditOptions,
): JobPayload {
  const previewPath = options.previewPath.trim();
  const sourceFramePath = options.sourceFramePath?.trim() || previewPath;
  const sessionId = options.sessionId?.trim() || "";
  const maskPngBase64 = options.maskPngBase64?.trim() || null;

  return {
    inputs: [previewPath],
    options: {
      mode: "ai_edit",
      session_id: sessionId,
      blueprint: { ...options.blueprint },
      preview_path: previewPath,
      source_frame_path: sourceFramePath,
      instruction: options.instruction.trim(),
      aspect_ratio: options.aspectRatio,
      language: options.language,
      has_custom_face: options.hasCustomFace,
      ...(maskPngBase64 ? { mask_png_base64: maskPngBase64 } : {}),
      ...(options.maskBounds ? { mask_bounds: options.maskBounds } : {}),
      ...(options.generativeMode ? { generative_mode: true } : {}),
    },
  };
}

/** Parse a completed `yt_analyze` (`mode: "ai_edit"`) job result payload. */
export function parseThumbnailAiEditResult(
  result: Record<string, unknown> | null | undefined,
): ThumbnailAiEditResult | null {
  if (!result || typeof result !== "object") {
    return null;
  }
  const blueprint = parseBlueprint(result.blueprint, "");
  if (!blueprint) {
    return null;
  }
  const outputPath = asNonEmptyString(result.output_path);
  const width = asNonNegativeNumber(result.width, THUMBNAIL_DIMENSIONS["16:9"].width);
  const height = asNonNegativeNumber(result.height, THUMBNAIL_DIMENSIONS["16:9"].height);
  const sizeBytes = asNonNegativeNumber(result.size_bytes, 0);
  const warnings = Array.isArray(result.warnings)
    ? result.warnings.filter((w): w is string => typeof w === "string")
    : [];

  return {
    blueprint,
    output_path: outputPath,
    width: width > 0 ? width : THUMBNAIL_DIMENSIONS["16:9"].width,
    height: height > 0 ? height : THUMBNAIL_DIMENSIONS["16:9"].height,
    size_bytes: sizeBytes,
    model_id: asNonEmptyString(result.model_id),
    used_cpu_fallback: result.used_cpu_fallback === true,
    used_generative_mode: result.used_generative_mode === true,
    warnings,
  };
}

/** Parse a completed `yt_analyze` job `result` payload into typed thumbnail result cards. */
export function parseThumbnailJobResult(
  result: Record<string, unknown> | null | undefined,
  fallbackTitle?: string,
): ThumbnailAnalyzeJobResult | null {
  if (!result || typeof result !== "object") {
    return null;
  }

  const rawList: unknown[] | null = Array.isArray(result.items)
    ? (result.items as unknown[])
    : Array.isArray(result.variants)
      ? (result.variants as unknown[])
      : Array.isArray(result.outputs)
        ? (result.outputs as unknown[])
        : null;

  if (!rawList) {
    return null;
  }

  const items: ThumbnailResultItem[] = [];
  for (let i = 0; i < rawList.length; i += 1) {
    const entry = rawList[i];
    if (!entry || typeof entry !== "object") {
      continue;
    }
    const record = entry as Record<string, unknown>;
    const outputPath =
      asNonEmptyString(record.output_path) ?? asNonEmptyString(record.path);
    if (!outputPath) {
      continue;
    }
    const aspectRatio = asAspectRatio(record.aspect_ratio);
    const defaultDims = THUMBNAIL_DIMENSIONS[aspectRatio];
    const width = asNonNegativeNumber(record.width, defaultDims.width);
    const height = asNonNegativeNumber(record.height, defaultDims.height);
    const sizeBytes = asNonNegativeNumber(record.size_bytes, 0);
    const id = asNonEmptyString(record.id) ?? `thumb-${i + 1}`;
    const title =
      asNonEmptyString(record.title) ??
      asNonEmptyString(record.headline) ??
      (fallbackTitle?.trim()
        ? `${fallbackTitle.trim()} #${i + 1}`
        : `Concept #${i + 1}`);
    const templateId = asTemplateId(record.template_id);
    const backgroundPath = asNonEmptyString(record.background_path);
    const faceLayerPath = asNonEmptyString(record.face_layer_path);
    const blueprint = parseBlueprint(record.blueprint, title);

    items.push({
      id,
      index: i,
      title,
      output_path: outputPath,
      preview_src: outputPath,
      ...(backgroundPath
        ? {
            background_path: backgroundPath,
            background_preview_src: backgroundPath,
          }
        : {}),
      ...(faceLayerPath
        ? {
            face_layer_path: faceLayerPath,
            face_layer_preview_src: faceLayerPath,
          }
        : {}),
      width: width > 0 ? width : defaultDims.width,
      height: height > 0 ? height : defaultDims.height,
      size_bytes: sizeBytes,
      aspect_ratio: aspectRatio,
      ...(templateId ? { template_id: templateId } : {}),
      ...(blueprint ? { blueprint } : {}),
    });
  }

  const warnings = Array.isArray(result.warnings)
    ? result.warnings.filter((w): w is string => typeof w === "string")
    : [];

  return {
    session_id: asNonEmptyString(result.session_id),
    items,
    used_vlm_fallback:
      result.used_vlm_fallback === true ||
      warnings.includes("vlm_missing_heuristic_fallback"),
    warnings,
  };
}
