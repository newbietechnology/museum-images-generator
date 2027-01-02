import type { MaskRect, MaskStroke, MaskToolMode } from "./erase";

/**
 * Shared TypeScript types and constants for the `/thumbnail` 6-screen Paper flow
 * (`process 1`–`4`, `result`, `Edit`), `16:9`/`9:16` composer templates, and
 * `Edit` selection controls.
 */

export type ThumbnailWizardStep =
  | "url"
  | "face"
  | "instructions"
  | "analyzing";

export type ThumbnailFlowStep = ThumbnailWizardStep | "result" | "edit";

export type ThumbnailAspectRatio = "16:9" | "9:16";

export type ThumbnailTemplateId =
  | "classic_hook"
  | "face_reaction"
  | "minimal_bold"
  | "split_comparison"
  | "reaction_focus"
  | "shorts_spotlight";

export interface ThumbnailDimensions {
  readonly width: number;
  readonly height: number;
}

export interface NormalizedRect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

export interface SafeMarginPct {
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
  readonly left: number;
}

export interface ThumbnailTemplateSpec {
  readonly id: ThumbnailTemplateId;
  readonly aspectRatio: ThumbnailAspectRatio;
  readonly width: number;
  readonly height: number;
  readonly safeMarginPct: SafeMarginPct;
  readonly headlineRect: NormalizedRect;
  readonly faceRect: NormalizedRect;
  readonly supportsSubjectBehindText: boolean;
  readonly backgroundFocus?: { readonly x: number; readonly y: number };
  readonly focusRect?: NormalizedRect;
  readonly splitDivider?: boolean;
  readonly defaultPillBg?: string | null;
}

export type YoutubeUrlInvalidReason =
  | "empty"
  | "invalid_url"
  | "unsupported_host"
  | "missing_video_id";

export type YoutubeUrlValidationResult =
  | {
      readonly valid: true;
      readonly videoId: string;
      readonly normalizedUrl: string;
      readonly isShorts: boolean;
    }
  | {
      readonly valid: false;
      readonly reason: YoutubeUrlInvalidReason;
    };

export type ExportSizeStatus = "ok" | "near_limit" | "over_limit";

export interface ExportSizeEvaluation {
  readonly bytes: number;
  readonly maxBytes: number;
  readonly ratio: number;
  readonly status: ExportSizeStatus;
  readonly requiresJpegOptimization: boolean;
}

export type DeleteObjectDisabledReason = "busy" | "model_missing" | "empty_mask";
export type RemoveBgDisabledReason = "busy" | "model_missing";

export interface EditSelectionActionContext {
  readonly maskCoverage: number;
  readonly hasInpaintModel: boolean;
  readonly hasRemoveBgModel: boolean;
  readonly busy?: boolean;
}

export interface EditSelectionActionState {
  readonly canDeleteObject: boolean;
  readonly deleteDisabledReason: DeleteObjectDisabledReason | null;
  readonly canRemoveBg: boolean;
  readonly removeBgDisabledReason: RemoveBgDisabledReason | null;
}

export type ThumbnailComposerToolMode =
  | "select"
  | MaskToolMode
  | "marquee"
  | "hand";

export type ThumbnailSelectableObject = "headline" | "face" | "subject";

export interface ThumbnailSubjectTransform {
  readonly x: number;
  readonly y: number;
  readonly scale: number;
}

export type ThumbnailEditToolMode = ThumbnailComposerToolMode;

export type YtThumbnailQuality = "maxres" | "sd" | "hq" | "mq";

export interface YtChapter {
  readonly title: string;
  readonly start_time_sec: number;
  readonly end_time_sec: number;
}

export interface YtThumbnailVariant {
  readonly quality: YtThumbnailQuality;
  readonly url: string;
  readonly width: number | null;
  readonly height: number | null;
}

