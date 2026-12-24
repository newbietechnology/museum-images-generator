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
import { settingsStore } from "$lib/stores/settings.svelte";
import type {
  ConvertBatchResult,
  ConvertItemResult,
  ConvertOptions,
} from "$lib/types/convert";
import {
  isTerminalJobStatus,
  type IpcError,
  type JobProgressEvent,
  type SaveImagesResult,
} from "$lib/types/ipc";
import {
  SUPPORTED_IMAGE_EXTENSIONS,
  type BatchQueueItem,
  type WorkspaceResultSummary,
  type WorkspaceSelectedFiles,
  type WorkspaceStep,
} from "$lib/types/workspace";
import {
  buildConvertJobOptions,
  createDefaultConvertOptions,
  extensionsForConvertFormat,
  formatConvertFormatLabel,
  normalizeIcoSizes,
  parseConvertBatchResult,
  toggleIcoSize,
} from "$lib/utils/convert";
import { filterSupportedImagePaths, formatBytes } from "$lib/utils/files";

function formatConvertWarningText(item: ConvertItemResult): string | null {
  const warnings = item.warnings ?? [];
  if (warnings.includes("animated_gif_first_frame_only")) {
    return m.tools_convert_gif_warning();
  }
  if (warnings.includes("multi_page_tiff_first_page_only")) {
    return m.tools_convert_tiff_warning();
  }
  return null;
}

function mergeItemWithConvertResult(
  base: BatchQueueItem,
  result: ConvertItemResult,
): BatchQueueItem {
  const previewPath = !result.skipped && result.output_path
    ? result.output_path
    : base.inputPath;

  return {
    ...base,
    outputPath: result.output_path,
    previewSrc: base.previewSrc ?? toAssetSrc(previewPath),
    format: `${result.source_format} → ${result.target_format}`,
    width: result.width,
    height: result.height,
    originalSizeBytes: result.original_size_bytes,
    outputSizeBytes: result.skipped ? null : result.output_size_bytes,
    status: result.skipped ? "skipped" : "completed",
    warningText: formatConvertWarningText(result),
  };
}

