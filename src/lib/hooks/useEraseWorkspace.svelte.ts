import {
  getImageInfo,
  isIpcAppError,
  pickFilesDialog,
  pickSaveFileDialog,
  resolveAppError,
  saveImages,
  toAssetSrc,
} from "$lib/ipc";
import * as m from "$lib/paraglide/messages";
import { jobsStore } from "$lib/stores/jobs.svelte";
import { modelsStore } from "$lib/stores/models.svelte";
import {
  DEFAULT_ERASE_MODEL_ID,
  ERASE_SUPPORTED_EXTENSIONS,
  LAMA_MODEL_ID,
  type EraseHistoryState,
  type EraseItemResult,
  type EraseOptions,
  type ErasePassSnapshot,
  type MaskExportResult,
  type MaskStroke,
  type MaskToolMode,
} from "$lib/types/erase";
import {
  isTerminalJobStatus,
  type IpcError,
  type JobProgressEvent,
  type ModelInfo,
  type SaveImagesResult,
} from "$lib/types/ipc";
import type {
  BatchQueueItem,
  WorkspaceResultSummary,
  WorkspaceSelectedFiles,
  WorkspaceStep,
} from "$lib/types/workspace";
import { filterSupportedImagePaths, getBasename } from "$lib/utils/files";
import {
  MASK_BRUSH_DEFAULT_PX,
  buildInpaintJobOptions,
  canRedoEraseHistory,
  canUndoEraseHistory,
  clampBrushSize,
  clampEraseQuality,
  clearActiveMaskStrokes,
  createDefaultEraseOptions,
  createInitialEraseHistory,
  extensionsForEraseFormat,
  getActiveEraseSnapshot,
  parseEraseItemResult,
  pushInpaintPass,
  pushMaskStroke,
  redoEraseHistory,
  undoEraseHistory,
} from "$lib/utils/maskEditor";
import { isModelInstalled } from "$lib/utils/models";

function formatResultWarnings(result: EraseItemResult): string | undefined {
  const messages: string[] = [];
  const hasCpuFallback =
    result.fallback_to_cpu ||
    result.warnings.some((w) => w.code === "cpu_fallback");

  if (hasCpuFallback) {
    messages.push(m.tools_erase_cpu_fallback_notice());
  }
  if (result.warnings.some((w) => w.code === "large_mask_for_mi_gan")) {
    messages.push(m.tools_erase_large_mask_hint());
  }
  if (result.warnings.some((w) => w.code === "animated_gif_first_frame_only")) {
    messages.push(m.tools_convert_gif_warning());
  }
  if (
    result.warnings.some((w) => w.code === "multi_page_tiff_first_page_only")
  ) {
    messages.push(m.tools_convert_tiff_warning());
  }

  return messages.length > 0 ? messages.join(" ") : undefined;
}