export interface YtMetadata {
  readonly id: string;
  readonly title: string;
  readonly description: string;
  readonly duration_sec: number;
  readonly chapters: YtChapter[];
  readonly captions_available: boolean;
  readonly caption_languages: string[];
  readonly thumbnails: YtThumbnailVariant[];
}

export type ThumbnailVideoSourceMode = "youtube" | "local";

export interface LocalVideoSession {
  readonly session_id: string;
  readonly staged_video_path: string;
  readonly duration_sec: number;
  readonly width: number;
  readonly height: number;
  readonly codec: string;
  readonly file_name: string;
}

export interface TimelineTake {
  readonly take_id: string;
  readonly timestamp_sec: number;
  readonly preview_path: string;
  readonly preview_src?: string;
}

export type ThumbnailAnalyzeStage =
  | "staging_video"
  | "downloading_video"
  | "scanning_frames"
  | "extracting_context"
  | "scoring_frames"
  | "analyzing_vlm"
  | "harmonizing_face"
  | "rendering_variants";

export interface ThumbnailFaceFile {
  readonly path: string;
  readonly name: string;
  readonly previewSrc: string;
  readonly width?: number;
  readonly height?: number;
  readonly sizeBytes?: number;
}

export interface ThumbnailAnalyzeOptions {
  readonly url?: string | null;
  readonly session_id?: string | null;
  readonly local_video_path?: string | null;
  readonly manual_take_timestamps?: readonly number[];
  readonly face_path: string | null;
  readonly instructions: string;
  readonly output_count: number;
  readonly metadata?: YtMetadata | null;
}

export type YtBlueprintTemplateId =
  | "bold_left"
  | "bold_right"
  | "split_reaction"
  | "center_drama";

export type YtBlueprintFacePlacement = "left" | "right" | "none";

export type YtColorGrade =
  | "vibrant"
  | "cinematic_warm"
  | "high_contrast"
  | "cool_tech";

export interface YtThumbnailBlueprint {
  readonly frame_index: number;
  readonly headline: string;
  readonly template_id: YtBlueprintTemplateId;
  readonly face_placement: YtBlueprintFacePlacement;
  readonly color_grade: YtColorGrade;
  readonly accent_hex: string;
}

export interface ThumbnailAiEditOptions {
  readonly sessionId: string | null;
  readonly blueprint: YtThumbnailBlueprint;
  readonly previewPath: string;
  readonly sourceFramePath?: string | null;
  readonly instruction: string;
  readonly aspectRatio: ThumbnailAspectRatio;
  readonly language: string;
  readonly hasCustomFace: boolean;
  readonly maskPngBase64?: string | null;
  readonly maskBounds?: MaskRect | null;
  readonly generativeMode?: boolean;
}

export interface ThumbnailAiEditResult {
  readonly blueprint: YtThumbnailBlueprint;
  readonly output_path: string | null;
  readonly width: number;
  readonly height: number;
  readonly size_bytes: number;
  readonly model_id: string | null;
  readonly used_cpu_fallback: boolean;
  readonly used_generative_mode: boolean;
  readonly warnings: string[];
}

export type ThumbnailDisplayFont =
  | "Inter Variable"
  | "Impact"
  | "Arial Black"
  | "Georgia"
  | "Trebuchet MS";

export type ThumbnailTextAlign = "left" | "center" | "right";

export type ThumbnailExportFormat = "jpg" | "png";

export interface CoverCropRect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly scale: number;
}

export interface ThumbnailHeadlineLayer {
  readonly text: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly fontSize: number;
  readonly fontFamily: ThumbnailDisplayFont;
  readonly fill: string;
  readonly stroke: string;
  readonly strokeWidth: number;
  readonly shadowBlur: number;
  readonly align: ThumbnailTextAlign;
  readonly uppercase: boolean;
  readonly pillBg: string | null;
  readonly behindSubject: boolean;
}

