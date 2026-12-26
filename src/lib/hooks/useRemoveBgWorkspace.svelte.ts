import {
  getImageInfo,
  isIpcAppError,
  pickFilesDialog,
  pickFolderDialog,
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
  isTerminalJobStatus,
  type IpcError,
  type JobProgressEvent,
  type ModelInfo,
  type SaveImagesResult,
} from "$lib/types/ipc";
import {
  DEFAULT_REMOVE_BG_MODEL_ID,
  REMOVE_BG_SUPPORTED_EXTENSIONS,
  type RemoveBgBackgroundModeKind,
  type RemoveBgBatchResult,
  type RemoveBgItemResult,
  type RemoveBgOptions,
} from "$lib/types/removeBg";
import type {
  BatchQueueItem,
  WorkspaceResultSummary,
  WorkspaceSelectedFiles,
  WorkspaceStep,
} from "$lib/types/workspace";
import { filterSupportedImagePaths, getBasename } from "$lib/utils/files";
import { isModelInstalled } from "$lib/utils/models";
import {
  DEFAULT_ALPHA_FILL_COLOR,
  buildRemoveBgJobOptions,
  createDefaultRemoveBgOptions,
  extensionsForRemoveBgFormat,
  formatRemoveBgOutputFormatLabel,
  hexToRgb,
  parseRemoveBgBatchResult,
  reconcileRemoveBgOptions,
} from "$lib/utils/removeBg";

function formatItemWarningText(item: RemoveBgItemResult): string | null {
  const warnings = item.warnings ?? [];
  if (warnings.includes("direct_ml_fallback_to_cpu") || item.fallback_to_cpu) {
    return m.tools_remove_bg_cpu_fallback_notice();
  }
  if (warnings.includes("animated_gif_first_frame_only")) {
    return m.tools_convert_gif_warning();
  }
  if (warnings.includes("multi_page_tiff_first_page_only")) {
    return m.tools_convert_tiff_warning();
  }
  return null;
}

function formatItemErrorText(item: RemoveBgItemResult): string | null {
  if (!item.error_code) {
    return null;
  }
  const resolved = resolveAppError(item.error_code);
  return resolved.message;
}

