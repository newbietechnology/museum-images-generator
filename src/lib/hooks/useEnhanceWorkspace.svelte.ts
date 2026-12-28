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
import { settingsStore } from "$lib/stores/settings.svelte";
import {
  DEFAULT_UPSCALE_MODEL_ID,
  UPSCALE_SUPPORTED_EXTENSIONS,
  type UpscaleItemResult,
  type UpscaleOptions,
  type UpscaleSizeGuardEvaluation,
  type UpscaleTileProgressInfo,
} from "$lib/types/enhance";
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
import {
  UPSCALE_OUTPUT_FORMAT_LABELS,
  buildUpscaleJobOptions,
  clampUpscaleQuality,
  createDefaultUpscaleOptions,
  evaluateUpscaleSizeGuard,
  exceedsUpscaleOutputCap,
  extensionsForUpscaleFormat,
  extractUpscaleTileProgress,
  maxOutputDimensionForFormat,
  parseUpscaleItemResult,
} from "$lib/utils/enhance";
import { filterSupportedImagePaths, getBasename } from "$lib/utils/files";
import { isModelInstalled } from "$lib/utils/models";

function formatResultWarnings(result: UpscaleItemResult): string | undefined {
  const warnings = result.warnings ?? [];
  const messages: string[] = [];

  if (warnings.includes("direct_ml_fallback_to_cpu") || result.fallback_to_cpu) {
    messages.push(m.tools_enhance_cpu_fallback_notice());
  }
  if (warnings.includes("tile_size_halved_on_vram_oom")) {
    messages.push(m.tools_enhance_vram_tile_halved_notice());
  }
  if (warnings.includes("animated_gif_first_frame_only")) {
    messages.push(m.tools_convert_gif_warning());
  }
  if (warnings.includes("multi_page_tiff_first_page_only")) {
    messages.push(m.tools_convert_tiff_warning());
  }

  return messages.length > 0 ? messages.join(" ") : undefined;
}