export function useConvertWorkspace() {
  let rawItems = $state<BatchQueueItem[]>([]);
  let folderPaths = $state<Record<string, true | undefined>>({});
  let selectedItemId = $state<string | null>(null);
  let options = $state<ConvertOptions>(createDefaultConvertOptions());
  let activeJobId = $state<string | null>(null);
  let cancelling = $state(false);
  let isSaving = $state(false);
  let saveResult = $state<SaveImagesResult | null>(null);
  let invokeError = $state<IpcError | null>(null);
  let skippedUploadCount = $state(0);

  const activeJob = $derived<JobProgressEvent | undefined>(
    activeJobId ? jobsStore.getJob(activeJobId) : undefined,
  );

  const isRunning = $derived<boolean>(
    activeJob !== undefined && !isTerminalJobStatus(activeJob.status),
  );

  const batchResult = $derived<ConvertBatchResult | null>(
    activeJob?.status === "completed"
      ? parseConvertBatchResult(activeJob.result)
      : null,
  );

  const saveableItems = $derived<ConvertItemResult[]>(
    batchResult
      ? batchResult.items.filter(
          (entry) => !entry.skipped && entry.output_path.length > 0,
        )
      : [],
  );

  const canSave = $derived<boolean>(saveableItems.length > 0 && !isSaving);

  const jobError = $derived<IpcError | null>(
    activeJob?.status === "failed"
      ? resolveAppError(activeJob.error_code)
      : null,
  );

  const activeError = $derived<IpcError | null>(invokeError ?? jobError);

  const hasFolderItems = $derived<boolean>(
    rawItems.some((item) => Boolean(folderPaths[item.inputPath])),
  );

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

    const resultByInput: Record<string, ConvertItemResult | undefined> = {};
    for (const entry of batchResult.items) {
      resultByInput[entry.input_path] = entry;
    }

    const matchedInputs: Record<string, true | undefined> = {};
    const updatedExisting: BatchQueueItem[] = [];

    for (const item of rawItems) {
      const result = resultByInput[item.inputPath];
      if (result) {
        matchedInputs[item.inputPath] = true;
        updatedExisting.push(mergeItemWithConvertResult(item, result));
      } else if (!folderPaths[item.inputPath]) {
        updatedExisting.push(item);
      }
    }

    const expandedFromFolders: BatchQueueItem[] = batchResult.items
      .filter((entry) => !matchedInputs[entry.input_path])
      .map((entry) =>
        mergeItemWithConvertResult(
          {
            id: entry.input_path,
            inputPath: entry.input_path,
            previewSrc: toAssetSrc(entry.output_path || entry.input_path),
            status: "pending",
          },
          entry,
        ),
      );

    return [...updatedExisting, ...expandedFromFolders];
  });

  const selectedItem = $derived<BatchQueueItem | null>(
    items.find((item) => item.id === selectedItemId) ?? items[0] ?? null,
  );

  const selectedResultItem = $derived<ConvertItemResult | null>(
    batchResult && selectedItem
      ? (batchResult.items.find(
          (entry) => entry.input_path === selectedItem.inputPath,
        ) ??
          batchResult.items[0] ??
          null)
      : null,
  );

  const isBatchMode = $derived<boolean>(items.length > 1 || hasFolderItems);

  const hasAlphaItems = $derived<boolean>(
    items.some((item) => item.hasAlpha === true),
  );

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

  const firstConversionWarning = $derived.by<string | undefined>(() => {
    if (!batchResult) {
      return undefined;
    }
    for (const entry of batchResult.items) {
      const warning = formatConvertWarningText(entry);
      if (warning) {
        return warning;
      }
    }
    return undefined;
  });

  const resultSummary = $derived.by<WorkspaceResultSummary | null>(() => {
    if (!batchResult) {
      return null;
    }

    const outputPaths = batchResult.items
      .filter((entry) => !entry.skipped && entry.output_path.length > 0)
      .map((entry) => entry.output_path);

    const targetFormat =
      batchResult.items[0]?.target_format ?? options.format;
    const formatLabel = formatConvertFormatLabel(targetFormat);
    const beforeStr = formatBytes(batchResult.total_original_bytes);
    const afterStr = formatBytes(batchResult.total_output_bytes);
    const isBatch = batchResult.items.length > 1;

    const summaryText = isBatch
      ? m.tools_convert_batch_summary({
          count: batchResult.processed_count,
          format: formatLabel,
          before: beforeStr,
          after: afterStr,
        })
      : m.tools_convert_single_summary({
          format: formatLabel,
          before: beforeStr,
          after: afterStr,
        });

    return {
      mode: isBatch ? "batch" : "single",
      totalCount: batchResult.items.length,
      succeededCount: batchResult.processed_count,
      failedCount: 0,
      summaryText,
      warningText: firstConversionWarning,
      outputPaths,
    };
  });

  const totalOriginalBytes = $derived<number>(
    items.reduce((sum, item) => sum + (item.originalSizeBytes ?? 0), 0),
  );

  async function inspectItemMetadata(
    itemId: string,
    inputPath: string,
  ): Promise<void> {
    try {
      const info = await getImageInfo(inputPath);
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
          previewSrc: toAssetSrc(info.preview_path || inputPath),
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

    folderPaths = {
      ...folderPaths,
      [trimmed]: true,
    };

    const folderItem: BatchQueueItem = {
      id: trimmed,
      inputPath: trimmed,
      previewSrc: null,
      format: m.tools_convert_folder_badge(),
      status: "pending",
    };

    rawItems = [...rawItems, folderItem];
    if (!selectedItemId) {
      selectedItemId = folderItem.id;
    }
  }

  async function pickMoreFiles(): Promise<void> {
    const picked = await pickFilesDialog({
      multiple: true,
      extensions: SUPPORTED_IMAGE_EXTENSIONS,
    });
    if (picked.length === 0) {
      return;
    }
    const filtered = filterSupportedImagePaths(
      picked,
      SUPPORTED_IMAGE_EXTENSIONS,
    );
    await addFiles(filtered);
  }

  async function pickMoreFolder(): Promise<void> {
    const picked = await pickFolderDialog();
    if (picked) {
      addFolder(picked);
    }
  }

  function removeItem(id: string): void {
    const removed = rawItems.find((item) => item.id === id);
    const next = rawItems.filter((item) => item.id !== id);
    rawItems = next;
    saveResult = null;

    if (removed && folderPaths[removed.inputPath]) {
      const nextFolders = { ...folderPaths };
      delete nextFolders[removed.inputPath];
      folderPaths = nextFolders;
    }

    if (selectedItemId === id) {
      selectedItemId = next[0]?.id ?? null;
    }
    if (next.length === 0) {
      activeJobId = null;
      invokeError = null;
    }
  }

  function selectItem(id: string): void {
    selectedItemId = id;
  }

  function clearAll(): void {
    rawItems = [];
    folderPaths = {};
    selectedItemId = null;
    activeJobId = null;
    invokeError = null;
    saveResult = null;
    skippedUploadCount = 0;
  }

  function updateOptions(patch: Partial<ConvertOptions>): void {
    const nextIcoSizes =
      patch.ico_sizes !== undefined
        ? normalizeIcoSizes(patch.ico_sizes)
        : options.ico_sizes;

    options = {
      ...options,
      ...patch,
      ico_sizes: nextIcoSizes,
    };
  }

  function handleToggleIcoSize(size: number): void {
    options = {
      ...options,
      ico_sizes: toggleIcoSize(options.ico_sizes, size),
    };
  }

  async function startConvert(): Promise<void> {
    if (rawItems.length === 0 || isRunning) {
      return;
    }

    invokeError = null;
    saveResult = null;
    try {
      const outputConfig = settingsStore.settings.output;
      const handle = await jobsStore.enqueue("convert", {
        inputs: rawItems.map((item) => item.inputPath),
        output_dir: outputConfig.default_output_dir,
        options: buildConvertJobOptions(options, outputConfig),
      });
      activeJobId = handle.job_id;
    } catch (err) {
      invokeError = isIpcAppError(err)
        ? {
            code: err.code,
            messageKey: err.messageKey,
            message: err.message,
            recovery: err.recovery,
            details: err.details,
          }
        : resolveAppError("ErrUnknown");
    }
  }

  async function cancelConvert(): Promise<void> {
    if (!activeJobId || cancelling) {
      return;
    }
    cancelling = true;
    try {
      await jobsStore.cancel(activeJobId);
    } finally {
      cancelling = false;
    }
  }

  function backToConfigure(): void {
    activeJobId = null;
    invokeError = null;
    saveResult = null;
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

  async function saveConvertedImages(): Promise<void> {
    if (isSaving || saveableItems.length === 0) {
      return;
    }

    invokeError = null;

    if (saveableItems.length === 1) {
      const targetItem = saveableItems[0];
      const destinationPath = await pickSaveFileDialog({
        defaultPath: targetItem.output_path,
        extensions: extensionsForConvertFormat(targetItem.target_format),
      });
      if (!destinationPath) {
        return;
      }

      isSaving = true;
      try {
        saveResult = await saveImages({
          mode: "single_file",
          source_path: targetItem.output_path,
          destination_path: destinationPath,
        });
      } catch (err) {
        invokeError = isIpcAppError(err)
          ? {
              code: err.code,
              messageKey: err.messageKey,
              message: err.message,
              recovery: err.recovery,
              details: err.details,
            }
          : resolveAppError("ErrOutputNotWritable");
      } finally {
        isSaving = false;
      }
      return;
    }

    const destinationDir = await pickFolderDialog();
    if (!destinationDir) {
      return;
    }

    isSaving = true;
    try {
      saveResult = await saveImages({
        mode: "directory",
        source_paths: saveableItems.map((item) => item.output_path),
        destination_dir: destinationDir,
      });
    } catch (err) {
      invokeError = isIpcAppError(err)
        ? {
            code: err.code,
            messageKey: err.messageKey,
            message: err.message,
            recovery: err.recovery,
            details: err.details,
          }
        : resolveAppError("ErrOutputNotWritable");
    } finally {
      isSaving = false;
    }
  }

  return {
    get items(): BatchQueueItem[] {
      return items;
    },
    get selectedItem(): BatchQueueItem | null {
      return selectedItem;
    },
    get selectedResultItem(): ConvertItemResult | null {
      return selectedResultItem;
    },
    get selectedItemId(): string | null {
      return selectedItem?.id ?? null;
    },
    get isBatchMode(): boolean {
      return isBatchMode;
    },
    get hasFolderItems(): boolean {
      return hasFolderItems;
    },
    get hasAlphaItems(): boolean {
      return hasAlphaItems;
    },
    get step(): WorkspaceStep {
      return step;
    },
    get options(): ConvertOptions {
      return options;
    },
    get activeJob(): JobProgressEvent | undefined {
      return activeJob;
    },
    get isRunning(): boolean {
      return isRunning;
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
    get batchResult(): ConvertBatchResult | null {
      return batchResult;
    },
    get resultSummary(): WorkspaceResultSummary | null {
      return resultSummary;
    },
    get hasConversionWarning(): boolean {
      return firstConversionWarning !== undefined;
    },
    get totalOriginalBytes(): number {
      return totalOriginalBytes;
    },
    get activeError(): IpcError | null {
      return activeError;
    },
    get skippedUploadCount(): number {
      return skippedUploadCount;
    },
    addFiles,
    addFolder,
    pickMoreFiles,
    pickMoreFolder,
    removeItem,
    selectItem,
    clearAll,
    updateOptions,
    toggleIcoSize: handleToggleIcoSize,
    startConvert,
    cancelConvert,
    backToConfigure,
    dismissError,
    dismissSaveResult,
    saveConvertedImages,
  };
}
