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
import {
  COMPRESS_SUPPORTED_EXTENSIONS,
  type CompressBatchResult,
  type CompressItemResult,
  type CompressOptions,
  type CompressPreset,
  type ResolvedCompressFormat,
} from "$lib/types/compress";
import {
  isTerminalJobStatus,
  type IpcError,
  type JobProgressEvent,
  type SaveImagesResult,
} from "$lib/types/ipc";
import type {
  BatchQueueItem,
  WorkspaceResultSummary,
  WorkspaceSelectedFiles,
  WorkspaceStep,
} from "$lib/types/workspace";
import {
  applyCompressPreset,
  buildCompressJobOptions,
  createDefaultCompressOptions,
  formatSavedPercentNumber,
  parseCompressBatchResult,
} from "$lib/utils/compress";
import { filterSupportedImagePaths, formatBytes } from "$lib/utils/files";

function formatWarningText(item: CompressItemResult): string | null {
  const warnings = item.warnings ?? [];
  if (item.kept_original) {
    return m.tools_compress_kept_original_badge();
  }
  if (warnings.includes("output_larger_than_original") || item.bytes_saved < 0) {
    return m.tools_compress_larger_warning();
  }
  return null;
}

function extensionsForFormat(format: ResolvedCompressFormat): string[] {
  switch (format) {
    case "jpeg":
      return ["jpg", "jpeg"];
    case "png":
      return ["png"];
    case "webp":
      return ["webp"];
    case "avif":
      return ["avif"];
  }
}

