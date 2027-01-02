import {
  getImageInfo,
  isIpcAppError,
  pickFilesDialog,
  pickSaveFileDialog,
  resolveAppError,
  revealInExplorer,
  saveImages,
  toAssetSrc,
  ytGenerateVideoTitles,
} from "$lib/ipc";
import { getLocale } from "$lib/paraglide/runtime";
import { jobsStore } from "$lib/stores/jobs.svelte";
import { modelsStore } from "$lib/stores/models.svelte";
import { runtimesStore } from "$lib/stores/runtimes.svelte";
import { settingsStore } from "$lib/stores/settings.svelte";
import type { MaskExportResult, MaskStroke } from "$lib/types/erase";
import {
  isTerminalJobStatus,
  type IpcError,
  type JobProgressEvent,
  type SaveImagesResult,
} from "$lib/types/ipc";
import {
  THUMBNAIL_MAX_EXPORT_BYTES,
  type ExportSizeEvaluation,
  type ThumbnailAspectRatio,
  type ThumbnailColorAdjustments,
  type ThumbnailComposerHistory,
  type ThumbnailComposerSnapshot,
  type ThumbnailComposerToolMode,
  type ThumbnailExportArtifact,
  type ThumbnailExportFormat,
  type ThumbnailFaceFile,
  type ThumbnailFaceLayerState,
  type ThumbnailHeadlineLayer,
  type ThumbnailResultItem,
  type ThumbnailSelectableObject,
  type ThumbnailSubjectTransform,
  type ThumbnailTemplateId,
  type YtColorGrade,
} from "$lib/types/thumbnail";
import { getSelectableRuntimes } from "$lib/utils/runtimes";
import {
  MASK_BRUSH_DEFAULT_PX,
  buildInpaintJobOptions,
  clampBrushSize,
  createDefaultEraseOptions,
  parseEraseItemResult,
} from "$lib/utils/maskEditor";
import {
  buildRemoveBgJobOptions,
  createDefaultRemoveBgOptions,
  parseRemoveBgBatchResult,
} from "$lib/utils/removeBg";
import {
  buildThumbnailAiEditPayload,
  evaluateExportSizeStatus,
  getDefaultTemplateForRatio,
  getThumbnailDimensions,
  isSupportedFaceFile,
  mapBlueprintTemplateToComposerTemplate,
  parseThumbnailAiEditResult,
} from "$lib/utils/thumbnail";
import {
  THUMBNAIL_COLOR_GRADE_DEFAULTS,
  applyTemplateToSnapshot,
  canRedoComposer,
  canUndoComposer,
  createComposerHistory,
  createInitialComposerSnapshot,
  getActiveComposerSnapshot,
  pushComposerSnapshot,
  redoComposerHistory,
  stripDataUrlPrefix,
  undoComposerHistory,
} from "$lib/utils/thumbnailComposer";

export type ComposerOperationKind = "ai_edit" | "inpaint" | "remove_bg";
export type AiEditNoticeKind = "generative_unavailable";
export type RemoveBgTarget = "background" | "face" | "subject";

export interface UseThumbnailComposerParams {
  getItem: () => ThumbnailResultItem;
  getSessionId: () => string | null;
  getUploadedFace: () => ThumbnailFaceFile | null;
  onResultUpdated?: (
    itemId: string,
    patch: Partial<ThumbnailResultItem>,
  ) => void;
}