export interface ThumbnailFaceLayerState {
  readonly path: string | null;
  readonly src: string;
  readonly visible: boolean;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly scale: number;
  readonly flipX: boolean;
  readonly rimLightStrength: number;
}

export interface ThumbnailColorAdjustments {
  readonly grade: YtColorGrade;
  readonly brightness: number;
  readonly contrast: number;
}

export interface ThumbnailComposerSnapshot {
  readonly backgroundPath: string;
  readonly backgroundSrc: string;
  readonly backgroundWidth: number;
  readonly backgroundHeight: number;
  readonly subjectPath: string | null;
  readonly subjectSrc: string | null;
  readonly subjectVisible: boolean;
  readonly subjectTransform?: ThumbnailSubjectTransform;
  readonly aspectRatio: ThumbnailAspectRatio;
  readonly templateId: ThumbnailTemplateId;
  readonly headline: ThumbnailHeadlineLayer;
  readonly faceLayer: ThumbnailFaceLayerState | null;
  readonly colorAdjustments: ThumbnailColorAdjustments;
  readonly blueprint: YtThumbnailBlueprint;
  readonly strokes: readonly MaskStroke[];
  readonly passIndex: number;
}

export interface ThumbnailComposerHistory {
  readonly entries: readonly ThumbnailComposerSnapshot[];
  readonly index: number;
}

export interface ThumbnailExportArtifact {
  readonly dataUrl: string;
  readonly format: ThumbnailExportFormat;
  readonly width: number;
  readonly height: number;
  readonly estimatedBytes: number;
}

export interface ThumbnailResultItem {
  readonly id: string;
  readonly index: number;
  readonly title: string;
  readonly output_path: string;
  readonly preview_src: string;
  readonly background_path?: string;
  readonly background_preview_src?: string;
  readonly face_layer_path?: string;
  readonly face_layer_preview_src?: string;
  readonly width: number;
  readonly height: number;
  readonly size_bytes: number;
  readonly aspect_ratio: ThumbnailAspectRatio;
  readonly template_id?: ThumbnailTemplateId;
  readonly blueprint?: YtThumbnailBlueprint;
}

export interface ThumbnailAnalyzeJobResult {
  readonly session_id: string | null;
  readonly items: ThumbnailResultItem[];
  readonly used_vlm_fallback: boolean;
  readonly warnings: string[];
}

export const THUMBNAIL_MIN_COUNT = 1;
export const THUMBNAIL_MAX_COUNT = 10;
export const THUMBNAIL_DEFAULT_COUNT = 5;
export const THUMBNAIL_MAX_TIMELINE_TAKES = 6;

export const THUMBNAIL_LOCAL_VIDEO_EXTENSIONS: readonly string[] = [
  "mp4",
  "mkv",
  "webm",
  "mov",
] as const;

export const THUMBNAIL_LOCAL_VIDEO_FORMAT_LABELS = "MP4, MKV, WebM, MOV" as const;

export const THUMBNAIL_FACE_EXTENSIONS: readonly string[] = [
  "jpg",
  "jpeg",
  "png",
  "webp",
] as const;

export const THUMBNAIL_FACE_FORMAT_LABELS = "JPEG, PNG, WebP" as const;

export const THUMBNAIL_MAX_EXPORT_BYTES = 2 * 1024 * 1024;
export const THUMBNAIL_NEAR_LIMIT_RATIO = 0.9;

export const THUMBNAIL_ASPECT_RATIOS: readonly ThumbnailAspectRatio[] = [
  "16:9",
  "9:16",
] as const;

export const THUMBNAIL_DIMENSIONS: Readonly<
  Record<ThumbnailAspectRatio, ThumbnailDimensions>
> = {
  "16:9": { width: 1280, height: 720 },
  "9:16": { width: 720, height: 1280 },
};

export const THUMBNAIL_WIZARD_STEPS: readonly ThumbnailWizardStep[] = [
  "url",
  "face",
  "instructions",
  "analyzing",
] as const;