export function useCompressWorkspace() {
  let rawItems = $state<BatchQueueItem[]>([]);
  let selectedItemId = $state<string | null>(null);
  let options = $state<CompressOptions>(createDefaultCompressOptions());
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

  const rawBatchResult = $derived<CompressBatchResult | null>(
    activeJob?.status === "completed"
      ? parseCompressBatchResult(activeJob.result)
      : null,
  );

  const batchResult = $derived.by<CompressBatchResult | null>(() => {
    if (!rawBatchResult || rawItems.length === 0) {
      return null;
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
    let totalOriginal = 0;
    let totalCompressed = 0;

    for (const entry of remainingItems) {
      if (entry.skipped) {
        skippedCount += 1;
      } else {
        processedCount += 1;
        totalOriginal += entry.original_size_bytes;
        totalCompressed += entry.compressed_size_bytes;
      }
    }

    const totalBytesSaved = totalOriginal - totalCompressed;
    const totalPercentSaved =
      totalOriginal > 0
        ? Math.round((totalBytesSaved / totalOriginal) * 10000) / 100
        : 0;

    return {
      processed_count: processedCount,
      skipped_count: skippedCount,
      total_original_bytes: totalOriginal,
      total_compressed_bytes: totalCompressed,
      total_bytes_saved: totalBytesSaved,
      total_percent_saved: totalPercentSaved,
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

    const resultByInput: Record<string, CompressItemResult | undefined> = {};
    for (const entry of batchResult.items) {
      resultByInput[entry.input_path] = entry;
    }

    return rawItems.map((item) => {
      const result = resultByInput[item.inputPath];
      if (!result) {
        return item;
      }
      return {
        ...item,
        outputPath: result.output_path,
        format: result.format,
        width: result.width,
        height: result.height,
        originalSizeBytes: result.original_size_bytes,
        outputSizeBytes: result.skipped ? null : result.compressed_size_bytes,
        bytesSaved: result.skipped ? null : result.bytes_saved,
        percentSaved: result.skipped ? null : result.percent_saved,
        status: result.skipped ? "skipped" : "completed",
        warningText: formatWarningText(result),
      };
    });
  });

  const selectedItem = $derived<BatchQueueItem | null>(
    items.find((item) => item.id === selectedItemId) ?? items[0] ?? null,
  );

  const isBatchMode = $derived<boolean>(items.length > 1);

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

  const hasLargerOutputWarning = $derived<boolean>(
    batchResult !== null &&
      batchResult.items.some(
        (item) =>
          !item.skipped &&
          (item.bytes_saved < 0 ||
            (item.warnings ?? []).includes("output_larger_than_original")),
      ),
  );

  const saveableItems = $derived<CompressItemResult[]>(
    batchResult
      ? batchResult.items.filter(
          (item) => !item.skipped && item.output_path.length > 0,
        )
      : [],
  );

  const canSave = $derived<boolean>(saveableItems.length > 0 && !isSaving);

  const keptOriginalCount = $derived<number>(
    batchResult
      ? batchResult.items.filter((item) => !item.skipped && item.kept_original)
          .length
      : 0,
  );

  const resultSummary = $derived.by<WorkspaceResultSummary | null>(() => {
    if (!batchResult) {
      return null;
    }

    const outputPaths = batchResult.items
      .filter((item) => !item.skipped && item.output_path.length > 0)
      .map((item) => item.output_path);

    const beforeStr = formatBytes(batchResult.total_original_bytes);
    const afterStr = formatBytes(batchResult.total_compressed_bytes);

    let summaryText: string;
    if (batchResult.total_bytes_saved >= 0) {
      summaryText = m.tools_compress_saved_summary({
        percent: formatSavedPercentNumber(batchResult.total_percent_saved),
        before: beforeStr,
        after: afterStr,
      });
    } else {
      summaryText = m.tools_compress_larger_delta({
        percent: formatSavedPercentNumber(
          Math.abs(batchResult.total_percent_saved),
        ),
        before: beforeStr,
        after: afterStr,
      });
    }

    return {
      mode: batchResult.items.length > 1 ? "batch" : "single",
      totalCount: batchResult.items.length,
      succeededCount: batchResult.processed_count,
      failedCount: 0,
      summaryText,
      warningText: hasLargerOutputWarning
        ? m.tools_compress_larger_warning()
        : undefined,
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

  async function pickMoreFiles(): Promise<void> {
    const picked = await pickFilesDialog({
      multiple: true,
      extensions: COMPRESS_SUPPORTED_EXTENSIONS,
    });
    if (picked.length === 0) {
      return;
    }
    const filtered = filterSupportedImagePaths(
      picked,
      COMPRESS_SUPPORTED_EXTENSIONS,
    );
    await addFiles(filtered);
  }

  function removeItem(id: string): void {
    const next = rawItems.filter((item) => item.id !== id);
    rawItems = next;
    saveResult = null;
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
    selectedItemId = null;
    activeJobId = null;
    invokeError = null;
    saveResult = null;
    skippedUploadCount = 0;
  }

  function setPreset(preset: CompressPreset): void {
    options = applyCompressPreset(options, preset);
  }

  function updateOptions(patch: Partial<CompressOptions>): void {
    options = {
      ...options,
      ...patch,
      max_dimension: null,
    };
  }

  async function startCompress(): Promise<void> {
    if (rawItems.length === 0 || isRunning) {
      return;
    }

    invokeError = null;
    saveResult = null;
    try {
      const handle = await jobsStore.enqueue("compress", {
        inputs: rawItems.map((item) => item.inputPath),
        output_dir: null,
        options: buildCompressJobOptions(options),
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

  async function cancelCompress(): Promise<void> {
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

  async function saveCompressedImages(): Promise<void> {
    if (isSaving || saveableItems.length === 0) {
      return;
    }

    invokeError = null;

    if (saveableItems.length === 1) {
      const targetItem = saveableItems[0];
      const destinationPath = await pickSaveFileDialog({
        defaultPath: targetItem.output_path,
        extensions: extensionsForFormat(targetItem.format),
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
    get selectedItemId(): string | null {
      return selectedItem?.id ?? null;
    },
    get isBatchMode(): boolean {
      return isBatchMode;
    },
    get step(): WorkspaceStep {
      return step;
    },
    get options(): CompressOptions {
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
    get keptOriginalCount(): number {
      return keptOriginalCount;
    },
    get batchResult(): CompressBatchResult | null {
      return batchResult;
    },
    get resultSummary(): WorkspaceResultSummary | null {
      return resultSummary;
    },
    get hasLargerOutputWarning(): boolean {
      return hasLargerOutputWarning;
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
    pickMoreFiles,
    removeItem,
    selectItem,
    clearAll,
    setPreset,
    updateOptions,
    startCompress,
    cancelCompress,
    backToConfigure,
    dismissError,
    dismissSaveResult,
    saveCompressedImages,
  };
}
