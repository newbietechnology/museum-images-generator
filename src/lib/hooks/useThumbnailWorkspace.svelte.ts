import {
  getImageInfo,
  isIpcAppError,
  listenYtPreviewDownloadProgress,
  pickFolderDialog,
  pickSaveFileDialog,
  resolveAppError,
  revealInExplorer,
  saveImages,
  toAssetSrc,
  ytCancelPreviewDownload,
  ytCaptureTimelineTake,
  ytDiscardStagedSession,
  ytDownloadOfficialThumbnail,
  ytFetchMetadata,
  ytPrepareLocalVideo,
  ytPrepareYoutubeVideo,
  ytRemoveTimelineTake,
} from "$lib/ipc";
import * as m from "$lib/paraglide/messages";
import { jobsStore } from "$lib/stores/jobs.svelte";
import { modelsStore } from "$lib/stores/models.svelte";
import { settingsStore } from "$lib/stores/settings.svelte";
import {
  isTerminalJobStatus,
  type IpcError,
  type JobProgressEvent,
  type SaveImagesResult,
} from "$lib/types/ipc";
import {
  THUMBNAIL_DEFAULT_COUNT,
  THUMBNAIL_MAX_TIMELINE_TAKES,
  type LocalVideoSession,
  type ThumbnailAnalyzeStage,
  type ThumbnailFlowStep,
  type ThumbnailFaceFile,
  type ThumbnailResultItem,
  type ThumbnailVideoSourceMode,
  type ThumbnailWizardStep,
  type TimelineTake,
  type YoutubeUrlValidationResult,
  type YtMetadata,
  type YtThumbnailQuality,
} from "$lib/types/thumbnail";
import type { WorkspaceSelectedFiles } from "$lib/types/workspace";
import { getBasename } from "$lib/utils/files";
import {
  buildThumbnailAnalyzePayload,
  clampThumbnailCount,
  extractThumbnailStageKey,
  isSupportedFaceFile,
  isSupportedLocalVideoFile,
  parseThumbnailJobResult,
  validateYoutubeUrl,
} from "$lib/utils/thumbnail";

function inferSaveExtension(outputPath: string): "png" | "jpg" {
  const lower = outputPath.trim().toLowerCase();
  return lower.endsWith(".png") ? "png" : "jpg";
}

function buildDefaultSaveName(item: ThumbnailResultItem): string {
  const ext = inferSaveExtension(item.output_path);
  return `thumbnail-${item.index + 1}.${ext}`;
}