export function useThumbnailComposer(params: UseThumbnailComposerParams) {
  let history = $state<ThumbnailComposerHistory>(
    createComposerHistory(
      createInitialComposerSnapshot(params.getItem(), params.getUploadedFace()),
    ),
  );
  let lastItemId = params.getItem().id;

  let toolMode = $state<ThumbnailComposerToolMode>("brush");
  let selectedObject = $state<ThumbnailSelectableObject | null>(null);
  let brushSize = $state<number>(MASK_BRUSH_DEFAULT_PX);
  let maskCoverage = $state<number>(0);

  let aiPrompt = $state("");
  let activeOperation = $state<ComposerOperationKind | null>(null);
  let activeJobId = $state<string | null>(null);
  let cancelling = $state(false);
  let operationError = $state<IpcError | null>(null);
  let aiEditNotice = $state<AiEditNoticeKind | null>(null);
  let lastAiEditHadMask = false;
  let activeRemoveBgTarget: RemoveBgTarget = "background";

  let titlesDialogOpen = $state(false);
  let titles = $state<string[]>([]);
  let isGeneratingTitles = $state(false);
  let titlesError = $state<IpcError | null>(null);
  let copiedTitleIndex = $state<number | null>(null);

  let exportFormat = $state<ThumbnailExportFormat>("jpg");
  let estimatedExportBytes = $state<number>(params.getItem().size_bytes);
  let isExporting = $state(false);
  let lastSaveResult = $state<SaveImagesResult | null>(null);
  let exportError = $state<IpcError | null>(null);
  let savedHistoryIndex = $state<number>(0);

  let lastHandledJobKey: string | null = null;
  let previewRequestSeq = 0;

  // Resolve an image path through `get_image_info` ($APPCACHE/previews/) so WebView2's
  // assetProtocol scope (`$APPCACHE/**`, `$APPDATA/**`) can load files written outside app cache.
  async function resolveScopedPreviewSrc(filePath: string): Promise<string> {
    try {
      const info = await getImageInfo(filePath);
      if (info?.preview_path) {
        return toAssetSrc(info.preview_path);
      }
    } catch {
      // Fall back to direct asset URL when preview probing is unavailable.
    }
    return toAssetSrc(filePath);
  }

  // Reset composer state cleanly when switching to a different result card.
  $effect(() => {
    const item = params.getItem();
    if (item.id === lastItemId) {
      return;
    }
    lastItemId = item.id;
    history = createComposerHistory(
      createInitialComposerSnapshot(item, params.getUploadedFace()),
    );
    maskCoverage = 0;
    selectedObject = null;
    aiPrompt = "";
    activeOperation = null;
    activeJobId = null;
    cancelling = false;
    operationError = null;
    aiEditNotice = null;
    lastAiEditHadMask = false;
    activeRemoveBgTarget = "background";
    titles = [];
    titlesError = null;
    exportError = null;
    lastSaveResult = null;
    savedHistoryIndex = 0;
    estimatedExportBytes = item.size_bytes;
    lastHandledJobKey = null;
    previewRequestSeq += 1;
  });

  const snapshot = $derived<ThumbnailComposerSnapshot>(
    getActiveComposerSnapshot(history),
  );

  const canUndo = $derived<boolean>(canUndoComposer(history));
  const canRedo = $derived<boolean>(canRedoComposer(history));
  const hasUnsavedChanges = $derived<boolean>(
    history.index !== savedHistoryIndex || snapshot.strokes.length > 0,
  );

  const hasVlmModel = $derived<boolean>(
    modelsStore.isFeatureReady("yt_context_vlm"),
  );
  // Mirror Rust SdRuntimeCore::is_available: requires BOTH yt_generative GGUF AND stable_diffusion runtime.
  const hasGenerativeModel = $derived<boolean>(
    modelsStore.isFeatureReady("yt_generative") &&
    getSelectableRuntimes(runtimesStore.runtimes, "stable_diffusion").length >
    0,
  );
  const hasInpaintModel = $derived<boolean>(
    modelsStore.isFeatureReady("erase_object"),
  );
  const hasRemoveBgModel = $derived<boolean>(
    modelsStore.isFeatureReady("remove_bg"),
  );

  const activeJob = $derived<JobProgressEvent | undefined>(
    activeJobId ? jobsStore.getJob(activeJobId) : undefined,
  );

  const isBusy = $derived<boolean>(
    activeOperation !== null ||
    (activeJob !== undefined && !isTerminalJobStatus(activeJob.status)),
  );

  const exportSizeEval = $derived<ExportSizeEvaluation>(
    evaluateExportSizeStatus(estimatedExportBytes),
  );

  // Watch active background job (ai_edit, inpaint, remove_bg) and commit non-destructive snapshot.
  $effect(() => {
    const job = activeJob;
    if (!job || !isTerminalJobStatus(job.status)) {
      return;
    }

    const handledKey = `${job.job_id}:${job.status}`;
    if (lastHandledJobKey === handledKey) {
      return;
    }
    lastHandledJobKey = handledKey;
    const op = activeOperation;
    const removeBgTarget = activeRemoveBgTarget;
    activeOperation = null;
    activeRemoveBgTarget = "background";
    cancelling = false;

    if (job.status === "cancelled") {
      return;
    }

    if (job.status === "failed") {
      operationError = resolveAppError(
        job.error_code ?? "ErrUnknown",
        job.error_message ?? undefined,
      );
      return;
    }

    if (op === "ai_edit") {
      const hadMask = lastAiEditHadMask;
      lastAiEditHadMask = false;
      const parsed = parseThumbnailAiEditResult(job.result);
      if (!parsed) {
        operationError = resolveAppError("ErrUnknown");
        return;
      }

      const generativeFallback =
        hadMask &&
        (!parsed.used_generative_mode ||
          parsed.warnings.includes("generative_mode_unavailable_fallback"));

      let baseSnap = snapshot;
      if (parsed.blueprint.template_id !== snapshot.blueprint.template_id) {
        const mappedTemplate = mapBlueprintTemplateToComposerTemplate(
          parsed.blueprint.template_id,
          snapshot.aspectRatio,
        );
        baseSnap = applyTemplateToSnapshot(
          snapshot,
          snapshot.aspectRatio,
          mappedTemplate,
        );
      }

      const nextBgPath = parsed.output_path ?? baseSnap.backgroundPath;
      const nextBgSrc = parsed.output_path
        ? toAssetSrc(parsed.output_path)
        : baseSnap.backgroundSrc;
      const nextGrade = parsed.blueprint.color_grade;
      const gradeDefaults = THUMBNAIL_COLOR_GRADE_DEFAULTS[nextGrade];

      pushSnapshot({
        ...baseSnap,
        backgroundPath: nextBgPath,
        backgroundSrc: nextBgSrc,
        backgroundWidth: parsed.width || baseSnap.backgroundWidth,
        backgroundHeight: parsed.height || baseSnap.backgroundHeight,
        // Hide stale subject cutout when generative pixels updated BackgroundLayer.
        subjectVisible: parsed.used_generative_mode
          ? false
          : baseSnap.subjectVisible,
        blueprint: parsed.blueprint,
        headline: {
          ...baseSnap.headline,
          text: parsed.blueprint.headline || baseSnap.headline.text,
          pillBg: baseSnap.headline.pillBg
            ? parsed.blueprint.accent_hex || baseSnap.headline.pillBg
            : null,
        },
        colorAdjustments: {
          grade: nextGrade,
          brightness: gradeDefaults.brightness,
          contrast: gradeDefaults.contrast,
        },
        strokes: generativeFallback ? snapshot.strokes : [],
        passIndex: snapshot.passIndex + 1,
      });
      if (parsed.size_bytes > 0) {
        estimatedExportBytes = parsed.size_bytes;
      }
      if (generativeFallback) {
        aiEditNotice = "generative_unavailable";
      } else {
        maskCoverage = 0;
        aiPrompt = "";
        aiEditNotice = null;
      }
      return;
    }

    if (op === "inpaint") {
      const parsed = parseEraseItemResult(job.result);
      if (!parsed?.output_path) {
        operationError = resolveAppError("ErrUnknown");
        return;
      }
      const outputPath = parsed.output_path;
      const expectedItemId = lastItemId;
      const seq = ++previewRequestSeq;
      activeOperation = "inpaint";
      void resolveScopedPreviewSrc(outputPath)
        .then((scopedSrc) => {
          if (seq !== previewRequestSeq || lastItemId !== expectedItemId) {
            return;
          }
          pushSnapshot({
            ...snapshot,
            backgroundPath: outputPath,
            backgroundSrc: scopedSrc,
            backgroundWidth:
              parsed.width > 0 ? parsed.width : snapshot.backgroundWidth,
            backgroundHeight:
              parsed.height > 0 ? parsed.height : snapshot.backgroundHeight,
            strokes: [],
            passIndex: snapshot.passIndex + 1,
          });
          maskCoverage = 0;
        })
        .finally(() => {
          if (seq === previewRequestSeq && activeOperation === "inpaint") {
            activeOperation = null;
          }
        });
      return;
    }

    if (op === "remove_bg") {
      const batch = parseRemoveBgBatchResult(job.result);
      const first = batch?.items.find((entry) => Boolean(entry.output_path));
      if (!first?.output_path) {
        operationError = resolveAppError("ErrUnknown");
        return;
      }
      const outputPath = first.output_path;
      const expectedItemId = lastItemId;
      const seq = ++previewRequestSeq;
      activeOperation = "remove_bg";
      void resolveScopedPreviewSrc(outputPath)
        .then((nextSrc) => {
          if (seq !== previewRequestSeq || lastItemId !== expectedItemId) {
            return;
          }
          if (removeBgTarget === "face" && snapshot.faceLayer) {
            pushSnapshot({
              ...snapshot,
              faceLayer: {
                ...snapshot.faceLayer,
                path: outputPath,
                src: nextSrc,
                visible: true,
              },
              passIndex: snapshot.passIndex + 1,
            });
            return;
          }
          pushSnapshot({
            ...snapshot,
            subjectPath: outputPath,
            subjectSrc: nextSrc,
            subjectVisible: true,
            strokes: removeBgTarget === "background" ? [] : snapshot.strokes,
            passIndex: snapshot.passIndex + 1,
          });
          if (removeBgTarget === "background") {
            maskCoverage = 0;
          }
        })
        .finally(() => {
          if (seq === previewRequestSeq && activeOperation === "remove_bg") {
            activeOperation = null;
          }
        });
    }
  });

  function pushSnapshot(next: ThumbnailComposerSnapshot): void {
    history = pushComposerSnapshot(history, next);
    operationError = null;
    lastSaveResult = null;
  }

  function setToolMode(mode: ThumbnailComposerToolMode): void {
    toolMode = mode;
    if (mode !== "select") {
      selectedObject = null;
    }
  }

  function selectObject(target: ThumbnailSelectableObject | null): void {
    if (isBusy) {
      return;
    }
    selectedObject = target;
  }

  function updateSubjectTransform(
    patch: Partial<ThumbnailSubjectTransform>,
  ): void {
    if (!snapshot.subjectSrc) {
      return;
    }
    const prev = snapshot.subjectTransform ?? { x: 0, y: 0, scale: 1 };
    pushSnapshot({
      ...snapshot,
      subjectTransform: {
        x: patch.x ?? prev.x,
        y: patch.y ?? prev.y,
        scale:
          patch.scale !== undefined
            ? Math.min(3, Math.max(0.25, patch.scale))
            : prev.scale,
      },
    });
  }

  function deleteSelectedObject(): void {
    if (isBusy || !selectedObject) {
      return;
    }
    const target = selectedObject;
    selectedObject = null;
    if (target === "headline") {
      updateHeadline({ text: "" });
    } else if (target === "face") {
      updateFaceLayer({ visible: false });
    } else if (target === "subject") {
      toggleSubjectLayer(false);
    }
  }

  function setBrushSize(size: number): void {
    brushSize = clampBrushSize(size);
  }

  function setMaskCoverage(ratio: number): void {
    maskCoverage = Number.isFinite(ratio) && ratio > 0 ? ratio : 0;
  }

  function commitStroke(stroke: MaskStroke): void {
    pushSnapshot({
      ...snapshot,
      strokes: [...snapshot.strokes, stroke],
    });
  }

  function clearMask(): void {
    if (snapshot.strokes.length === 0) {
      return;
    }
    pushSnapshot({
      ...snapshot,
      strokes: [],
    });
    maskCoverage = 0;
  }

  function undo(): void {
    if (!canUndo || isBusy) {
      return;
    }
    history = undoComposerHistory(history);
    if (getActiveComposerSnapshot(history).strokes.length === 0) {
      maskCoverage = 0;
    }
  }

  function redo(): void {
    if (!canRedo || isBusy) {
      return;
    }
    history = redoComposerHistory(history);
  }

  function setAspectRatio(ratio: ThumbnailAspectRatio): void {
    if (isBusy || ratio === snapshot.aspectRatio) {
      return;
    }
    const defaultTpl = getDefaultTemplateForRatio(ratio).id;
    pushSnapshot(applyTemplateToSnapshot(snapshot, ratio, defaultTpl));
    maskCoverage = 0;
  }

  function setTemplate(templateId: ThumbnailTemplateId): void {
    if (isBusy || templateId === snapshot.templateId) {
      return;
    }
    pushSnapshot(
      applyTemplateToSnapshot(snapshot, snapshot.aspectRatio, templateId),
    );
    maskCoverage = 0;
  }

  function updateHeadline(patch: Partial<ThumbnailHeadlineLayer>): void {
    pushSnapshot({
      ...snapshot,
      headline: {
        ...snapshot.headline,
        ...patch,
      },
      blueprint:
        typeof patch.text === "string"
          ? { ...snapshot.blueprint, headline: patch.text }
          : snapshot.blueprint,
    });
  }

  function updateFaceLayer(patch: Partial<ThumbnailFaceLayerState>): void {
    if (!snapshot.faceLayer) {
      return;
    }
    pushSnapshot({
      ...snapshot,
      faceLayer: {
        ...snapshot.faceLayer,
        ...patch,
      },
    });
  }

  function toggleSubjectLayer(visible: boolean): void {
    if (!snapshot.subjectSrc) {
      return;
    }
    pushSnapshot({
      ...snapshot,
      subjectVisible: visible,
    });
  }

  function setColorGrade(grade: YtColorGrade): void {
    const preset = THUMBNAIL_COLOR_GRADE_DEFAULTS[grade];
    pushSnapshot({
      ...snapshot,
      colorAdjustments: {
        grade,
        brightness: preset.brightness,
        contrast: preset.contrast,
      },
      blueprint: {
        ...snapshot.blueprint,
        color_grade: grade,
      },
    });
  }

  function updateColorAdjustments(
    patch: Partial<ThumbnailColorAdjustments>,
  ): void {
    pushSnapshot({
      ...snapshot,
      colorAdjustments: {
        ...snapshot.colorAdjustments,
        ...patch,
      },
    });
  }

  async function replaceFaceFile(): Promise<void> {
    if (isBusy) {
      return;
    }
    const picked = await pickFilesDialog({
      multiple: false,
      extensions: ["jpg", "jpeg", "png", "webp"],
      filterName: "Face Image",
    });
    const path = picked.find((entry) => isSupportedFaceFile(entry));
    if (!path) {
      return;
    }
    const expectedItemId = lastItemId;
    const seq = ++previewRequestSeq;
    const nextSrc = await resolveScopedPreviewSrc(path);
    if (seq !== previewRequestSeq || lastItemId !== expectedItemId) {
      return;
    }
    const dims = getThumbnailDimensions(snapshot.aspectRatio);
    const existing = snapshot.faceLayer;
    pushSnapshot({
      ...snapshot,
      faceLayer: existing
        ? { ...existing, path, src: nextSrc, visible: true }
        : {
            path,
            src: nextSrc,
            visible: true,
            x: Math.round(dims.width * 0.56),
            y: Math.round(dims.height * 0.1),
            width: Math.round(dims.width * 0.38),
            height: Math.round(dims.height * 0.84),
            scale: 1,
            flipX: false,
            rimLightStrength: 0.25,
          },
    });
  }

  async function runAiEdit(mask?: MaskExportResult): Promise<boolean> {
    const trimmed = aiPrompt.trim();
    const hasMask = Boolean(mask && !mask.isEmpty && mask.dataUrl);
    if (!trimmed || isBusy || (!hasVlmModel && !hasGenerativeModel)) {
      return false;
    }

    operationError = null;
    aiEditNotice = null;
    lastHandledJobKey = null;
    lastAiEditHadMask = hasMask;
    activeOperation = "ai_edit";

    const payload = buildThumbnailAiEditPayload({
      sessionId: params.getSessionId(),
      blueprint: snapshot.blueprint,
      previewPath: snapshot.backgroundPath,
      sourceFramePath: snapshot.backgroundPath,
      instruction: trimmed,
      aspectRatio: snapshot.aspectRatio,
      language: getLocale(),
      hasCustomFace: Boolean(snapshot.faceLayer?.visible),
      maskPngBase64: hasMask ? mask?.dataUrl : null,
      maskBounds: hasMask ? (mask?.bounds ?? null) : null,
      generativeMode: hasGenerativeModel && (hasMask || !hasVlmModel),
    });

    try {
      const handle = await jobsStore.enqueue("yt_analyze", payload);
      activeJobId = handle.job_id;
      return true;
    } catch (err) {
      activeOperation = null;
      lastAiEditHadMask = false;
      operationError = isIpcAppError(err)
        ? err
        : resolveAppError("ErrUnknown", err instanceof Error ? err.message : null);
      return false;
    }
  }

  async function runDeleteObject(mask: MaskExportResult): Promise<boolean> {
    if (isBusy || !hasInpaintModel || mask.isEmpty || !mask.dataUrl) {
      return false;
    }

    operationError = null;
    lastHandledJobKey = null;
    activeOperation = "inpaint";

    const defaultInpaint = modelsStore.getDefaultModel("erase_object");
    const eraseOpts = createDefaultEraseOptions();
    const options = buildInpaintJobOptions(
      {
        ...eraseOpts,
        model_id: defaultInpaint?.id ?? null,
        output_format: "png",
      },
      mask.dataUrl,
    );

    try {
      const handle = await jobsStore.enqueue("inpaint", {
        inputs: [snapshot.backgroundPath],
        options,
      });
      activeJobId = handle.job_id;
      return true;
    } catch (err) {
      activeOperation = null;
      operationError = isIpcAppError(err)
        ? err
        : resolveAppError("ErrUnknown", err instanceof Error ? err.message : null);
      return false;
    }
  }

  async function runRemoveBg(target?: RemoveBgTarget): Promise<boolean> {
    if (isBusy || !hasRemoveBgModel) {
      return false;
    }

    const resolvedTarget: RemoveBgTarget =
      target ??
      (selectedObject === "face" && snapshot.faceLayer?.path
        ? "face"
        : selectedObject === "subject" && snapshot.subjectPath
          ? "subject"
          : "background");

    const inputPath =
      resolvedTarget === "face"
        ? (snapshot.faceLayer?.path ?? null)
        : resolvedTarget === "subject"
          ? snapshot.subjectPath
          : snapshot.backgroundPath;
    if (!inputPath) {
      return false;
    }

    operationError = null;
    lastHandledJobKey = null;
    activeOperation = "remove_bg";
    activeRemoveBgTarget = resolvedTarget;

    const defaultRmBg = modelsStore.getDefaultModel("remove_bg");
    const baseOpts = createDefaultRemoveBgOptions();
    const options = buildRemoveBgJobOptions(
      {
        ...baseOpts,
        output_format: "png",
      },
      settingsStore.settings.output,
      defaultRmBg?.id ?? null,
    );

    try {
      const handle = await jobsStore.enqueue("remove_bg", {
        inputs: [inputPath],
        options,
      });
      activeJobId = handle.job_id;
      return true;
    } catch (err) {
      activeOperation = null;
      activeRemoveBgTarget = "background";
      operationError = isIpcAppError(err)
        ? err
        : resolveAppError("ErrUnknown", err instanceof Error ? err.message : null);
      return false;
    }
  }

  async function cancelActiveOperation(): Promise<void> {
    if (!activeJobId || cancelling) {
      return;
    }
    cancelling = true;
    try {
      await jobsStore.cancel(activeJobId);
    } catch {
      cancelling = false;
    }
  }

  async function generateTitles(): Promise<string[]> {
    titlesDialogOpen = true;
    titlesError = null;
    copiedTitleIndex = null;

    const sessionId = params.getSessionId();
    if (!sessionId) {
      titles = [];
      return [];
    }

    isGeneratingTitles = true;
    try {
      const headline = snapshot.headline.text.trim() || params.getItem().title;
      const generated = await ytGenerateVideoTitles(
        sessionId,
        headline,
        getLocale(),
      );
      titles = generated;
      return generated;
    } catch (err) {
      titlesError = isIpcAppError(err)
        ? err
        : resolveAppError("ErrUnknown", err instanceof Error ? err.message : null);
      return [];
    } finally {
      isGeneratingTitles = false;
    }
  }

  async function copyGeneratedTitle(index: number): Promise<void> {
    const value = titles[index];
    if (!value) {
      return;
    }
    try {
      await navigator.clipboard?.writeText(value);
      copiedTitleIndex = index;
    } catch {
      // Clipboard unavailable in restricted test environments.
    }
  }

  function applyGeneratedTitle(title: string): void {
    const trimmed = title.trim();
    if (!trimmed) {
      return;
    }
    updateHeadline({ text: trimmed });
    titlesDialogOpen = false;
  }

  function setExportFormat(format: ThumbnailExportFormat): void {
    exportFormat = format;
    exportError = null;
  }

  function updateEstimatedExportBytes(bytes: number): void {
    estimatedExportBytes = Number.isFinite(bytes) && bytes > 0 ? bytes : 0;
  }

  async function saveExport(
    artifact: ThumbnailExportArtifact,
    forceAutoOptimizeJpeg = false,
  ): Promise<SaveImagesResult | null> {
    if (isExporting) {
      return null;
    }

    exportError = null;
    estimatedExportBytes = artifact.estimatedBytes;

    const useAutoJpeg = forceAutoOptimizeJpeg || artifact.format === "jpg";
    if (
      !useAutoJpeg &&
      evaluateExportSizeStatus(artifact.estimatedBytes).requiresJpegOptimization
    ) {
      exportError = resolveAppError("ErrValidation");
      return null;
    }

    const item = params.getItem();
    const ext = useAutoJpeg ? "jpg" : "png";
    const ratioTag = snapshot.aspectRatio === "9:16" ? "9x16" : "16x9";
    const destinationPath = await pickSaveFileDialog({
      defaultPath: `thumbnail-${item.index + 1}-${ratioTag}.${ext}`,
      extensions: useAutoJpeg ? ["jpg", "jpeg"] : ["png", "jpg"],
    });
    if (!destinationPath) {
      return null;
    }

    isExporting = true;
    try {
      const saved = await saveImages({
        mode: "base64_file",
        data_base64: stripDataUrlPrefix(artifact.dataUrl),
        destination_path: destinationPath,
        max_bytes: THUMBNAIL_MAX_EXPORT_BYTES,
        auto_optimize_jpeg: useAutoJpeg,
      });

      if (saved.saved_count === 0 && saved.failures.length > 0) {
        exportError = resolveAppError(
          saved.failures[0].error_code,
          saved.failures[0].message,
        );
      } else {
        lastSaveResult = saved;
        savedHistoryIndex = history.index;
        const savedPath = saved.saved_paths[0] ?? saved.destination;
        const dims = getThumbnailDimensions(snapshot.aspectRatio);
        params.onResultUpdated?.(item.id, {
          title: snapshot.headline.text.trim() || item.title,
          output_path: savedPath,
          preview_src: toAssetSrc(savedPath),
          width: dims.width,
          height: dims.height,
          aspect_ratio: snapshot.aspectRatio,
          template_id: snapshot.templateId,
          blueprint: snapshot.blueprint,
        });
      }
      return saved;
    } catch (err) {
      exportError = isIpcAppError(err)
        ? err
        : resolveAppError(
          "ErrOutputNotWritable",
          err instanceof Error ? err.message : null,
        );
      return null;
    } finally {
      isExporting = false;
    }
  }

  async function revealSavedPath(path: string): Promise<void> {
    try {
      await revealInExplorer(path);
    } catch {
      // Non-fatal outside Tauri runtime.
    }
  }

  return {
    get snapshot() {
      return snapshot;
    },
    get canUndo() {
      return canUndo;
    },
    get canRedo() {
      return canRedo;
    },
    get hasUnsavedChanges() {
      return hasUnsavedChanges;
    },
    get toolMode() {
      return toolMode;
    },
    get selectedObject() {
      return selectedObject;
    },
    get brushSize() {
      return brushSize;
    },
    get maskCoverage() {
      return maskCoverage;
    },
    get hasVlmModel() {
      return hasVlmModel;
    },
    get hasGenerativeModel() {
      return hasGenerativeModel;
    },
    get hasInpaintModel() {
      return hasInpaintModel;
    },
    get hasRemoveBgModel() {
      return hasRemoveBgModel;
    },
    get aiPrompt() {
      return aiPrompt;
    },
    set aiPrompt(value: string) {
      aiPrompt = value;
    },
    get activeOperation() {
      return activeOperation;
    },
    get activeJob() {
      return activeJob;
    },
    get isBusy() {
      return isBusy;
    },
    get cancelling() {
      return cancelling;
    },
    get operationError() {
      return operationError;
    },
    get aiEditNotice() {
      return aiEditNotice;
    },
    get titlesDialogOpen() {
      return titlesDialogOpen;
    },
    set titlesDialogOpen(value: boolean) {
      titlesDialogOpen = value;
    },
    get titles() {
      return titles;
    },
    get isGeneratingTitles() {
      return isGeneratingTitles;
    },
    get titlesError() {
      return titlesError;
    },
    get copiedTitleIndex() {
      return copiedTitleIndex;
    },
    get exportFormat() {
      return exportFormat;
    },
    get estimatedExportBytes() {
      return estimatedExportBytes;
    },
    get exportSizeEval() {
      return exportSizeEval;
    },
    get isExporting() {
      return isExporting;
    },
    get lastSaveResult() {
      return lastSaveResult;
    },
    get exportError() {
      return exportError;
    },
    setToolMode,
    selectObject,
    updateSubjectTransform,
    deleteSelectedObject,
    setBrushSize,
    setMaskCoverage,
    commitStroke,
    clearMask,
    undo,
    redo,
    setAspectRatio,
    setTemplate,
    updateHeadline,
    updateFaceLayer,
    toggleSubjectLayer,
    setColorGrade,
    updateColorAdjustments,
    replaceFaceFile,
    runAiEdit,
    runDeleteObject,
    runRemoveBg,
    cancelActiveOperation,
    generateTitles,
    copyGeneratedTitle,
    applyGeneratedTitle,
    setExportFormat,
    updateEstimatedExportBytes,
    saveExport,
    revealSavedPath,
  };
}