export function useRemoveBgWorkspace() {
  let rawItems = $state<BatchQueueItem[]>([]);
  let selectedItemId = $state<string | null>(null);
  let options = $state<RemoveBgOptions>(createDefaultRemoveBgOptions());
  let lastSolidColor = $state(DEFAULT_ALPHA_FILL_COLOR);
  let lastCustomImagePath = $state("");
  let activeJobId = $state<string | null>(null);
  let cancelling = $state(false);
  let isSaving = $state(false);
  let saveResult = $state<SaveImagesResult | null>(null);
  let invokeError = $state<IpcError | null>(null);
  let skippedUploadCount = $state(0);
  let previewSrcByPath = $state<Record<string, string>>({});
  const inFlightPreviewPaths: Record<string, true | undefined> = {};

  const featureModels = $derived<ModelInfo[]>(
    modelsStore.getModelsByFeature("remove_bg"),
  );

  const installedModels = $derived<ModelInfo[]>(
    featureModels.filter((entry) => isModelInstalled(entry)),
  );

  const defaultModel = $derived<ModelInfo | undefined>(
    modelsStore.getDefaultModel("remove_bg"),
  );

  const isModelReady = $derived<boolean>(
    modelsStore.isFeatureReady("remove_bg"),
  );

  const requiredModelId = $derived<string>(
    defaultModel?.id ?? DEFAULT_REMOVE_BG_MODEL_ID,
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

  const rawBatchResult = $derived<RemoveBgBatchResult | null>(
    activeJob?.status === "completed"
      ? parseRemoveBgBatchResult(activeJob.result)
      : null,
  );

  const hasFolderItems = $derived<boolean>(
    rawItems.some((item) => item.format === "folder"),
  );

  const batchResult = $derived.by<RemoveBgBatchResult | null>(() => {
    if (!rawBatchResult || rawItems.length === 0) {
      return null;
    }

    if (hasFolderItems) {
      return rawBatchResult;
    }

    const remainingPaths: Record<string, true | undefined> = {};
    for (const item of rawItems) {
      remainingPaths[item.inputPath] = true;
    }
    const remainingItems = rawBatchResult.items.filter(
      (entry) => remainingPaths[entry.input_path] === true,
    );
    if (remainingItems.length === 0) {
      return null;
    }

    let processedCount = 0;
    let skippedCount = 0;
    let failedCount = 0;
    let fallbackToCpu = false;
    let totalOriginal = 0;
    let totalOutput = 0;

    for (const entry of remainingItems) {
      if (entry.fallback_to_cpu) {
        fallbackToCpu = true;
      }
      if (entry.error_code) {
        failedCount += 1;
      } else if (entry.skipped) {
        skippedCount += 1;
      } else {
        processedCount += 1;
        totalOriginal += entry.original_size_bytes;
        totalOutput += entry.output_size_bytes;
      }
    }

    return {
      processed_count: processedCount,
      skipped_count: skippedCount,
      failed_count: failedCount,
      fallback_to_cpu: fallbackToCpu,
      total_original_bytes: totalOriginal,
      total_output_bytes: totalOutput,
      items: remainingItems,
    };
  });

  const jobError = $derived<IpcError | null>(
    activeJob?.status === "failed"
      ? resolveAppError(activeJob.error_code)
      : null,
  );

  const activeError = $derived<IpcError | null>(invokeError ?? jobError);

  const items = $derived.by<BatchQueueItem[]>(() => {
    if (!batchResult) {
      if (isRunning) {
        return rawItems.map((item) => ({
          ...item,
          status: "processing",
        }));
      }
      return rawItems;
    }

    if (hasFolderItems) {
      return batchResult.items.map((entry) => ({
        id: entry.input_path,
        inputPath: entry.input_path,
        outputPath: entry.output_path ?? null,
        previewSrc: toAssetSrc(entry.output_path || entry.input_path),
        format: entry.output_format,
        width: entry.width,
        height: entry.height,
        originalSizeBytes: entry.original_size_bytes,
        outputSizeBytes: entry.output_size_bytes,
        status: entry.error_code
          ? "failed"
          : entry.skipped
            ? "skipped"
            : "completed",
        warningText: formatItemWarningText(entry),
        errorText: formatItemErrorText(entry),
      }));
    }

    const resultByInput: Record<string, RemoveBgItemResult | undefined> = {};
    for (const entry of batchResult.items) {
      resultByInput[entry.input_path] = entry;
    }

    return rawItems.map((item) => {
      const entry = resultByInput[item.inputPath];
      if (!entry) {
        return item;
      }
      return {
        ...item,
        outputPath: entry.output_path ?? null,
        width: entry.width || item.width,
        height: entry.height || item.height,
        originalSizeBytes: entry.original_size_bytes || item.originalSizeBytes,
        outputSizeBytes: entry.output_size_bytes,
        status: entry.error_code
          ? "failed"
          : entry.skipped
            ? "skipped"
            : "completed",
        warningText: formatItemWarningText(entry),
        errorText: formatItemErrorText(entry),
      };
    });
  });

  const selectedItem = $derived<BatchQueueItem | null>(
    items.find((item) => item.id === selectedItemId) ?? items[0] ?? null,
  );

  // Scoped asset URLs resolved through `get_image_info` ($APPCACHE) so WebView2 can load files outside $APPDATA/$APPCACHE.
  const selectedBeforeSrc = $derived.by<string>(() => {
    if (!selectedItem) {
      return "";
    }
    return (
      previewSrcByPath[selectedItem.inputPath] ??
      selectedItem.previewSrc ??
      ""
    );
  });

  const selectedAfterSrc = $derived.by<string>(() => {
    const outputPath = selectedItem?.outputPath;
    if (!outputPath) {
      return "";
    }
    return previewSrcByPath[outputPath] ?? "";
  });

  async function ensurePreviewSrc(filePath: string): Promise<void> {
    const trimmed = filePath.trim();
    if (
      trimmed.length === 0 ||
      previewSrcByPath[trimmed] !== undefined ||
      inFlightPreviewPaths[trimmed] === true
    ) {
      return;
    }
    inFlightPreviewPaths[trimmed] = true;
    try {
      const info = await getImageInfo(trimmed);
      const resolved = toAssetSrc(info.preview_path || trimmed);
      previewSrcByPath = {
        ...previewSrcByPath,
        [trimmed]: resolved,
      };
    } catch {
      previewSrcByPath = {
        ...previewSrcByPath,
        [trimmed]: toAssetSrc(trimmed),
      };
    } finally {
      delete inFlightPreviewPaths[trimmed];
    }
  }

  $effect(() => {
    const current = selectedItem;
    if (!current) {
      return;
    }
    if (current.format !== "folder") {
      void ensurePreviewSrc(current.inputPath);
    }
    if (current.outputPath) {
      void ensurePreviewSrc(current.outputPath);
    }
  });

  const selectedResultItem = $derived<RemoveBgItemResult | null>(
    batchResult && selectedItem
      ? (batchResult.items.find(
          (entry) => entry.input_path === selectedItem.inputPath,
        ) ?? null)
      : null,
  );

  const isBatchMode = $derived<boolean>(items.length > 1 || hasFolderItems);

  const step = $derived.by<WorkspaceStep>(() => {
    if (items.length === 0) {
      return "upload";
    }
    if (isRunning) {
      return "loading";
    }
    if (batchResult !== null) {
      return "result";
    }
    return "configure";
  });

  const hasCpuFallbackWarning = $derived<boolean>(
    batchResult?.fallback_to_cpu === true,
  );

  const canRun = $derived.by<boolean>(() => {
    if (!isModelReady || isRunning || rawItems.length === 0) {
      return false;
    }
    if (
      options.background.mode === "custom_image" &&
      options.background.path.trim().length === 0
    ) {
      return false;
    }
    return true;
  });

  const resultSummary = $derived.by<WorkspaceResultSummary | null>(() => {
    if (!batchResult) {
      return null;
    }

    const outputPaths = batchResult.items
      .filter(
        (entry) =>
          !entry.skipped &&
          !entry.error_code &&
          typeof entry.output_path === "string" &&
          entry.output_path.length > 0,
      )
      .map((entry) => entry.output_path as string);

    const formatLabel = formatRemoveBgOutputFormatLabel(
      batchResult.items[0]?.output_format ?? options.output_format,
    );
    const isBatch = batchResult.items.length > 1;

    const summaryText = isBatch
      ? m.tools_remove_bg_batch_summary({
          count: batchResult.processed_count,
          format: formatLabel,
        })
      : m.tools_remove_bg_single_summary({
          format: formatLabel,
        });

    let warningText: string | undefined;
    if (batchResult.failed_count > 0) {
      warningText = m.common_state_result_partial_warning({
        succeeded: batchResult.processed_count,
        failed: batchResult.failed_count,
      });
    } else if (hasCpuFallbackWarning) {
      warningText = m.tools_remove_bg_cpu_fallback_notice();
    }

    return {
      mode: isBatch ? "batch" : "single",
      totalCount: batchResult.items.length,
      succeededCount: batchResult.processed_count,
      failedCount: batchResult.failed_count,
      summaryText,
      warningText,
      outputPaths,
    };
  });

  const canSave = $derived<boolean>(
    (resultSummary?.outputPaths.length ?? 0) > 0 && !isSaving,
  );

  const totalOriginalBytes = $derived<number>(
    items.reduce((sum, item) => sum + (item.originalSizeBytes ?? 0), 0),
  );

  async function inspectItemMetadata(
    itemId: string,
    inputPath: string,
  ): Promise<void> {
    try {
      const info = await getImageInfo(inputPath);
      const resolvedPreview = toAssetSrc(info.preview_path || inputPath);
      previewSrcByPath = {
        ...previewSrcByPath,
        [inputPath]: resolvedPreview,
      };
      rawItems = rawItems.map((item) => {
        if (item.id !== itemId) {
          return item;
        }
        return {
          ...item,
          format: info.format,
          hasAlpha: info.has_alpha,
          width: info.width,
          height: info.height,
          originalSizeBytes: info.size_bytes,
          previewSrc: resolvedPreview,
        };
      });
    } catch {
      // Non-fatal: keep direct asset preview fallback if metadata probe fails.
    }
  }

  async function addFiles(selected: WorkspaceSelectedFiles): Promise<void> {
    skippedUploadCount = selected.skippedCount;
    if (selected.paths.length === 0) {
      return;
    }

    invokeError = null;
    saveResult = null;
    if (batchResult !== null || activeJob?.status === "failed") {
      activeJobId = null;
    }

    const existingPaths: Record<string, true | undefined> = {};
    for (const item of rawItems) {
      existingPaths[item.inputPath] = true;
    }

    const newlyAdded: BatchQueueItem[] = [];
    for (const inputPath of selected.paths) {
      if (existingPaths[inputPath]) {
        continue;
      }
      existingPaths[inputPath] = true;
      newlyAdded.push({
        id: inputPath,
        inputPath,
        previewSrc: toAssetSrc(inputPath),
        status: "pending",
      });
    }

    if (newlyAdded.length === 0) {
      return;
    }

    rawItems = [...rawItems, ...newlyAdded];
    if (!selectedItemId) {
      selectedItemId = newlyAdded[0].id;
    }

    await Promise.all(
      newlyAdded.map((item) => inspectItemMetadata(item.id, item.inputPath)),
    );
  }

  function addFolder(rawFolderPath: string): void {
    const trimmed = rawFolderPath.trim();
    if (trimmed.length === 0) {
      return;
    }

    skippedUploadCount = 0;
    invokeError = null;
    saveResult = null;
    if (batchResult !== null || activeJob?.status === "failed") {
      activeJobId = null;
    }

    if (rawItems.some((item) => item.inputPath === trimmed)) {
      return;
    }

    const nextItem: BatchQueueItem = {
      id: trimmed,
      inputPath: trimmed,
      format: "folder",
      status: "pending",
    };

    rawItems = [...rawItems, nextItem];
    if (!selectedItemId) {
      selectedItemId = nextItem.id;
    }
  }

  async function pickMoreFiles(): Promise<void> {
    if (isRunning) {
      return;
    }
    const picked = await pickFilesDialog({
      multiple: true,
      extensions: REMOVE_BG_SUPPORTED_EXTENSIONS,
    });
    if (picked.length === 0) {
      return;
    }
    const filtered = filterSupportedImagePaths(
      picked,
      REMOVE_BG_SUPPORTED_EXTENSIONS,
    );
    await addFiles(filtered);
  }

  async function pickMoreFolder(): Promise<void> {
    if (isRunning) {
      return;
    }
    const folder = await pickFolderDialog();
    if (folder) {
      addFolder(folder);
    }
  }

  async function pickCustomBackgroundImage(): Promise<void> {
    if (isRunning) {
      return;
    }
    const picked = await pickFilesDialog({
      multiple: false,
      extensions: REMOVE_BG_SUPPORTED_EXTENSIONS,
    });
    const path = picked[0]?.trim();
    if (!path) {
      return;
    }
    lastCustomImagePath = path;
    options = reconcileRemoveBgOptions(options, {
      background: { mode: "custom_image", path },
    });
  }

  function selectItem(id: string): void {
    if (items.some((item) => item.id === id)) {
      selectedItemId = id;
    }
  }

  function removeItem(id: string): void {
    if (isRunning) {
      return;
    }
    const nextItems = rawItems.filter((item) => item.id !== id);
    rawItems = nextItems;
    if (selectedItemId === id) {
      selectedItemId = nextItems[0]?.id ?? null;
    }
    if (nextItems.length === 0) {
      activeJobId = null;
      invokeError = null;
      saveResult = null;
      skippedUploadCount = 0;
    }
  }

  function clearAll(): void {
    if (isRunning) {
      return;
    }
    rawItems = [];
    selectedItemId = null;
    activeJobId = null;
    invokeError = null;
    saveResult = null;
    skippedUploadCount = 0;
    previewSrcByPath = {};
  }

  function backToConfigure(): void {
    if (isRunning) {
      return;
    }
    activeJobId = null;
    invokeError = null;
    saveResult = null;
  }

  function updateOptions(patch: Partial<RemoveBgOptions>): void {
    options = reconcileRemoveBgOptions(options, patch);
    if (options.background.mode === "solid_color") {
      lastSolidColor = options.background.color;
    } else if (
      options.background.mode === "custom_image" &&
      options.background.path.trim().length > 0
    ) {
      lastCustomImagePath = options.background.path;
    }
  }

  function setBackgroundMode(mode: RemoveBgBackgroundModeKind): void {
    if (mode === "transparent") {
      updateOptions({ background: { mode: "transparent" } });
      return;
    }
    if (mode === "solid_color") {
      updateOptions({
        background: { mode: "solid_color", color: lastSolidColor },
      });
      return;
    }
    updateOptions({
      background: { mode: "custom_image", path: lastCustomImagePath },
    });
  }

  function setSolidColorHex(hex: string): void {
    const parsed = hexToRgb(hex);
    if (!parsed) {
      return;
    }
    lastSolidColor = parsed;
    updateOptions({ background: { mode: "solid_color", color: parsed } });
  }

  async function startRemoveBg(): Promise<void> {
    if (!canRun) {
      return;
    }

    invokeError = null;
    saveResult = null;
    cancelling = false;
    // Clear cached output previews so re-running against the same path refreshes the After image.
    const inputPaths: Record<string, true | undefined> = {};
    for (const item of rawItems) {
      inputPaths[item.inputPath] = true;
    }
    const keptPreviews: Record<string, string> = {};
    for (const [path, src] of Object.entries(previewSrcByPath)) {
      if (inputPaths[path] === true) {
        keptPreviews[path] = src;
      }
    }
    previewSrcByPath = keptPreviews;

    const outputConfig = settingsStore.settings.output;
    const jobOptions = buildRemoveBgJobOptions(
      options,
      outputConfig,
      resolvedModelId,
    );

    try {
      const handle = await jobsStore.enqueue("remove_bg", {
        inputs: rawItems.map((item) => item.inputPath),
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

  async function cancelRemoveBg(): Promise<void> {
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

  async function saveRemovedImages(): Promise<void> {
    const summary = resultSummary;
    if (!summary || summary.outputPaths.length === 0 || isSaving) {
      return;
    }

    invokeError = null;
    isSaving = true;

    try {
      if (summary.outputPaths.length === 1) {
        const sourcePath = summary.outputPaths[0];
        const outputFormat =
          batchResult?.items[0]?.output_format ?? options.output_format;
        const destination = await pickSaveFileDialog({
          defaultPath: getBasename(sourcePath),
          extensions: extensionsForRemoveBgFormat(outputFormat),
        });
        if (!destination) {
          return;
        }
        saveResult = await saveImages({
          mode: "single_file",
          source_path: sourcePath,
          destination_path: destination,
        });
      } else {
        const destinationDir = await pickFolderDialog();
        if (!destinationDir) {
          return;
        }
        saveResult = await saveImages({
          mode: "directory",
          source_paths: summary.outputPaths,
          destination_dir: destinationDir,
        });
      }
    } catch (error) {
      invokeError = isIpcAppError(error)
        ? error
        : resolveAppError("ErrIoWrite");
    } finally {
      isSaving = false;
    }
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
    get items(): BatchQueueItem[] {
      return items;
    },
    get selectedItemId(): string | null {
      return selectedItemId;
    },
    get selectedItem(): BatchQueueItem | null {
      return selectedItem;
    },
    get selectedBeforeSrc(): string {
      return selectedBeforeSrc;
    },
    get selectedAfterSrc(): string {
      return selectedAfterSrc;
    },
    get selectedResultItem(): RemoveBgItemResult | null {
      return selectedResultItem;
    },
    get options(): RemoveBgOptions {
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
    get step(): WorkspaceStep {
      return step;
    },
    get isBatchMode(): boolean {
      return isBatchMode;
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
    get activeJob(): JobProgressEvent | undefined {
      return activeJob;
    },
    get batchResult(): RemoveBgBatchResult | null {
      return batchResult;
    },
    get resultSummary(): WorkspaceResultSummary | null {
      return resultSummary;
    },
    get hasCpuFallbackWarning(): boolean {
      return hasCpuFallbackWarning;
    },
    get activeError(): IpcError | null {
      return activeError;
    },
    get skippedUploadCount(): number {
      return skippedUploadCount;
    },
    get totalOriginalBytes(): number {
      return totalOriginalBytes;
    },
    addFiles,
    addFolder,
    pickMoreFiles,
    pickMoreFolder,
    pickCustomBackgroundImage,
    selectItem,
    removeItem,
    clearAll,
    backToConfigure,
    updateOptions,
    setBackgroundMode,
    setSolidColorHex,
    startRemoveBg,
    cancelRemoveBg,
    saveRemovedImages,
    dismissError,
    dismissSaveResult,
  };
}