export function useEraseWorkspace() {
  let source = $state<BatchQueueItem | null>(null);
  let history = $state<EraseHistoryState | null>(null);
  let options = $state<EraseOptions>(createDefaultEraseOptions());
  let mode = $state<MaskToolMode>("brush");
  let brushSize = $state<number>(MASK_BRUSH_DEFAULT_PX);
  let maskCoverage = $state<number>(0);
  let hasMeasuredCoverage = $state<boolean>(false);
  let activeJobId = $state<string | null>(null);
  let cancelling = $state<boolean>(false);
  let isSaving = $state<boolean>(false);
  let saveResult = $state<SaveImagesResult | null>(null);
  let invokeError = $state<IpcError | null>(null);
  let skippedUploadCount = $state<number>(0);
  let singleImageNotice = $state<boolean>(false);
  let emptyMaskNotice = $state<boolean>(false);
  let confirmDiscardOpen = $state<boolean>(false);
  let outputPreviewSrc = $state<string | null>(null);
  let hydratedOutputPath: string | null = null;

  const featureModels = $derived<ModelInfo[]>(
    modelsStore.getModelsByFeature("erase_object"),
  );

  const installedModels = $derived<ModelInfo[]>(
    featureModels.filter((entry) => isModelInstalled(entry)),
  );

  const defaultModel = $derived<ModelInfo | undefined>(
    modelsStore.getDefaultModel("erase_object"),
  );

  const isModelReady = $derived<boolean>(
    modelsStore.isFeatureReady("erase_object"),
  );

  const isLamaInstalled = $derived<boolean>(
    installedModels.some((entry) =>
      entry.id.toLowerCase().includes(LAMA_MODEL_ID),
    ),
  );

  const requiredModelId = $derived<string>(
    defaultModel?.id ?? DEFAULT_ERASE_MODEL_ID,
  );

  const resolvedModelId = $derived.by<string>(() => {
    if (
      options.model_id &&
      installedModels.some((entry) => entry.id === options.model_id)
    ) {
      return options.model_id;
    }
    if (defaultModel && isModelInstalled(defaultModel)) {
      return defaultModel.id;
    }
    if (installedModels.length > 0) {
      return installedModels[0].id;
    }
    return requiredModelId;
  });

  const activeSnapshot = $derived<ErasePassSnapshot | null>(
    history ? getActiveEraseSnapshot(history) : null,
  );

  const activeStrokes = $derived<readonly MaskStroke[]>(
    activeSnapshot?.strokes ?? [],
  );

  const passIndex = $derived<number>(activeSnapshot?.passIndex ?? 0);
  const canUndo = $derived<boolean>(
    history ? canUndoEraseHistory(history) : false,
  );
  const canRedo = $derived<boolean>(
    history ? canRedoEraseHistory(history) : false,
  );
  const hasMask = $derived<boolean>(
    activeStrokes.length > 0 && (!hasMeasuredCoverage || maskCoverage > 0),
  );
  const hasUnsavedHistory = $derived<boolean>(
    passIndex > 0 || activeStrokes.length > 0,
  );

  const activeJob = $derived<JobProgressEvent | undefined>(
    activeJobId ? jobsStore.getJob(activeJobId) : undefined,
  );

  const isRunning = $derived<boolean>(
    activeJob !== undefined && !isTerminalJobStatus(activeJob.status),
  );

  const eraseResult = $derived<EraseItemResult | null>(
    activeJob?.status === "completed"
      ? parseEraseItemResult(activeJob.result)
      : null,
  );

  $effect(() => {
    const outPath = eraseResult?.output_path;
    if (!outPath) {
      hydratedOutputPath = null;
      outputPreviewSrc = null;
      return;
    }
    if (hydratedOutputPath === outPath) {
      return;
    }
    hydratedOutputPath = outPath;
    outputPreviewSrc = toAssetSrc(outPath);

    void getImageInfo(outPath)
      .then((info) => {
        if (hydratedOutputPath === outPath && info.preview_path) {
          outputPreviewSrc = toAssetSrc(info.preview_path);
        }
      })
      .catch(() => {
        // Fallback asset URL already set.
      });
  });

  const step = $derived.by<WorkspaceStep>(() => {
    if (!source || !history) {
      return "upload";
    }
    if (isRunning) {
      return "loading";
    }
    if (activeJob?.status === "completed" && eraseResult) {
      return "result";
    }
    return "configure";
  });

  const canRun = $derived<boolean>(
    source !== null &&
      activeSnapshot !== null &&
      isModelReady &&
      !isRunning &&
      hasMask,
  );

  const activeError = $derived.by<IpcError | null>(() => {
    if (invokeError) {
      return invokeError;
    }
    if (activeJob?.status === "failed") {
      return resolveAppError(activeJob.error_code ?? "ErrUnknown");
    }
    return null;
  });

  const warningText = $derived<string | undefined>(
    eraseResult ? formatResultWarnings(eraseResult) : undefined,
  );

  const hasWarning = $derived<boolean>(Boolean(warningText));

  const resultSummary = $derived.by<WorkspaceResultSummary | null>(() => {
    if (!eraseResult) {
      return null;
    }
    const outputPaths = eraseResult.output_path
      ? [eraseResult.output_path]
      : [];
    return {
      mode: "single",
      totalCount: 1,
      succeededCount: outputPaths.length,
      failedCount: outputPaths.length === 1 ? 0 : 1,
      outputPaths,
      summaryText: m.tools_erase_result_summary({
        width: eraseResult.width,
        height: eraseResult.height,
        pass: passIndex + 1,
      }),
      warningText,
    };
  });

  const beforeSrc = $derived<string>(
    activeSnapshot?.previewSrc ?? source?.previewSrc ?? "",
  );

  const afterSrc = $derived<string>(outputPreviewSrc ?? "");

  const canSave = $derived<boolean>(
    Boolean(eraseResult?.output_path || (passIndex > 0 && activeSnapshot?.imagePath)) &&
      !isSaving,
  );

  async function loadSingleImage(path: string): Promise<void> {
    const initialPreview = toAssetSrc(path);
    source = {
      id: path,
      inputPath: path,
      previewSrc: initialPreview,
      status: "pending",
    };
    history = createInitialEraseHistory(path, initialPreview);
    activeJobId = null;
    saveResult = null;
    invokeError = null;
    emptyMaskNotice = false;
    maskCoverage = 0;
    hasMeasuredCoverage = false;
    hydratedOutputPath = null;
    outputPreviewSrc = null;

    try {
      const info = await getImageInfo(path);
      if (source?.inputPath !== path) {
        return;
      }
      const hydratedSrc = toAssetSrc(info.preview_path || path);
      source = {
        ...source,
        width: info.width,
        height: info.height,
        originalSizeBytes: info.size_bytes,
        previewSrc: hydratedSrc,
      };
      if (history && history.entries.length === 1) {
        history = createInitialEraseHistory(path, hydratedSrc);
      }
    } catch (error) {
      invokeError = isIpcAppError(error)
        ? error
        : resolveAppError("ErrImageDecode");
    }
  }

  async function addFiles(selected: WorkspaceSelectedFiles): Promise<void> {
    const { paths, skippedCount } = filterSupportedImagePaths(
      selected.paths,
      ERASE_SUPPORTED_EXTENSIONS,
    );
    skippedUploadCount = skippedCount + selected.skippedCount;
    singleImageNotice =
      (selected.truncatedCount ?? 0) > 0 || paths.length > 1;

    if (paths.length === 0) {
      return;
    }

    await loadSingleImage(paths[0]);
  }

  async function pickReplacementImage(): Promise<void> {
    try {
      const picked = await pickFilesDialog({
        multiple: false,
        extensions: ERASE_SUPPORTED_EXTENSIONS,
      });
      if (picked.length === 0) {
        return;
      }
      skippedUploadCount = 0;
      singleImageNotice = false;
      await loadSingleImage(picked[0]);
    } catch (error) {
      invokeError = isIpcAppError(error)
        ? error
        : resolveAppError("ErrUnknown");
    }
  }

  function requestReplaceImage(): void {
    if (hasUnsavedHistory) {
      confirmDiscardOpen = true;
      return;
    }
    void pickReplacementImage();
  }

  function confirmDiscardAction(): void {
    confirmDiscardOpen = false;
    void pickReplacementImage();
  }

  function cancelDiscardAction(): void {
    confirmDiscardOpen = false;
  }

  function commitStroke(stroke: MaskStroke): void {
    if (!history) {
      return;
    }
    emptyMaskNotice = false;
    hasMeasuredCoverage = false;
    history = pushMaskStroke(history, stroke);
  }

  function clearMask(): void {
    if (!history) {
      return;
    }
    emptyMaskNotice = false;
    maskCoverage = 0;
    hasMeasuredCoverage = false;
    history = clearActiveMaskStrokes(history);
  }

  function undo(): void {
    if (!history) {
      return;
    }
    hasMeasuredCoverage = false;
    history = undoEraseHistory(history);
    emptyMaskNotice = false;
  }

  function redo(): void {
    if (!history) {
      return;
    }
    hasMeasuredCoverage = false;
    history = redoEraseHistory(history);
    emptyMaskNotice = false;
  }

  function setMode(next: MaskToolMode): void {
    mode = next;
  }

  function setBrushSize(size: number): void {
    brushSize = clampBrushSize(size);
  }

  function setMaskCoverage(ratio: number): void {
    maskCoverage = Number.isFinite(ratio) ? Math.max(0, Math.min(1, ratio)) : 0;
    hasMeasuredCoverage = activeStrokes.length > 0;
  }

  function updateOptions(patch: Partial<EraseOptions>): void {
    options = {
      ...options,
      ...patch,
      quality:
        patch.quality !== undefined
          ? clampEraseQuality(patch.quality)
          : options.quality,
    };
  }

  function switchToLama(): void {
    const lama = installedModels.find((entry) =>
      entry.id.toLowerCase().includes(LAMA_MODEL_ID),
    );
    if (lama) {
      updateOptions({ model_id: lama.id });
    }
  }

  async function runErase(maskExport: MaskExportResult): Promise<void> {
    if (!activeSnapshot || !isModelReady || isRunning) {
      return;
    }
    if (maskExport.isEmpty || !maskExport.dataUrl) {
      emptyMaskNotice = true;
      return;
    }

    emptyMaskNotice = false;
    invokeError = null;
    saveResult = null;
    cancelling = false;

    const effectiveOptions: EraseOptions = {
      ...options,
      model_id: resolvedModelId,
    };

    try {
      const handle = await jobsStore.enqueue("inpaint", {
        inputs: [activeSnapshot.imagePath],
        options: buildInpaintJobOptions(effectiveOptions, maskExport.dataUrl),
      });
      activeJobId = handle.job_id;
    } catch (error) {
      invokeError = isIpcAppError(error)
        ? error
        : resolveAppError("ErrUnknown");
    }
  }

  function applyAndContinue(): void {
    if (!history || !eraseResult?.output_path) {
      return;
    }
    const nextPreview = outputPreviewSrc ?? toAssetSrc(eraseResult.output_path);
    history = pushInpaintPass(
      history,
      eraseResult.output_path,
      nextPreview,
      eraseResult,
    );
    activeJobId = null;
    saveResult = null;
    invokeError = null;
    maskCoverage = 0;
    hasMeasuredCoverage = false;
    hydratedOutputPath = null;
    outputPreviewSrc = null;
  }

  function backToConfigure(): void {
    activeJobId = null;
    saveResult = null;
    invokeError = null;
    hydratedOutputPath = null;
    outputPreviewSrc = null;
  }

  async function cancelErase(): Promise<void> {
    if (!activeJobId || cancelling) {
      return;
    }
    cancelling = true;
    try {
      await jobsStore.cancel(activeJobId);
    } catch (error) {
      invokeError = isIpcAppError(error)
        ? error
        : resolveAppError("ErrUnknown");
    } finally {
      cancelling = false;
    }
  }

  async function saveResultImage(): Promise<void> {
    const sourcePath =
      eraseResult?.output_path ??
      (passIndex > 0 ? activeSnapshot?.imagePath : null);
    if (!sourcePath || isSaving) {
      return;
    }

    invokeError = null;
    isSaving = true;
    try {
      const outputFormat = eraseResult?.output_format ?? options.output_format;
      const destination = await pickSaveFileDialog({
        defaultPath: getBasename(sourcePath),
        extensions: extensionsForEraseFormat(outputFormat),
      });
      if (!destination) {
        return;
      }
      saveResult = await saveImages({
        mode: "single_file",
        source_path: sourcePath,
        destination_path: destination,
      });
    } catch (error) {
      invokeError = isIpcAppError(error)
        ? error
        : resolveAppError("ErrOutputNotWritable");
    } finally {
      isSaving = false;
    }
  }

  function clearAll(): void {
    source = null;
    history = null;
    activeJobId = null;
    saveResult = null;
    invokeError = null;
    skippedUploadCount = 0;
    singleImageNotice = false;
    emptyMaskNotice = false;
    maskCoverage = 0;
    hasMeasuredCoverage = false;
    confirmDiscardOpen = false;
    hydratedOutputPath = null;
    outputPreviewSrc = null;
  }

  function dismissError(): void {
    invokeError = null;
    if (activeJob?.status === "failed") {
      activeJobId = null;
    }
  }

  function dismissSaveResult(): void {
    saveResult = null;
  }

  return {
    get source(): BatchQueueItem | null {
      return source;
    },
    get activeSnapshot(): ErasePassSnapshot | null {
      return activeSnapshot;
    },
    get activeStrokes(): readonly MaskStroke[] {
      return activeStrokes;
    },
    get passIndex(): number {
      return passIndex;
    },
    get options(): EraseOptions {
      return options;
    },
    get mode(): MaskToolMode {
      return mode;
    },
    get brushSize(): number {
      return brushSize;
    },
    get maskCoverage(): number {
      return maskCoverage;
    },
    get featureModels(): ModelInfo[] {
      return featureModels;
    },
    get resolvedModelId(): string {
      return resolvedModelId;
    },
    get isModelReady(): boolean {
      return isModelReady;
    },
    get isLamaInstalled(): boolean {
      return isLamaInstalled;
    },
    get requiredModelId(): string {
      return requiredModelId;
    },
    get activeJob(): JobProgressEvent | undefined {
      return activeJob;
    },
    get eraseResult(): EraseItemResult | null {
      return eraseResult;
    },
    get step(): WorkspaceStep {
      return step;
    },
    get isRunning(): boolean {
      return isRunning;
    },
    get canRun(): boolean {
      return canRun;
    },
    get canUndo(): boolean {
      return canUndo;
    },
    get canRedo(): boolean {
      return canRedo;
    },
    get hasMask(): boolean {
      return hasMask;
    },
    get hasUnsavedHistory(): boolean {
      return hasUnsavedHistory;
    },
    get cancelling(): boolean {
      return cancelling;
    },
    get isSaving(): boolean {
      return isSaving;
    },
    get canSave(): boolean {
      return canSave;
    },
    get saveResult(): SaveImagesResult | null {
      return saveResult;
    },
    get activeError(): IpcError | null {
      return activeError;
    },
    get hasWarning(): boolean {
      return hasWarning;
    },
    get resultSummary(): WorkspaceResultSummary | null {
      return resultSummary;
    },
    get beforeSrc(): string {
      return beforeSrc;
    },
    get afterSrc(): string {
      return afterSrc;
    },
    get skippedUploadCount(): number {
      return skippedUploadCount;
    },
    get singleImageNotice(): boolean {
      return singleImageNotice;
    },
    get emptyMaskNotice(): boolean {
      return emptyMaskNotice;
    },
    get confirmDiscardOpen(): boolean {
      return confirmDiscardOpen;
    },
    set confirmDiscardOpen(value: boolean) {
      confirmDiscardOpen = value;
    },
    addFiles,
    requestReplaceImage,
    confirmDiscardAction,
    cancelDiscardAction,
    commitStroke,
    clearMask,
    undo,
    redo,
    setMode,
    setBrushSize,
    setMaskCoverage,
    updateOptions,
    switchToLama,
    runErase,
    applyAndContinue,
    backToConfigure,
    cancelErase,
    saveResultImage,
    clearAll,
    dismissError,
    dismissSaveResult,
  };
}