export function useEnhanceWorkspace() {
  let source = $state<BatchQueueItem | null>(null);
  let options = $state<UpscaleOptions>(createDefaultUpscaleOptions());
  let activeJobId = $state<string | null>(null);
  let cancelling = $state(false);
  let isSaving = $state(false);
  let saveResult = $state<SaveImagesResult | null>(null);
  let invokeError = $state<IpcError | null>(null);
  let skippedUploadCount = $state(0);
  let singleImageNotice = $state(false);
  let sizeGuardModalOpen = $state(false);
  let outputPreviewSrc = $state<string | null>(null);
  let hydratedOutputPath: string | null = null;

  const featureModels = $derived<ModelInfo[]>(
    modelsStore.getModelsByFeature("upscale"),
  );

  const installedModels = $derived<ModelInfo[]>(
    featureModels.filter((entry) => isModelInstalled(entry)),
  );

  const defaultModel = $derived<ModelInfo | undefined>(
    modelsStore.getDefaultModel("upscale"),
  );

  const isModelReady = $derived<boolean>(modelsStore.isFeatureReady("upscale"));

  const requiredModelId = $derived<string>(
    defaultModel?.id ?? DEFAULT_UPSCALE_MODEL_ID,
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

  const activeJob = $derived<JobProgressEvent | undefined>(
    activeJobId ? jobsStore.getJob(activeJobId) : undefined,
  );

  const isRunning = $derived<boolean>(
    activeJob !== undefined && !isTerminalJobStatus(activeJob.status),
  );

  const tileProgress = $derived<UpscaleTileProgressInfo | null>(
    extractUpscaleTileProgress(activeJob),
  );

  const upscaleResult = $derived<UpscaleItemResult | null>(
    activeJob?.status === "completed"
      ? parseUpscaleItemResult(activeJob.result)
      : null,
  );

  // Hydrate staged $APPCACHE output preview URL once a job completes.
  $effect(() => {
    const outPath = upscaleResult?.output_path;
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
        if (hydratedOutputPath === outPath) {
          outputPreviewSrc = toAssetSrc(info.preview_path || outPath);
        }
      })
      .catch(() => {
        // Keep direct convertFileSrc fallback if metadata probe fails.
      });
  });

  const sizeGuard = $derived<UpscaleSizeGuardEvaluation>(
    evaluateUpscaleSizeGuard(
      source?.width ?? 0,
      source?.height ?? 0,
      options.scale,
    ),
  );

  const maxOutputDimension = $derived<number>(
    maxOutputDimensionForFormat(options.output_format),
  );

  const isOutputCapExceeded = $derived<boolean>(
    source !== null &&
      exceedsUpscaleOutputCap(
        sizeGuard.outputWidth,
        sizeGuard.outputHeight,
        options.output_format,
      ),
  );

  const step = $derived.by<WorkspaceStep>(() => {
    if (!source) {
      return "upload";
    }
    if (isRunning) {
      return "loading";
    }
    if (upscaleResult !== null) {
      return "result";
    }
    return "configure";
  });

  const canRun = $derived<boolean>(
    source !== null && isModelReady && !isRunning && !isOutputCapExceeded,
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

  const hasWarning = $derived<boolean>(
    Boolean(upscaleResult && formatResultWarnings(upscaleResult)),
  );

  const resultSummary = $derived.by<WorkspaceResultSummary | null>(() => {
    if (!upscaleResult) {
      return null;
    }
    const outputPaths = upscaleResult.output_path
      ? [upscaleResult.output_path]
      : [];
    const formatLabel = UPSCALE_OUTPUT_FORMAT_LABELS[upscaleResult.output_format];
    const summaryText = m.tools_enhance_single_summary({
      scale: upscaleResult.scale,
      width: upscaleResult.output_width,
      height: upscaleResult.output_height,
      format: formatLabel,
    });
    const rawWarning = formatResultWarnings(upscaleResult);
    return {
      mode: "single",
      totalCount: 1,
      succeededCount: upscaleResult.skipped ? 0 : 1,
      failedCount: 0,
      summaryText,
      warningText: rawWarning ? `${summaryText} — ${rawWarning}` : undefined,
      outputPaths,
    };
  });

  const canSave = $derived<boolean>(
    (resultSummary?.outputPaths.length ?? 0) > 0 && !isSaving,
  );

  const beforeSrc = $derived<string>(source?.previewSrc ?? "");
  const afterSrc = $derived<string>(
    outputPreviewSrc ??
      (upscaleResult?.output_path ? toAssetSrc(upscaleResult.output_path) : ""),
  );

  async function inspectSourceMetadata(inputPath: string): Promise<void> {
    try {
      const info = await getImageInfo(inputPath);
      if (source?.inputPath !== inputPath) {
        return;
      }
      source = {
        ...source,
        format: info.format,
        hasAlpha: info.has_alpha,
        width: info.width,
        height: info.height,
        originalSizeBytes: info.size_bytes,
        previewSrc: toAssetSrc(info.preview_path || inputPath),
      };
    } catch {
      // Non-fatal: keep direct asset preview fallback if metadata probe fails.
    }
  }

  async function addFiles(selected: WorkspaceSelectedFiles): Promise<void> {
    skippedUploadCount = selected.skippedCount;
    singleImageNotice =
      selected.paths.length > 1 || (selected.truncatedCount ?? 0) > 0;
    if (selected.paths.length === 0) {
      return;
    }

    const inputPath = selected.paths[0];
    invokeError = null;
    saveResult = null;
    activeJobId = null;
    sizeGuardModalOpen = false;
    hydratedOutputPath = null;
    outputPreviewSrc = null;

    source = {
      id: inputPath,
      inputPath,
      previewSrc: toAssetSrc(inputPath),
      status: "pending",
    };

    await inspectSourceMetadata(inputPath);
  }

  async function pickReplacementImage(): Promise<void> {
    if (isRunning) {
      return;
    }
    const picked = await pickFilesDialog({
      multiple: false,
      extensions: UPSCALE_SUPPORTED_EXTENSIONS,
    });
    if (picked.length === 0) {
      return;
    }
    const filtered = filterSupportedImagePaths(
      picked,
      UPSCALE_SUPPORTED_EXTENSIONS,
    );
    await addFiles(filtered);
  }

  function updateOptions(patch: Partial<UpscaleOptions>): void {
    const nextFormat = patch.output_format ?? options.output_format;
    const nextQuality =
      patch.quality !== undefined
        ? clampUpscaleQuality(patch.quality)
        : options.quality;
    const nextLossless =
      nextFormat === "webp" ? (patch.lossless ?? options.lossless) : false;

    options = {
      ...options,
      ...patch,
      output_format: nextFormat,
      quality: nextQuality,
      lossless: nextLossless,
    };
  }

  function requestUpscale(): void {
    if (!canRun) {
      return;
    }
    if (sizeGuard.tier === "confirm") {
      sizeGuardModalOpen = true;
      return;
    }
    void startUpscale();
  }

  function confirmSizeGuard(): void {
    sizeGuardModalOpen = false;
    void startUpscale();
  }

  function cancelSizeGuard(): void {
    sizeGuardModalOpen = false;
  }

  function switchScaleTo2x(): void {
    sizeGuardModalOpen = false;
    updateOptions({ scale: 2 });
  }

  async function startUpscale(): Promise<void> {
    if (!source || !canRun) {
      return;
    }

    invokeError = null;
    saveResult = null;
    cancelling = false;
    hydratedOutputPath = null;
    outputPreviewSrc = null;

    const outputConfig = settingsStore.settings.output;
    const jobOptions = buildUpscaleJobOptions(
      options,
      outputConfig,
      resolvedModelId,
    );

    try {
      const handle = await jobsStore.enqueue("upscale", {
        inputs: [source.inputPath],
        output_dir: outputConfig.default_output_dir ?? null,
        options: jobOptions,
      });
      activeJobId = handle.job_id;
    } catch (error) {
      invokeError = isIpcAppError(error)
        ? error
        : resolveAppError("ErrUnknown");
    }
  }

  async function cancelUpscale(): Promise<void> {
    if (!activeJobId || cancelling) {
      return;
    }
    cancelling = true;
    try {
      await jobsStore.cancel(activeJobId);
    } catch {
      // Non-fatal: job may have already reached a terminal state.
    } finally {
      cancelling = false;
    }
  }

  async function saveUpscaledImage(): Promise<void> {
    const sourcePath = upscaleResult?.output_path;
    if (!sourcePath || isSaving) {
      return;
    }

    invokeError = null;
    isSaving = true;
    try {
      const outputFormat = upscaleResult?.output_format ?? options.output_format;
      const destination = await pickSaveFileDialog({
        defaultPath: getBasename(sourcePath),
        extensions: extensionsForUpscaleFormat(outputFormat),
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
        : resolveAppError("ErrIoWrite");
    } finally {
      isSaving = false;
    }
  }

  function backToConfigure(): void {
    activeJobId = null;
    saveResult = null;
    invokeError = null;
    hydratedOutputPath = null;
    outputPreviewSrc = null;
  }

  function clearAll(): void {
    source = null;
    activeJobId = null;
    saveResult = null;
    invokeError = null;
    skippedUploadCount = 0;
    singleImageNotice = false;
    sizeGuardModalOpen = false;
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
    get options(): UpscaleOptions {
      return options;
    },
    get featureModels(): ModelInfo[] {
      return featureModels;
    },
    get installedModels(): ModelInfo[] {
      return installedModels;
    },
    get isModelReady(): boolean {
      return isModelReady;
    },
    get requiredModelId(): string {
      return requiredModelId;
    },
    get resolvedModelId(): string {
      return resolvedModelId;
    },
    get activeJob(): JobProgressEvent | undefined {
      return activeJob;
    },
    get tileProgress(): UpscaleTileProgressInfo | null {
      return tileProgress;
    },
    get upscaleResult(): UpscaleItemResult | null {
      return upscaleResult;
    },
    get sizeGuard(): UpscaleSizeGuardEvaluation {
      return sizeGuard;
    },
    get maxOutputDimension(): number {
      return maxOutputDimension;
    },
    get isOutputCapExceeded(): boolean {
      return isOutputCapExceeded;
    },
    get sizeGuardModalOpen(): boolean {
      return sizeGuardModalOpen;
    },
    set sizeGuardModalOpen(value: boolean) {
      sizeGuardModalOpen = value;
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
    addFiles,
    pickReplacementImage,
    updateOptions,
    requestUpscale,
    confirmSizeGuard,
    cancelSizeGuard,
    switchScaleTo2x,
    startUpscale,
    cancelUpscale,
    saveUpscaledImage,
    backToConfigure,
    clearAll,
    dismissError,
    dismissSaveResult,
  };
}