export function useThumbnailWorkspace() {
  let flowStep = $state<ThumbnailFlowStep>("url");
  let sourceMode = $state<ThumbnailVideoSourceMode>("youtube");
  let urlInput = $state("");
  let urlTouched = $state(false);
  let isFetchingMetadata = $state(false);
  let metadata = $state<YtMetadata | null>(null);
  let metadataUrl = $state<string | null>(null);
  let metadataError = $state<IpcError | null>(null);

  let localVideo = $state<LocalVideoSession | null>(null);
  let localVideoSourcePath = $state<string | null>(null);
  let localVideoPreviewSrc = $state<string | null>(null);
  let isStagingLocalVideo = $state(false);
  let localVideoError = $state<string | null>(null);
  let localVideoConsumed = $state(false);

  let youtubeVideo = $state<LocalVideoSession | null>(null);
  let youtubeVideoPreviewSrc = $state<string | null>(null);
  let isDownloadingYoutubePreview = $state(false);
  let youtubePreviewProgress = $state(0);
  let youtubePreviewError = $state<IpcError | null>(null);
  let youtubeVideoConsumed = $state(false);
  let activePreviewDownloadUrl = $state<string | null>(null);

  let timelineTakes = $state<TimelineTake[]>([]);
  let isCapturingTake = $state(false);
  let continueGateWarning = $state<string | null>(null);

  let downloadingQuality = $state<YtThumbnailQuality | null>(null);
  let officialSavedPath = $state<string | null>(null);
  let officialError = $state<IpcError | null>(null);

  let faceFile = $state<ThumbnailFaceFile | null>(null);
  let faceSkippedCount = $state(0);

  let instructions = $state("");
  let outputCount = $state<number>(THUMBNAIL_DEFAULT_COUNT);

  let activeJobId = $state<string | null>(null);
  let cancelling = $state(false);
  let jobError = $state<IpcError | null>(null);
  let emptyResultWarning = $state(false);

  let results = $state<ThumbnailResultItem[]>([]);
  let sessionId = $state<string | null>(null);
  let usedVlmFallback = $state(false);
  let savingItemId = $state<string | null>(null);
  let isSavingAll = $state(false);
  let lastSaveResult = $state<SaveImagesResult | null>(null);
  let saveError = $state<IpcError | null>(null);

  let editingItemId = $state<string | null>(null);

  let fetchRequestSeq = 0;
  let previewDownloadSeq = 0;
  let localVideoRequestSeq = 0;
  let faceRequestSeq = 0;
  let lastHandledJobKey: string | null = null;

  const urlValidation = $derived<YoutubeUrlValidationResult>(
    validateYoutubeUrl(urlInput),
  );

  const normalizedUrl = $derived<string | null>(
    urlValidation.valid ? urlValidation.normalizedUrl : null,
  );

  const isMetadataFresh = $derived<boolean>(
    Boolean(metadata && normalizedUrl && metadataUrl === normalizedUrl),
  );

  const hasVlmModel = $derived<boolean>(
    modelsStore.isFeatureReady("yt_context_vlm"),
  );

  const hasRemoveBgModel = $derived<boolean>(
    modelsStore.isFeatureReady("remove_bg"),
  );

  const hasInpaintModel = $derived<boolean>(
    modelsStore.isFeatureReady("erase_object"),
  );

  const activeJob = $derived<JobProgressEvent | undefined>(
    activeJobId ? jobsStore.getJob(activeJobId) : undefined,
  );

  const isAnalyzing = $derived<boolean>(
    activeJob !== undefined && !isTerminalJobStatus(activeJob.status),
  );

  const analyzeStage = $derived<ThumbnailAnalyzeStage | null>(
    extractThumbnailStageKey(activeJob),
  );

  const editingItem = $derived<ThumbnailResultItem | null>(
    editingItemId
      ? (results.find((item) => item.id === editingItemId) ?? null)
      : null,
  );

  const wizardStep = $derived<ThumbnailWizardStep>(
    flowStep === "result" || flowStep === "edit" ? "analyzing" : flowStep,
  );

  $effect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;

    void listenYtPreviewDownloadProgress((event) => {
      if (
        disposed ||
        !isDownloadingYoutubePreview ||
        !activePreviewDownloadUrl ||
        event.url !== activePreviewDownloadUrl
      ) {
        return;
      }
      if (Number.isFinite(event.progress)) {
        youtubePreviewProgress = Math.min(1, Math.max(0, event.progress));
      }
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      disposed = true;
      unlisten?.();
      if (isDownloadingYoutubePreview) {
        void ytCancelPreviewDownload().catch(() => {});
      }
      if (localVideo && !localVideoConsumed) {
        void ytDiscardStagedSession(localVideo.session_id).catch(() => {});
      }
      if (youtubeVideo && !youtubeVideoConsumed) {
        void ytDiscardStagedSession(youtubeVideo.session_id).catch(() => {});
      }
    };
  });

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
    cancelling = false;

    if (job.status === "cancelled") {
      flowStep = "instructions";
      return;
    }

    if (job.status === "failed") {
      jobError = resolveAppError(job.error_code ?? "ErrUnknown", job.error_message ?? null);
      return;
    }

    const parsed = parseThumbnailJobResult(
      job.result,
      sourceMode === "local" ? localVideo?.file_name : metadata?.title,
    );
    if (!parsed || parsed.items.length === 0) {
      emptyResultWarning = true;
      return;
    }

    sessionId = parsed.session_id;
    results = parsed.items.map((item) => ({
      ...item,
      preview_src: toAssetSrc(item.output_path),
      ...(item.background_path
        ? { background_preview_src: toAssetSrc(item.background_path) }
        : {}),
      ...(item.face_layer_path
        ? { face_layer_preview_src: toAssetSrc(item.face_layer_path) }
        : {}),
    }));
    usedVlmFallback = parsed.used_vlm_fallback || !hasVlmModel;
    emptyResultWarning = false;
    jobError = null;
    flowStep = "result";
  });

  async function discardActiveLocalSession(): Promise<void> {
    if (!localVideo || localVideoConsumed) {
      return;
    }
    const idToDiscard = localVideo.session_id;
    localVideoConsumed = true;
    try {
      await ytDiscardStagedSession(idToDiscard);
    } catch {
      // Non-fatal: RAII Drop guard and startup sweep ensure no leftover cache dirs.
    }
  }

  async function discardActiveYoutubePreviewSession(): Promise<void> {
    if (!youtubeVideo || youtubeVideoConsumed) {
      return;
    }
    const idToDiscard = youtubeVideo.session_id;
    youtubeVideoConsumed = true;
    try {
      await ytDiscardStagedSession(idToDiscard);
    } catch {
      // Non-fatal: RAII Drop guard and startup sweep ensure no leftover cache dirs.
    }
  }

  async function cancelYoutubePreviewDownload(): Promise<void> {
    previewDownloadSeq += 1;
    const wasDownloading = isDownloadingYoutubePreview;
    isDownloadingYoutubePreview = false;
    activePreviewDownloadUrl = null;
    youtubePreviewProgress = 0;
    if (wasDownloading) {
      try {
        await ytCancelPreviewDownload();
      } catch {
        // Non-fatal in non-Tauri environments.
      }
    }
  }

  async function downloadYoutubePreview(
    targetUrl: string,
  ): Promise<LocalVideoSession | null> {
    const seq = ++previewDownloadSeq;
    await discardActiveYoutubePreviewSession();
    youtubeVideo = null;
    youtubeVideoPreviewSrc = null;
    youtubeVideoConsumed = false;
    youtubePreviewError = null;
    youtubePreviewProgress = 0;
    activePreviewDownloadUrl = targetUrl;
    isDownloadingYoutubePreview = true;
    timelineTakes = [];
    continueGateWarning = null;

    try {
      const staged = await ytPrepareYoutubeVideo(targetUrl);
      if (seq !== previewDownloadSeq) {
        void ytDiscardStagedSession(staged.session_id).catch(() => {});
        return null;
      }
      youtubeVideo = staged;
      youtubeVideoPreviewSrc = toAssetSrc(staged.staged_video_path);
      youtubeVideoConsumed = false;
      youtubePreviewProgress = 1;
      youtubePreviewError = null;
      return staged;
    } catch (err) {
      if (seq !== previewDownloadSeq) {
        return null;
      }
      youtubeVideo = null;
      youtubeVideoPreviewSrc = null;
      youtubeVideoConsumed = false;
      if (isIpcAppError(err) && err.code === "ErrCancelled") {
        youtubePreviewError = null;
        return null;
      }
      youtubePreviewError = isIpcAppError(err)
        ? err
        : resolveAppError(
            "ErrYtUnavailable",
            err instanceof Error ? err.message : null,
          );
      return null;
    } finally {
      if (seq === previewDownloadSeq) {
        isDownloadingYoutubePreview = false;
        activePreviewDownloadUrl = null;
      }
    }
  }

  async function retryYoutubePreviewDownload(): Promise<LocalVideoSession | null> {
    if (!normalizedUrl) {
      return null;
    }
    return downloadYoutubePreview(normalizedUrl);
  }

  function setSourceMode(mode: ThumbnailVideoSourceMode): void {
    if (sourceMode === mode) {
      return;
    }
    if (sourceMode === "youtube") {
      void cancelYoutubePreviewDownload();
    }
    sourceMode = mode;
    timelineTakes = [];
    localVideoError = null;
    metadataError = null;
    continueGateWarning = null;
  }

  function setUrl(value: string): void {
    urlInput = value;
    metadataError = null;
    officialError = null;
    continueGateWarning = null;

    const nextValidation = validateYoutubeUrl(value);
    const nextNormalized = nextValidation.valid
      ? nextValidation.normalizedUrl
      : null;

    if (
      (metadataUrl && nextNormalized !== metadataUrl) ||
      (activePreviewDownloadUrl && nextNormalized !== activePreviewDownloadUrl)
    ) {
      void cancelYoutubePreviewDownload();
      void discardActiveYoutubePreviewSession();
      metadata = null;
      metadataUrl = null;
      youtubeVideo = null;
      youtubeVideoPreviewSrc = null;
      youtubePreviewError = null;
      officialSavedPath = null;
      if (sourceMode === "youtube") {
        timelineTakes = [];
      }
    }
  }

  async function selectLocalVideoFiles(
    selected: WorkspaceSelectedFiles,
  ): Promise<LocalVideoSession | null> {
    localVideoError = null;
    continueGateWarning = null;
    const validPath = selected.paths.find((path) =>
      isSupportedLocalVideoFile(path),
    );
    if (!validPath) {
      localVideoError = m.tools_thumbnail_local_video_invalid_error();
      return null;
    }

    const seq = ++localVideoRequestSeq;
    isStagingLocalVideo = true;
    await discardActiveLocalSession();
    timelineTakes = [];

    try {
      const staged = await ytPrepareLocalVideo(validPath);
      if (seq !== localVideoRequestSeq) {
        void ytDiscardStagedSession(staged.session_id).catch(() => {});
        return null;
      }
      localVideo = staged;
      localVideoSourcePath = validPath;
      localVideoPreviewSrc = toAssetSrc(staged.staged_video_path);
      localVideoConsumed = false;
      localVideoError = null;
      return staged;
    } catch (err) {
      if (seq !== localVideoRequestSeq) {
        return null;
      }
      localVideo = null;
      localVideoSourcePath = null;
      localVideoPreviewSrc = null;
      localVideoConsumed = false;
      localVideoError = isIpcAppError(err)
        ? err.message
        : m.tools_thumbnail_local_video_invalid_error();
      return null;
    } finally {
      if (seq === localVideoRequestSeq) {
        isStagingLocalVideo = false;
      }
    }
  }

  async function clearLocalVideo(): Promise<void> {
    localVideoRequestSeq += 1;
    await discardActiveLocalSession();
    localVideo = null;
    localVideoSourcePath = null;
    localVideoPreviewSrc = null;
    localVideoConsumed = false;
    localVideoError = null;
    continueGateWarning = null;
    timelineTakes = [];
  }

  async function captureTimelineTake(
    timestampSec: number,
  ): Promise<TimelineTake | null> {
    if (
      isCapturingTake ||
      timelineTakes.length >= THUMBNAIL_MAX_TIMELINE_TAKES
    ) {
      return null;
    }
    const clampedTs = Math.max(0, Number.isFinite(timestampSec) ? timestampSec : 0);
    const activeSession = sourceMode === "local" ? localVideo : youtubeVideo;
    if (!activeSession) {
      return null;
    }

    isCapturingTake = true;
    localVideoError = null;
    try {
      const take = await ytCaptureTimelineTake(activeSession.session_id, clampedTs);
      const enriched: TimelineTake = {
        ...take,
        preview_src: toAssetSrc(take.preview_path),
      };
      timelineTakes = [...timelineTakes, enriched];
      continueGateWarning = null;
      return enriched;
    } catch (err) {
      const msg = isIpcAppError(err)
        ? err.message
        : m.tools_thumbnail_local_video_invalid_error();
      if (sourceMode === "local") {
        localVideoError = msg;
      } else {
        youtubePreviewError = isIpcAppError(err)
          ? err
          : resolveAppError("ErrImageDecode", msg);
      }
      return null;
    } finally {
      isCapturingTake = false;
    }
  }

  async function removeTimelineTake(takeId: string): Promise<void> {
    const exists = timelineTakes.some((entry) => entry.take_id === takeId);
    if (!exists) {
      return;
    }
    timelineTakes = timelineTakes.filter((entry) => entry.take_id !== takeId);
    const activeSession = sourceMode === "local" ? localVideo : youtubeVideo;
    const isConsumed =
      sourceMode === "local" ? localVideoConsumed : youtubeVideoConsumed;
    if (activeSession && !isConsumed) {
      try {
        await ytRemoveTimelineTake(activeSession.session_id, takeId);
      } catch {
        // Already removed from UI list; backend cleanup runs on session completion/discard.
      }
    }
  }

  function markUrlTouched(): void {
    urlTouched = true;
  }

  async function fetchVideoMetadata(): Promise<YtMetadata | null> {
    urlTouched = true;
    const validation = validateYoutubeUrl(urlInput);
    if (!validation.valid) {
      metadata = null;
      metadataUrl = null;
      return null;
    }

    const seq = ++fetchRequestSeq;
    isFetchingMetadata = true;
    metadataError = null;
    officialError = null;
    officialSavedPath = null;

    try {
      const fetched = await ytFetchMetadata(validation.normalizedUrl);
      if (seq !== fetchRequestSeq) {
        return null;
      }
      metadata = fetched;
      metadataUrl = validation.normalizedUrl;
      continueGateWarning = null;
      // Auto-download <=720p preview video so Timeline Takes renders the live <video> player.
      void downloadYoutubePreview(validation.normalizedUrl);
      return fetched;
    } catch (err) {
      if (seq !== fetchRequestSeq) {
        return null;
      }
      metadata = null;
      metadataUrl = null;
      metadataError = isIpcAppError(err)
        ? err
        : resolveAppError("ErrYtUnavailable", err instanceof Error ? err.message : null);
      return null;
    } finally {
      if (seq === fetchRequestSeq) {
        isFetchingMetadata = false;
      }
    }
  }

  function continueFromUrl(): boolean {
    if (sourceMode === "local") {
      if (!localVideo || isStagingLocalVideo) {
        continueGateWarning = m.tools_thumbnail_continue_gate_local_video();
        return false;
      }
      if (timelineTakes.length === 0) {
        continueGateWarning = m.tools_thumbnail_continue_gate_takes();
        return false;
      }
      continueGateWarning = null;
      flowStep = "face";
      return true;
    }

    urlTouched = true;
    const validation = validateYoutubeUrl(urlInput);
    if (!validation.valid) {
      continueGateWarning = m.tools_thumbnail_continue_gate_youtube_video();
      return false;
    }
    if (!isMetadataFresh || !youtubeVideo || isDownloadingYoutubePreview) {
      continueGateWarning = m.tools_thumbnail_continue_gate_youtube_video();
      return false;
    }
    if (timelineTakes.length === 0) {
      continueGateWarning = m.tools_thumbnail_continue_gate_takes();
      return false;
    }

    continueGateWarning = null;
    flowStep = "face";
    return true;
  }

  async function downloadOfficialThumbnail(
    quality: YtThumbnailQuality,
  ): Promise<string | null> {
    if (!normalizedUrl || downloadingQuality !== null) {
      return null;
    }

    officialError = null;
    const defaultDir = settingsStore.settings.output.default_output_dir ?? undefined;
    const targetDir = await pickFolderDialog(defaultDir);
    if (!targetDir) {
      return null;
    }

    downloadingQuality = quality;
    try {
      const savedPath = await ytDownloadOfficialThumbnail(
        normalizedUrl,
        quality,
        targetDir,
      );
      officialSavedPath = savedPath;
      return savedPath;
    } catch (err) {
      officialError = isIpcAppError(err)
        ? err
        : resolveAppError(
            "ErrOutputNotWritable",
            err instanceof Error ? err.message : null,
          );
      return null;
    } finally {
      downloadingQuality = null;
    }
  }

  function selectFaceFiles(selected: WorkspaceSelectedFiles): void {
    faceSkippedCount = selected.skippedCount;
    const validPath = selected.paths.find((path) => isSupportedFaceFile(path));
    if (!validPath) {
      if (selected.paths.length > 0) {
        faceSkippedCount += selected.paths.length;
      }
      return;
    }

    const seq = ++faceRequestSeq;
    faceFile = {
      path: validPath,
      name: getBasename(validPath),
      previewSrc: toAssetSrc(validPath),
    };

    void getImageInfo(validPath)
      .then((info) => {
        if (seq !== faceRequestSeq || faceFile?.path !== validPath) {
          return;
        }
        faceFile = {
          path: validPath,
          name: getBasename(validPath),
          previewSrc: toAssetSrc(info.preview_path || validPath),
          width: info.width,
          height: info.height,
          sizeBytes: info.size_bytes,
        };
      })
      .catch(() => {
        // Keep direct convertFileSrc preview when image probe is unavailable.
      });
  }

  function clearFaceFile(): void {
    faceRequestSeq += 1;
    faceFile = null;
    faceSkippedCount = 0;
  }

  function setInstructions(value: string): void {
    instructions = value;
  }

  function setOutputCount(value: number): void {
    outputCount = clampThumbnailCount(value);
  }

  function goToStep(step: ThumbnailWizardStep): void {
    if (isAnalyzing) {
      return;
    }
    jobError = null;
    emptyResultWarning = false;
    flowStep = step;
  }

  async function startGeneration(): Promise<boolean> {
    const isLocalReady = sourceMode === "local" && localVideo !== null;
    const isYoutubeReady = sourceMode === "youtube" && normalizedUrl !== null;
    if ((!isLocalReady && !isYoutubeReady) || isAnalyzing) {
      return false;
    }

    activeJobId = null;
    jobError = null;
    emptyResultWarning = false;
    lastSaveResult = null;
    saveError = null;
    cancelling = false;
    lastHandledJobKey = null;

    const takeTimestamps = timelineTakes.map((entry) => entry.timestamp_sec);
    const stagedYoutubeId =
      !isLocalReady && youtubeVideo && !youtubeVideoConsumed
        ? youtubeVideo.session_id
        : null;
    const payload = buildThumbnailAnalyzePayload(
      isLocalReady && localVideo
        ? {
            session_id: localVideoConsumed ? null : localVideo.session_id,
            local_video_path:
              localVideoSourcePath ?? localVideo.staged_video_path,
            manual_take_timestamps: takeTimestamps,
            face_path: faceFile?.path ?? null,
            instructions,
            output_count: outputCount,
          }
        : {
            url: normalizedUrl,
            session_id: stagedYoutubeId,
            manual_take_timestamps: takeTimestamps,
            face_path: faceFile?.path ?? null,
            instructions,
            output_count: outputCount,
            metadata,
          },
    );

    if (isLocalReady) {
      // Backend takes ownership of the staged temp session and auto-cleans on finish/cancel/error.
      localVideoConsumed = true;
    } else if (stagedYoutubeId) {
      youtubeVideoConsumed = true;
    }

    flowStep = "analyzing";

    try {
      const handle = await jobsStore.enqueue("yt_analyze", payload);
      activeJobId = handle.job_id;
      return true;
    } catch (err) {
      jobError = isIpcAppError(err)
        ? err
        : resolveAppError("ErrUnknown", err instanceof Error ? err.message : null);
      return false;
    }
  }

  async function cancelGeneration(): Promise<void> {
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

  async function saveResultItem(
    item: ThumbnailResultItem,
  ): Promise<SaveImagesResult | null> {
    if (savingItemId !== null || isSavingAll) {
      return null;
    }

    saveError = null;
    const ext = inferSaveExtension(item.output_path);
    const destinationPath = await pickSaveFileDialog({
      defaultPath: buildDefaultSaveName(item),
      extensions: [ext, ext === "png" ? "jpg" : "png"],
    });
    if (!destinationPath) {
      return null;
    }

    savingItemId = item.id;
    try {
      const saved = await saveImages({
        mode: "single_file",
        source_path: item.output_path,
        destination_path: destinationPath,
      });
      if (saved.saved_count === 0 && saved.failures.length > 0) {
        saveError = resolveAppError(
          saved.failures[0].error_code,
          saved.failures[0].message,
        );
      } else {
        lastSaveResult = saved;
      }
      return saved;
    } catch (err) {
      saveError = isIpcAppError(err)
        ? err
        : resolveAppError(
            "ErrOutputNotWritable",
            err instanceof Error ? err.message : null,
          );
      return null;
    } finally {
      savingItemId = null;
    }
  }

  async function saveAllResults(): Promise<SaveImagesResult | null> {
    if (results.length === 0 || savingItemId !== null || isSavingAll) {
      return null;
    }

    saveError = null;
    const defaultDir = settingsStore.settings.output.default_output_dir ?? undefined;
    const destinationDir = await pickFolderDialog(defaultDir);
    if (!destinationDir) {
      return null;
    }

    isSavingAll = true;
    try {
      const saved = await saveImages({
        mode: "directory",
        source_paths: results.map((item) => item.output_path),
        destination_dir: destinationDir,
      });
      if (saved.saved_count === 0 && saved.failures.length > 0) {
        saveError = resolveAppError(
          saved.failures[0].error_code,
          saved.failures[0].message,
        );
      } else {
        lastSaveResult = saved;
      }
      return saved;
    } catch (err) {
      saveError = isIpcAppError(err)
        ? err
        : resolveAppError(
            "ErrOutputNotWritable",
            err instanceof Error ? err.message : null,
          );
      return null;
    } finally {
      isSavingAll = false;
    }
  }

  async function revealSavedPath(path: string): Promise<void> {
    try {
      await revealInExplorer(path);
    } catch {
      // Non-fatal in non-Tauri environments.
    }
  }

  function openEditor(itemId: string): void {
    const exists = results.some((item) => item.id === itemId);
    if (!exists) {
      return;
    }
    editingItemId = itemId;
    flowStep = "edit";
  }

  function closeEditor(): void {
    editingItemId = null;
    flowStep = results.length > 0 ? "result" : "url";
  }

  function updateEditedResultItem(
    itemId: string,
    patch: Partial<ThumbnailResultItem>,
  ): void {
    results = results.map((entry) =>
      entry.id === itemId ? { ...entry, ...patch } : entry,
    );
  }

  function startOver(): void {
    void cancelYoutubePreviewDownload();
    void discardActiveLocalSession();
    void discardActiveYoutubePreviewSession();
    fetchRequestSeq += 1;
    previewDownloadSeq += 1;
    localVideoRequestSeq += 1;
    faceRequestSeq += 1;
    flowStep = "url";
    sourceMode = "youtube";
    urlInput = "";
    urlTouched = false;
    isFetchingMetadata = false;
    metadata = null;
    metadataUrl = null;
    metadataError = null;
    localVideo = null;
    localVideoSourcePath = null;
    localVideoPreviewSrc = null;
    isStagingLocalVideo = false;
    localVideoError = null;
    localVideoConsumed = false;
    youtubeVideo = null;
    youtubeVideoPreviewSrc = null;
    isDownloadingYoutubePreview = false;
    youtubePreviewProgress = 0;
    youtubePreviewError = null;
    youtubeVideoConsumed = false;
    activePreviewDownloadUrl = null;
    timelineTakes = [];
    isCapturingTake = false;
    continueGateWarning = null;
    downloadingQuality = null;
    officialSavedPath = null;
    officialError = null;
    faceFile = null;
    faceSkippedCount = 0;
    instructions = "";
    outputCount = THUMBNAIL_DEFAULT_COUNT;
    activeJobId = null;
    cancelling = false;
    jobError = null;
    emptyResultWarning = false;
    results = [];
    sessionId = null;
    usedVlmFallback = false;
    savingItemId = null;
    isSavingAll = false;
    lastSaveResult = null;
    saveError = null;
    editingItemId = null;
    lastHandledJobKey = null;
  }

  return {
    get flowStep() {
      return flowStep;
    },
    get wizardStep() {
      return wizardStep;
    },
    get sourceMode() {
      return sourceMode;
    },
    get urlInput() {
      return urlInput;
    },
    get urlTouched() {
      return urlTouched;
    },
    get urlValidation() {
      return urlValidation;
    },
    get normalizedUrl() {
      return normalizedUrl;
    },
    get isFetchingMetadata() {
      return isFetchingMetadata;
    },
    get metadata() {
      return metadata;
    },
    get isMetadataFresh() {
      return isMetadataFresh;
    },
    get metadataError() {
      return metadataError;
    },
    get localVideo() {
      return localVideo;
    },
    get localVideoPreviewSrc() {
      return localVideoPreviewSrc;
    },
    get isStagingLocalVideo() {
      return isStagingLocalVideo;
    },
    get localVideoError() {
      return localVideoError;
    },
    get youtubeVideo() {
      return youtubeVideo;
    },
    get youtubeVideoPreviewSrc() {
      return youtubeVideoPreviewSrc;
    },
    get isDownloadingYoutubePreview() {
      return isDownloadingYoutubePreview;
    },
    get youtubePreviewProgress() {
      return youtubePreviewProgress;
    },
    get youtubePreviewError() {
      return youtubePreviewError;
    },
    get timelineTakes() {
      return timelineTakes;
    },
    get isCapturingTake() {
      return isCapturingTake;
    },
    get continueGateWarning() {
      return continueGateWarning;
    },
    get downloadingQuality() {
      return downloadingQuality;
    },
    get officialSavedPath() {
      return officialSavedPath;
    },
    get officialError() {
      return officialError;
    },
    get faceFile() {
      return faceFile;
    },
    get faceSkippedCount() {
      return faceSkippedCount;
    },
    get instructions() {
      return instructions;
    },
    get outputCount() {
      return outputCount;
    },
    get hasVlmModel() {
      return hasVlmModel;
    },
    get hasRemoveBgModel() {
      return hasRemoveBgModel;
    },
    get hasInpaintModel() {
      return hasInpaintModel;
    },
    get sessionId() {
      return sessionId;
    },
    get activeJob() {
      return activeJob;
    },
    get isAnalyzing() {
      return isAnalyzing;
    },
    get analyzeStage() {
      return analyzeStage;
    },
    get cancelling() {
      return cancelling;
    },
    get jobError() {
      return jobError;
    },
    get emptyResultWarning() {
      return emptyResultWarning;
    },
    get results() {
      return results;
    },
    get usedVlmFallback() {
      return usedVlmFallback;
    },
    get savingItemId() {
      return savingItemId;
    },
    get isSavingAll() {
      return isSavingAll;
    },
    get lastSaveResult() {
      return lastSaveResult;
    },
    get saveError() {
      return saveError;
    },
    get editingItem() {
      return editingItem;
    },
    setSourceMode,
    setUrl,
    markUrlTouched,
    fetchVideoMetadata,
    cancelYoutubePreviewDownload,
    retryYoutubePreviewDownload,
    selectLocalVideoFiles,
    clearLocalVideo,
    captureTimelineTake,
    removeTimelineTake,
    continueFromUrl,
    downloadOfficialThumbnail,
    selectFaceFiles,
    clearFaceFile,
    setInstructions,
    setOutputCount,
    goToStep,
    startGeneration,
    cancelGeneration,
    saveResultItem,
    saveAllResults,
    revealSavedPath,
    openEditor,
    closeEditor,
    updateEditedResultItem,
    startOver,
  };
}
