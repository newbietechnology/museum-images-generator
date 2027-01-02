<script lang="ts">
  import AlertCircleIcon from "@lucide/svelte/icons/alert-circle";
  import ArrowRightIcon from "@lucide/svelte/icons/arrow-right";
  import CameraIcon from "@lucide/svelte/icons/camera";
  import CaptionsIcon from "@lucide/svelte/icons/captions";
  import CheckCircle2Icon from "@lucide/svelte/icons/check-circle-2";
  import ClockIcon from "@lucide/svelte/icons/clock";
  import DownloadIcon from "@lucide/svelte/icons/download";
  import FilmIcon from "@lucide/svelte/icons/film";
  import FolderOpenIcon from "@lucide/svelte/icons/folder-open";
  import Link2Icon from "@lucide/svelte/icons/link-2";
  import ListVideoIcon from "@lucide/svelte/icons/list-video";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import PauseIcon from "@lucide/svelte/icons/pause";
  import PlayIcon from "@lucide/svelte/icons/play";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";
  import SearchIcon from "@lucide/svelte/icons/search";
  import SparklesIcon from "@lucide/svelte/icons/sparkles";
  import Trash2Icon from "@lucide/svelte/icons/trash-2";
  import UploadIcon from "@lucide/svelte/icons/upload";
  import XIcon from "@lucide/svelte/icons/x";
  import ThumbnailTosNotice from "$lib/components/thumbnail/ThumbnailTosNotice.svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import { Separator } from "$lib/components/ui/separator";
  import { listenFileDrop, pickFilesDialog } from "$lib/ipc/client";
  import * as m from "$lib/paraglide/messages";
  import type { IpcError } from "$lib/types/ipc";
  import {
    THUMBNAIL_LOCAL_VIDEO_EXTENSIONS,
    THUMBNAIL_MAX_TIMELINE_TAKES,
    type LocalVideoSession,
    type ThumbnailVideoSourceMode,
    type TimelineTake,
    type YoutubeUrlInvalidReason,
    type YoutubeUrlValidationResult,
    type YtMetadata,
    type YtThumbnailQuality,
  } from "$lib/types/thumbnail";
  import type { WorkspaceSelectedFiles } from "$lib/types/workspace";
  import { filterSupportedImagePaths } from "$lib/utils/files";
  import {
    formatVideoDuration,
    pickBestOfficialThumbnail,
  } from "$lib/utils/thumbnail";
  import { cn } from "$lib/utils.js";

  interface Props {
    sourceMode: ThumbnailVideoSourceMode;
    url: string;
    urlTouched: boolean;
    urlValidation: YoutubeUrlValidationResult;
    isFetchingMetadata: boolean;
    metadata: YtMetadata | null;
    metadataError: IpcError | null;
    downloadingQuality: YtThumbnailQuality | null;
    officialSavedPath: string | null;
    officialError: IpcError | null;
    localVideo: LocalVideoSession | null;
    localVideoPreviewSrc: string | null;
    isStagingLocalVideo: boolean;
    localVideoError: string | null;
    youtubeVideo?: LocalVideoSession | null;
    youtubeVideoPreviewSrc?: string | null;
    isDownloadingYoutubePreview?: boolean;
    youtubePreviewProgress?: number;
    youtubePreviewError?: IpcError | null;
    timelineTakes: readonly TimelineTake[];
    isCapturingTake: boolean;
    continueGateWarning?: string | null;
    onSourceModeChange: (mode: ThumbnailVideoSourceMode) => void;
    onUrlChange: (value: string) => void;
    onUrlBlur: () => void;
    onFetch: () => void | Promise<unknown>;
    onCancelYoutubePreview?: () => void | Promise<unknown>;
    onRetryYoutubePreview?: () => void | Promise<unknown>;
    onLocalVideoSelected: (selected: WorkspaceSelectedFiles) => void | Promise<unknown>;
    onClearLocalVideo: () => void | Promise<unknown>;
    onCaptureTake: (timestampSec: number) => void | Promise<unknown>;
    onRemoveTake: (takeId: string) => void | Promise<unknown>;
    onContinue: () => boolean | void | Promise<unknown>;
    onDownloadOfficial: (quality: YtThumbnailQuality) => void | Promise<unknown>;
    onRevealPath?: (path: string) => void | Promise<unknown>;
    class?: string;
  }

  let {
    sourceMode,
    url,
    urlTouched,
    urlValidation,
    isFetchingMetadata,
    metadata,
    metadataError,
    downloadingQuality,
    officialSavedPath,
    officialError,
    localVideo,
    localVideoPreviewSrc,
    isStagingLocalVideo,
    localVideoError,
    youtubeVideo = null,
    youtubeVideoPreviewSrc = null,
    isDownloadingYoutubePreview = false,
    youtubePreviewProgress = 0,
    youtubePreviewError = null,
    timelineTakes,
    isCapturingTake,
    continueGateWarning = null,
    onSourceModeChange,
    onUrlChange,
    onUrlBlur,
    onFetch,
    onCancelYoutubePreview,
    onRetryYoutubePreview,
    onLocalVideoSelected,
    onClearLocalVideo,
    onCaptureTake,
    onRemoveTake,
    onContinue,
    onDownloadOfficial,
    onRevealPath,
    class: className,
  }: Props = $props();

  const TOUR_STORAGE_KEY = "mig_thumbnail_video_edit_tour_dismissed";

  let urlInputEl: HTMLInputElement | null = $state(null);
  let videoEl: HTMLVideoElement | null = $state(null);
  let timelineTrackEl: HTMLDivElement | null = $state(null);

  let isDragActive = $state(false);
  let currentTimeSec = $state(0);
  let isPlaying = $state(false);
  let focusedTakeId = $state<string | null>(null);
  let liveAnnouncement = $state("");
  let tourDismissed = $state(readTourDismissed());

  function readTourDismissed(): boolean {
    if (typeof window === "undefined") {
      return false;
    }
    try {
      return window.localStorage.getItem(TOUR_STORAGE_KEY) === "1";
    } catch {
      return false;
    }
  }

  function dismissTour(): void {
    tourDismissed = true;
    if (typeof window !== "undefined") {
      try {
        window.localStorage.setItem(TOUR_STORAGE_KEY, "1");
      } catch {
        // Ignore storage quota / privacy-mode errors.
      }
    }
  }

  const validationErrorMessage = $derived.by<string | null>(() => {
    if (!urlTouched || urlValidation.valid) {
      return null;
    }
    return getInvalidUrlMessage(urlValidation.reason);
  });

  const showValidationError = $derived(validationErrorMessage !== null);

  const previewThumb = $derived(
    metadata ? pickBestOfficialThumbnail(metadata.thumbnails) : null,
  );

  const activeStagedVideo = $derived<LocalVideoSession | null>(
    sourceMode === "local" ? localVideo : youtubeVideo,
  );

  const activeVideoPreviewSrc = $derived<string | null>(
    sourceMode === "local" ? localVideoPreviewSrc : youtubeVideoPreviewSrc,
  );

  const activeDurationSec = $derived.by<number>(() => {
    if (activeStagedVideo && activeStagedVideo.duration_sec > 0) {
      return activeStagedVideo.duration_sec;
    }
    if (sourceMode === "youtube" && metadata) {
      return Math.max(metadata.duration_sec, 0);
    }
    return 0;
  });

  const hasPlayableVideo = $derived<boolean>(
    activeStagedVideo !== null &&
      Boolean(activeVideoPreviewSrc) &&
      activeDurationSec > 0,
  );

  const showTimelineCard = $derived<boolean>(
    hasPlayableVideo ||
      (sourceMode === "youtube" &&
        (isDownloadingYoutubePreview || youtubePreviewError !== null)),
  );

  const previewDownloadPercent = $derived(
    Math.min(100, Math.max(0, Math.round(youtubePreviewProgress * 100))),
  );

  const isTakeLimitReached = $derived(
    timelineTakes.length >= THUMBNAIL_MAX_TIMELINE_TAKES,
  );

  const playheadPercent = $derived.by<number>(() => {
    if (activeDurationSec <= 0) {
      return 0;
    }
    return Math.min(100, Math.max(0, (currentTimeSec / activeDurationSec) * 100));
  });

  const isReadyToContinue = $derived<boolean>(
    hasPlayableVideo &&
      !isStagingLocalVideo &&
      !isDownloadingYoutubePreview &&
      timelineTakes.length > 0,
  );

  const tourActiveStep = $derived<1 | 2 | 3>(
    !hasPlayableVideo ? 1 : timelineTakes.length === 0 ? 2 : 3,
  );

  const showTourBanner = $derived<boolean>(!tourDismissed);

  $effect(() => {
    // Reset playhead when source switches or media session changes.
    const _key = activeStagedVideo?.session_id ?? "none";
    void _key;
    currentTimeSec = 0;
    isPlaying = false;
    focusedTakeId = null;
  });

  $effect(() => {
    if (sourceMode !== "local" || isStagingLocalVideo) {
      isDragActive = false;
      return;
    }

    let disposed = false;
    let unlisten: (() => void) | null = null;

    void listenFileDrop({
      onEnter: () => {
        if (!disposed) {
          isDragActive = true;
        }
      },
      onLeave: () => {
        if (!disposed) {
          isDragActive = false;
        }
      },
      onDrop: (paths) => {
        if (!disposed) {
          isDragActive = false;
          emitLocalVideoPaths(paths);
        }
      },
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
    };
  });

  function getInvalidUrlMessage(reason: YoutubeUrlInvalidReason): string {
    switch (reason) {
      case "empty":
        return m.tools_thumbnail_url_error_empty();
      case "unsupported_host":
        return m.tools_thumbnail_url_error_host();
      case "missing_video_id":
        return m.tools_thumbnail_url_error_missing_id();
      default:
        return m.tools_thumbnail_url_error_invalid();
    }
  }

  function emitLocalVideoPaths(rawPaths: readonly string[]): void {
    const filtered = filterSupportedImagePaths(
      rawPaths,
      THUMBNAIL_LOCAL_VIDEO_EXTENSIONS,
    );
    const paths = filtered.paths.slice(0, 1);
    if (paths.length > 0 || filtered.skippedCount > 0) {
      void onLocalVideoSelected({
        paths,
        skippedCount: filtered.skippedCount,
      });
    }
  }

  async function handleBrowseLocalVideo(): Promise<void> {
    if (isStagingLocalVideo) {
      return;
    }
    const picked = await pickFilesDialog({
      multiple: false,
      extensions: THUMBNAIL_LOCAL_VIDEO_EXTENSIONS,
    });
    if (picked.length > 0) {
      emitLocalVideoPaths(picked);
    }
  }

  function handleHtmlDragOver(event: DragEvent): void {
    if (isStagingLocalVideo) {
      return;
    }
    event.preventDefault();
    isDragActive = true;
  }

  function handleHtmlDragLeave(event: DragEvent): void {
    const current = event.currentTarget as HTMLElement | null;
    const related = event.relatedTarget as Node | null;
    if (current && related && current.contains(related)) {
      return;
    }
    isDragActive = false;
  }

  function handleHtmlDrop(event: DragEvent): void {
    if (isStagingLocalVideo) {
      return;
    }
    event.preventDefault();
    isDragActive = false;
    const files = event.dataTransfer?.files;
    if (!files || files.length === 0) {
      return;
    }
    const names = Array.from(files, (file) => file.name);
    emitLocalVideoPaths(names);
  }

  function seekTo(seconds: number): void {
    const clamped = Math.min(
      activeDurationSec,
      Math.max(0, Number.isFinite(seconds) ? seconds : 0),
    );
    currentTimeSec = Math.round(clamped * 100) / 100;
    if (videoEl && Number.isFinite(currentTimeSec)) {
      try {
        videoEl.currentTime = currentTimeSec;
      } catch {
        // Ignore seek errors before metadata is loaded in JSDOM/headless environments.
      }
    }
  }

  function togglePlayback(): void {
    if (!videoEl || !hasPlayableVideo) {
      return;
    }
    if (videoEl.paused) {
      void videoEl.play().catch(() => {
        isPlaying = false;
      });
    } else {
      videoEl.pause();
    }
  }

  function seekFromPointer(clientX: number): number {
    if (!timelineTrackEl || activeDurationSec <= 0) {
      return currentTimeSec;
    }
    const rect = timelineTrackEl.getBoundingClientRect();
    if (rect.width <= 0) {
      return currentTimeSec;
    }
    const ratio = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    const targetSec = ratio * activeDurationSec;
    seekTo(targetSec);
    return currentTimeSec;
  }

  function handleTrackPointerDown(event: PointerEvent): void {
    if ((event.target as HTMLElement | null)?.closest("button[data-take-marker]")) {
      return;
    }
    seekFromPointer(event.clientX);
  }

  function handleTrackDoubleClick(event: MouseEvent): void {
    if ((event.target as HTMLElement | null)?.closest("button[data-take-marker]")) {
      return;
    }
    if (!hasPlayableVideo) {
      return;
    }
    event.preventDefault();
    seekFromPointer(event.clientX);
    void handleCaptureTakeClick();
  }

  function handleScrubberKeyDown(event: KeyboardEvent): void {
    if (activeDurationSec <= 0) {
      return;
    }
    const step = event.shiftKey ? 5 : 1;
    switch (event.key) {
      case "ArrowLeft":
        event.preventDefault();
        seekTo(currentTimeSec - step);
        break;
      case "ArrowRight":
        event.preventDefault();
        seekTo(currentTimeSec + step);
        break;
      case "Home":
        event.preventDefault();
        seekTo(0);
        break;
      case "End":
        event.preventDefault();
        seekTo(activeDurationSec);
        break;
      case " ":
        event.preventDefault();
        togglePlayback();
        break;
      case "t":
      case "T":
        event.preventDefault();
        void handleCaptureTakeClick();
        break;
      case "Delete":
      case "Backspace":
        if (focusedTakeId) {
          event.preventDefault();
          void handleRemoveTakeClick(focusedTakeId);
        }
        break;
    }
  }

  function handleSectionKeyDown(event: KeyboardEvent): void {
    if (!hasPlayableVideo) {
      return;
    }
    const target = event.target as HTMLElement | null;
    if (
      target &&
      (target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.isContentEditable)
    ) {
      return;
    }
    if (event.key === "t" || event.key === "T") {
      event.preventDefault();
      void handleCaptureTakeClick();
    } else if (event.key === " " && target?.tagName !== "BUTTON") {
      event.preventDefault();
      togglePlayback();
    } else if (
      (event.key === "Delete" || event.key === "Backspace") &&
      focusedTakeId
    ) {
      event.preventDefault();
      void handleRemoveTakeClick(focusedTakeId);
    }
  }

  async function handleCaptureTakeClick(): Promise<void> {
    if (!hasPlayableVideo || isCapturingTake) {
      return;
    }
    if (isTakeLimitReached) {
      liveAnnouncement = m.tools_thumbnail_timeline_take_limit_hint();
      return;
    }
    const nextIndex = timelineTakes.length + 1;
    const timestamp = currentTimeSec;
    await onCaptureTake(timestamp);
    liveAnnouncement = m.tools_thumbnail_timeline_announced_captured({
      index: nextIndex,
      time: formatVideoDuration(timestamp),
    });
  }

  async function handleRemoveTakeClick(takeId: string): Promise<void> {
    const idx = timelineTakes.findIndex((entry) => entry.take_id === takeId);
    if (idx < 0) {
      return;
    }
    if (focusedTakeId === takeId) {
      focusedTakeId = null;
    }
    await onRemoveTake(takeId);
    liveAnnouncement = m.tools_thumbnail_timeline_announced_removed({
      index: idx + 1,
    });
  }

  function handleJumpToTake(take: TimelineTake): void {
    focusedTakeId = take.take_id;
    seekTo(take.timestamp_sec);
  }

  function handleFormSubmit(event: SubmitEvent): void {
    event.preventDefault();
    if (!urlValidation.valid) {
      onUrlBlur();
      urlInputEl?.focus();
      return;
    }
    void onFetch();
  }

  function handleContinueClick(): void {
    if (sourceMode === "youtube" && !urlValidation.valid) {
      onUrlBlur();
      urlInputEl?.focus();
    }
    void onContinue();
  }
</script>

<Card.Root
  class={cn("w-full max-w-3xl", className)}
  onkeydown={handleSectionKeyDown}
>
  <Card.Header class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
    <Card.Title class="text-base font-semibold">
      {m.tools_thumbnail_video_edit_title()}
    </Card.Title>

    <div
      role="tablist"
      aria-label={m.tools_thumbnail_video_edit_title()}
      class="inline-flex rounded-xl border border-border bg-muted p-1"
    >
      <button
        type="button"
        role="tab"
        aria-selected={sourceMode === "youtube"}
        data-testid="video-source-tab-youtube"
        onclick={() => onSourceModeChange("youtube")}
        class={cn(
          "inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
          sourceMode === "youtube"
            ? "bg-background text-foreground shadow-xs"
            : "text-muted-foreground hover:text-foreground",
        )}
      >
        <Link2Icon class="size-3.5" aria-hidden="true" />
        <span>{m.tools_thumbnail_source_youtube_tab()}</span>
      </button>

      <button
        type="button"
        role="tab"
        aria-selected={sourceMode === "local"}
        data-testid="video-source-tab-local"
        onclick={() => onSourceModeChange("local")}
        class={cn(
          "inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
          sourceMode === "local"
            ? "bg-background text-foreground shadow-xs"
            : "text-muted-foreground hover:text-foreground",
        )}
      >
        <FilmIcon class="size-3.5" aria-hidden="true" />
        <span>{m.tools_thumbnail_source_local_tab()}</span>
      </button>
    </div>
  </Card.Header>

  <Card.Content class="flex flex-col gap-4">
    {#if showTourBanner}
      <div
        role="region"
        aria-label={m.tools_thumbnail_tour_aria()}
        data-testid="video-edit-tour"
        class="flex flex-col gap-2 rounded-xl border border-info/30 bg-info-subtle/70 px-3.5 py-2.5 text-xs text-info-subtle-foreground"
      >
        <div class="flex items-center justify-between gap-2">
          <span class="inline-flex items-center gap-1.5 font-semibold">
            <SparklesIcon class="size-3.5 shrink-0" aria-hidden="true" />
            <span>{m.tools_thumbnail_tour_title()}</span>
          </span>
          <Button
            type="button"
            variant="ghost"
            size="xs"
            data-testid="video-edit-tour-dismiss"
            onclick={dismissTour}
          >
            <span>{m.tools_thumbnail_tour_dismiss_action()}</span>
          </Button>
        </div>

        <ol class="flex flex-col gap-1">
          <li
            class={cn(
              "transition-opacity",
              tourActiveStep === 1
                ? "font-semibold text-foreground"
                : "line-through opacity-65",
            )}
          >
            {sourceMode === "youtube"
              ? m.tools_thumbnail_tour_step1_youtube()
              : m.tools_thumbnail_tour_step1_local()}
          </li>
          <li
            class={cn(
              "transition-opacity",
              tourActiveStep === 2
                ? "font-semibold text-foreground"
                : tourActiveStep > 2
                  ? "line-through opacity-65"
                  : "opacity-75",
            )}
          >
            {m.tools_thumbnail_tour_step2()}
          </li>
          <li
            class={cn(
              "transition-opacity",
              tourActiveStep === 3
                ? "font-semibold text-foreground"
                : "opacity-75",
            )}
          >
            {m.tools_thumbnail_tour_step3()}
          </li>
        </ol>
      </div>
    {/if}

    {#if sourceMode === "youtube"}
      <form
        novalidate
        onsubmit={handleFormSubmit}
        class="flex flex-col gap-2"
      >
        <label
          for="thumbnail-youtube-url"
          class="text-xs font-medium text-muted-foreground"
        >
          {m.tools_thumbnail_url_label()}
        </label>

        <div class="flex flex-col gap-2 sm:flex-row">
          <div class="relative flex min-w-0 flex-1 items-center">
            <Link2Icon
              class="pointer-events-none absolute left-3 size-4 text-muted-foreground"
              aria-hidden="true"
            />
            <input
              bind:this={urlInputEl}
              id="thumbnail-youtube-url"
              type="url"
              inputmode="url"
              autocomplete="url"
              value={url}
              disabled={isFetchingMetadata}
              placeholder={m.tools_thumbnail_url_placeholder()}
              aria-invalid={showValidationError ? "true" : "false"}
              aria-describedby={showValidationError
                ? "thumbnail-url-error"
                : undefined}
              oninput={(event) => onUrlChange(event.currentTarget.value)}
              onblur={onUrlBlur}
              class={cn(
                "h-9 w-full rounded-xl border bg-background pr-3 pl-9 text-sm text-foreground transition-colors outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50",
                showValidationError
                  ? "border-destructive focus-visible:border-destructive focus-visible:ring-destructive/20"
                  : "border-input",
              )}
            />
          </div>

          <Button
            type="submit"
            variant="secondary"
            size="lg"
            disabled={isFetchingMetadata}
            class={cn(
              showTourBanner &&
                tourActiveStep === 1 &&
                !isFetchingMetadata &&
                "ring-2 ring-primary/60 motion-safe:animate-pulse",
            )}
          >
            {#if isFetchingMetadata}
              <LoaderCircleIcon
                class="animate-spin"
                data-icon="inline-start"
                aria-hidden="true"
              />
              <span>{m.tools_thumbnail_fetching_status()}</span>
            {:else}
              <SearchIcon data-icon="inline-start" aria-hidden="true" />
              <span>{m.tools_thumbnail_fetch_action()}</span>
            {/if}
          </Button>
        </div>

        {#if showValidationError && validationErrorMessage}
          <p
            id="thumbnail-url-error"
            role="alert"
            class="flex items-center gap-1.5 text-xs font-medium text-destructive"
          >
            <AlertCircleIcon class="size-3.5 shrink-0" aria-hidden="true" />
            <span>{validationErrorMessage}</span>
          </p>
        {/if}
      </form>

      {#if metadataError}
        <div
          role="alert"
          data-testid="thumbnail-metadata-error"
          class="flex items-start gap-2.5 rounded-lg border border-destructive/30 bg-destructive-subtle px-3.5 py-2.5 text-xs text-destructive-subtle-foreground"
        >
          <AlertCircleIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
          <div class="flex min-w-0 flex-1 flex-col gap-0.5">
            <span class="font-semibold">{metadataError.message}</span>
            <span class="opacity-90">{metadataError.recovery}</span>
          </div>
        </div>
      {/if}

      <ThumbnailTosNotice />

      {#if metadata}
        <div
          data-testid="thumbnail-video-metadata"
          class="flex flex-col gap-3 rounded-xl border border-border bg-muted/40 p-3.5"
        >
          <div class="flex flex-col gap-3 sm:flex-row sm:items-start">
            {#if previewThumb}
              <div
                class="aspect-video w-full shrink-0 overflow-hidden rounded-lg border border-border bg-viewport sm:w-44"
              >
                <img
                  src={previewThumb.url}
                  alt={metadata.title}
                  class="size-full object-cover"
                />
              </div>
            {/if}

            <div class="flex min-w-0 flex-1 flex-col gap-2">
              <h2 class="line-clamp-2 text-sm font-semibold text-foreground">
                {metadata.title}
              </h2>

              <div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                <span
                  class="inline-flex items-center gap-1 rounded-full border border-border bg-background px-2 py-0.5 font-medium tabular-nums"
                >
                  <ClockIcon class="size-3" aria-hidden="true" />
                  {formatVideoDuration(metadata.duration_sec)}
                </span>

                {#if metadata.captions_available}
                  <span
                    class="inline-flex items-center gap-1 rounded-full border border-border bg-background px-2 py-0.5 font-medium"
                  >
                    <CaptionsIcon class="size-3" aria-hidden="true" />
                    {m.tools_thumbnail_captions_badge()}
                  </span>
                {/if}

                {#if metadata.chapters.length > 0}
                  <span
                    class="inline-flex items-center gap-1 rounded-full border border-border bg-background px-2 py-0.5 font-medium tabular-nums"
                  >
                    <ListVideoIcon class="size-3" aria-hidden="true" />
                    {m.tools_thumbnail_chapters_badge({
                      count: metadata.chapters.length,
                    })}
                  </span>
                {/if}
              </div>
            </div>
          </div>

          {#if metadata.thumbnails.length > 0}
            <Separator />

            <div class="flex flex-col gap-2">
              <div class="flex flex-col gap-0.5">
                <span class="text-xs font-semibold text-foreground">
                  {m.tools_thumbnail_official_title()}
                </span>
                <span class="text-xs text-muted-foreground">
                  {m.tools_thumbnail_official_hint()}
                </span>
              </div>

              <div class="flex flex-wrap items-center gap-2">
                {#each metadata.thumbnails as variant (variant.quality)}
                  {@const isDownloading = downloadingQuality === variant.quality}
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    disabled={downloadingQuality !== null}
                    onclick={() => onDownloadOfficial(variant.quality)}
                  >
                    {#if isDownloading}
                      <LoaderCircleIcon
                        class="animate-spin"
                        data-icon="inline-start"
                        aria-hidden="true"
                      />
                    {:else}
                      <DownloadIcon data-icon="inline-start" aria-hidden="true" />
                    {/if}
                    <span class="uppercase">{variant.quality}</span>
                    {#if variant.width && variant.height}
                      <span class="text-[11px] text-muted-foreground tabular-nums">
                        {variant.width}×{variant.height}
                      </span>
                    {/if}
                  </Button>
                {/each}
              </div>

              {#if officialSavedPath}
                <div
                  role="status"
                  data-testid="thumbnail-official-saved"
                  class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-success/30 bg-success-subtle px-3 py-2 text-xs text-success-subtle-foreground"
                >
                  <span class="flex min-w-0 flex-1 items-center gap-1.5">
                    <CheckCircle2Icon class="size-3.5 shrink-0" aria-hidden="true" />
                    <span class="truncate">
                      {m.tools_thumbnail_official_saved({ path: officialSavedPath })}
                    </span>
                  </span>
                  {#if onRevealPath}
                    <Button
                      type="button"
                      variant="ghost"
                      size="xs"
                      onclick={() => onRevealPath(officialSavedPath)}
                    >
                      <FolderOpenIcon data-icon="inline-start" aria-hidden="true" />
                      <span>{m.common_action_reveal_explorer()}</span>
                    </Button>
                  {/if}
                </div>
              {/if}

              {#if officialError}
                <div
                  role="alert"
                  class="flex items-start gap-2 rounded-lg border border-destructive/30 bg-destructive-subtle px-3 py-2 text-xs text-destructive-subtle-foreground"
                >
                  <AlertCircleIcon class="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
                  <span>{officialError.message}</span>
                </div>
              {/if}
            </div>
          {/if}
        </div>
      {/if}
    {:else}
      {#if !localVideo}
        <div
          role="region"
          aria-label={m.tools_thumbnail_local_video_dropzone_title()}
          data-testid="local-video-dropzone"
          data-drag-active={isDragActive ? "true" : "false"}
          ondragover={handleHtmlDragOver}
          ondragleave={handleHtmlDragLeave}
          ondrop={handleHtmlDrop}
          class={cn(
            "flex w-full flex-col items-center justify-center gap-3 rounded-xl border-2 border-dashed bg-muted/25 p-8 text-center transition-colors",
            isDragActive
              ? "border-primary bg-accent/60"
              : "border-border hover:border-ring/60",
            isStagingLocalVideo && "pointer-events-none opacity-60",
          )}
        >
          <div class="flex size-12 items-center justify-center rounded-full bg-muted text-muted-foreground">
            {#if isStagingLocalVideo}
              <LoaderCircleIcon class="size-5 animate-spin" aria-hidden="true" />
            {:else}
              <UploadIcon class="size-5" aria-hidden="true" />
            {/if}
          </div>

          <div class="flex flex-col gap-1">
            <p class="text-sm font-semibold text-foreground">
              {isStagingLocalVideo
                ? m.tools_thumbnail_local_video_staging_status()
                : m.tools_thumbnail_local_video_dropzone_title()}
            </p>
            <p class="text-xs text-muted-foreground">
              {m.tools_thumbnail_local_video_dropzone_hint()}
            </p>
          </div>

          <Button
            type="button"
            variant="secondary"
            size="lg"
            disabled={isStagingLocalVideo}
            onclick={() => void handleBrowseLocalVideo()}
          >
            <FolderOpenIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.tools_thumbnail_local_video_browse_action()}</span>
          </Button>
        </div>
      {:else}
        <div
          data-testid="local-video-summary"
          class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border bg-muted/40 px-3.5 py-2.5"
        >
          <div class="flex min-w-0 flex-1 items-center gap-2.5">
            <FilmIcon class="size-4 shrink-0 text-primary" aria-hidden="true" />
            <div class="flex min-w-0 flex-col">
              <span class="truncate text-sm font-semibold text-foreground">
                {localVideo.file_name}
              </span>
              <span class="text-xs text-muted-foreground tabular-nums">
                {localVideo.width}×{localVideo.height} · {formatVideoDuration(localVideo.duration_sec)} · {localVideo.codec.toUpperCase()}
              </span>
            </div>
          </div>

          <Button
            type="button"
            variant="ghost"
            size="sm"
            onclick={() => void onClearLocalVideo()}
          >
            <Trash2Icon data-icon="inline-start" aria-hidden="true" />
            <span>{m.tools_thumbnail_local_video_clear_action()}</span>
          </Button>
        </div>
      {/if}

      {#if localVideoError}
        <div
          role="alert"
          data-testid="local-video-error"
          class="flex items-start gap-2.5 rounded-lg border border-destructive/30 bg-destructive-subtle px-3.5 py-2.5 text-xs text-destructive-subtle-foreground"
        >
          <AlertCircleIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
          <span>{localVideoError}</span>
        </div>
      {/if}
    {/if}

    {#if showTimelineCard}
      <div
        data-testid="video-edit-timeline-section"
        class={cn(
          "flex flex-col gap-3 rounded-xl border bg-card p-3.5 transition-shadow",
          showTourBanner && tourActiveStep === 2
            ? "border-primary/60 ring-2 ring-primary/25"
            : "border-border",
        )}
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-col gap-0.5">
            <span class="text-xs font-semibold text-foreground">
              {m.tools_thumbnail_timeline_title()}
            </span>
            <span class="text-xs text-muted-foreground">
              {m.tools_thumbnail_timeline_hint()}
            </span>
          </div>

          {#if hasPlayableVideo}
            <Button
              type="button"
              variant={isTakeLimitReached ? "outline" : "default"}
              size="sm"
              data-testid="timeline-take-button"
              disabled={isCapturingTake || isTakeLimitReached}
              onclick={() => void handleCaptureTakeClick()}
            >
              {#if isCapturingTake}
                <LoaderCircleIcon
                  class="animate-spin"
                  data-icon="inline-start"
                  aria-hidden="true"
                />
                <span>{m.tools_thumbnail_timeline_taking_status()}</span>
              {:else}
                <CameraIcon data-icon="inline-start" aria-hidden="true" />
                <span>
                  {m.tools_thumbnail_timeline_take_action({
                    count: timelineTakes.length,
                  })}
                </span>
              {/if}
            </Button>
          {/if}
        </div>

        {#if sourceMode === "youtube" && isDownloadingYoutubePreview}
          <div
            role="status"
            aria-live="polite"
            data-testid="youtube-preview-downloading"
            class="flex flex-col gap-2.5 rounded-lg border border-border bg-muted/40 p-4"
          >
            <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
              <span class="inline-flex items-center gap-2 font-medium text-foreground">
                <LoaderCircleIcon class="size-4 animate-spin text-primary" aria-hidden="true" />
                <span>{m.tools_thumbnail_preview_downloading_title()}</span>
              </span>
              <span class="font-semibold text-muted-foreground tabular-nums">
                {m.tools_thumbnail_preview_downloading_percent({
                  percent: previewDownloadPercent,
                })}
              </span>
            </div>

            <div
              role="progressbar"
              aria-label={m.tools_thumbnail_preview_downloading_title()}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={previewDownloadPercent}
              class="h-2 w-full overflow-hidden rounded-full bg-muted"
            >
              <div
                class="h-full rounded-full bg-primary transition-all duration-200"
                style={`width: ${previewDownloadPercent}%;`}
              ></div>
            </div>

            {#if onCancelYoutubePreview}
              <div class="flex justify-end">
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  data-testid="youtube-preview-cancel"
                  onclick={() => void onCancelYoutubePreview()}
                >
                  <XIcon data-icon="inline-start" aria-hidden="true" />
                  <span>{m.tools_thumbnail_preview_cancel_action()}</span>
                </Button>
              </div>
            {/if}
          </div>
        {:else if sourceMode === "youtube" && youtubePreviewError}
          <div
            role="alert"
            data-testid="youtube-preview-error"
            class="flex flex-wrap items-center justify-between gap-2.5 rounded-lg border border-destructive/30 bg-destructive-subtle px-3.5 py-2.5 text-xs text-destructive-subtle-foreground"
          >
            <div class="flex min-w-0 flex-1 items-start gap-2">
              <AlertCircleIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
              <div class="flex flex-col gap-0.5">
                <span class="font-semibold">{youtubePreviewError.message}</span>
                <span class="opacity-90">{youtubePreviewError.recovery}</span>
              </div>
            </div>
            {#if onRetryYoutubePreview}
              <Button
                type="button"
                variant="outline"
                size="sm"
                data-testid="youtube-preview-retry"
                onclick={() => void onRetryYoutubePreview()}
              >
                <RefreshCwIcon data-icon="inline-start" aria-hidden="true" />
                <span>{m.tools_thumbnail_preview_retry_action()}</span>
              </Button>
            {/if}
          </div>
        {:else if hasPlayableVideo && activeVideoPreviewSrc}
          <div class="overflow-hidden rounded-lg border border-border bg-viewport">
            <!-- svelte-ignore a11y_media_has_caption -->
            <video
              bind:this={videoEl}
              data-testid="video-edit-player"
              src={activeVideoPreviewSrc}
              preload="metadata"
              playsinline
              class="aspect-video max-h-72 w-full object-contain"
              ontimeupdate={(event) => {
                currentTimeSec = event.currentTarget.currentTime;
              }}
              onplay={() => {
                isPlaying = true;
              }}
              onpause={() => {
                isPlaying = false;
              }}
              onended={() => {
                isPlaying = false;
              }}
            ></video>
          </div>

          <div class="flex items-center gap-3">
            <Button
              type="button"
              variant="outline"
              size="icon-sm"
              aria-label={isPlaying
                ? m.tools_thumbnail_timeline_pause_aria()
                : m.tools_thumbnail_timeline_play_aria()}
              onclick={togglePlayback}
            >
              {#if isPlaying}
                <PauseIcon class="size-3.5" aria-hidden="true" />
              {:else}
                <PlayIcon class="size-3.5" aria-hidden="true" />
              {/if}
            </Button>

            <span class="min-w-11 text-xs font-medium text-foreground tabular-nums">
              {formatVideoDuration(currentTimeSec)}
            </span>

            <div
              bind:this={timelineTrackEl}
              role="slider"
              tabindex="0"
              data-testid="timeline-scrubber"
              aria-label={m.tools_thumbnail_timeline_scrubber_aria()}
              aria-valuemin={0}
              aria-valuemax={Math.round(activeDurationSec * 100) / 100}
              aria-valuenow={Math.round(currentTimeSec * 100) / 100}
              aria-valuetext={formatVideoDuration(currentTimeSec)}
              onpointerdown={handleTrackPointerDown}
              ondblclick={handleTrackDoubleClick}
              onkeydown={handleScrubberKeyDown}
              class="relative flex h-8 flex-1 cursor-pointer items-center select-none outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:rounded-md"
            >
              <div class="relative h-2 w-full rounded-full bg-muted">
                <div
                  class="h-full rounded-full bg-primary/70"
                  style={`width: ${playheadPercent}%;`}
                ></div>

                {#each timelineTakes as take, idx (take.take_id)}
                  {@const pct =
                    activeDurationSec > 0
                      ? Math.min(100, Math.max(0, (take.timestamp_sec / activeDurationSec) * 100))
                      : 0}
                  <button
                    type="button"
                    data-take-marker={take.take_id}
                    data-testid="timeline-take-marker"
                    aria-label={m.tools_thumbnail_timeline_take_jump_aria({
                      index: idx + 1,
                      time: formatVideoDuration(take.timestamp_sec),
                    })}
                    style={`left: ${pct}%;`}
                    onclick={() => handleJumpToTake(take)}
                    ondblclick={(event) => {
                      event.preventDefault();
                      event.stopPropagation();
                      void handleRemoveTakeClick(take.take_id);
                    }}
                    onfocus={() => {
                      focusedTakeId = take.take_id;
                    }}
                    class={cn(
                      "absolute top-1/2 h-6 w-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full transition-transform outline-none focus-visible:ring-2 focus-visible:ring-ring",
                      focusedTakeId === take.take_id
                        ? "scale-125 bg-warning"
                        : "bg-info hover:scale-125",
                    )}
                  ></button>
                {/each}

                <div
                  aria-hidden="true"
                  class="pointer-events-none absolute top-1/2 h-5 w-1 -translate-x-1/2 -translate-y-1/2 rounded-full bg-primary shadow-xs"
                  style={`left: ${playheadPercent}%;`}
                ></div>
              </div>
            </div>

            <span class="min-w-11 text-right text-xs text-muted-foreground tabular-nums">
              {formatVideoDuration(activeDurationSec)}
            </span>
          </div>

          <p class="text-[11px] text-muted-foreground">
            {m.tools_thumbnail_timeline_shortcuts_hint()}
          </p>

          {#if isTakeLimitReached}
            <p
              role="status"
              data-testid="timeline-take-limit-hint"
              class="text-xs font-medium text-warning-subtle-foreground"
            >
              {m.tools_thumbnail_timeline_take_limit_hint()}
            </p>
          {/if}

          {#if timelineTakes.length > 0}
            <ul
              aria-label={m.tools_thumbnail_timeline_takes_aria()}
              class="grid grid-cols-2 gap-2 sm:grid-cols-3"
            >
              {#each timelineTakes as take, idx (take.take_id)}
                <li
                  data-testid="timeline-take-card"
                  class={cn(
                    "flex items-center justify-between gap-2 rounded-lg border bg-muted/30 p-2 text-xs transition-colors",
                    focusedTakeId === take.take_id
                      ? "border-primary"
                      : "border-border",
                  )}
                >
                  <button
                    type="button"
                    onclick={() => handleJumpToTake(take)}
                    onfocus={() => {
                      focusedTakeId = take.take_id;
                    }}
                    aria-label={m.tools_thumbnail_timeline_take_jump_aria({
                      index: idx + 1,
                      time: formatVideoDuration(take.timestamp_sec),
                    })}
                    class="flex min-w-0 flex-1 items-center gap-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring rounded"
                  >
                    {#if take.preview_src}
                      <img
                        src={take.preview_src}
                        alt={`Take ${idx + 1}`}
                        class="h-8 w-14 shrink-0 rounded border border-border object-cover"
                      />
                    {/if}
                    <span class="truncate font-medium text-foreground tabular-nums">
                      #{idx + 1} · {formatVideoDuration(take.timestamp_sec)}
                    </span>
                  </button>

                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-xs"
                    data-testid="timeline-take-remove"
                    aria-label={m.tools_thumbnail_timeline_take_remove_aria({
                      index: idx + 1,
                    })}
                    onclick={() => void handleRemoveTakeClick(take.take_id)}
                  >
                    <XIcon class="size-3.5" aria-hidden="true" />
                  </Button>
                </li>
              {/each}
            </ul>
          {/if}
        {/if}

        <span role="status" aria-live="polite" class="sr-only">
          {liveAnnouncement}
        </span>
      </div>
    {/if}

    {#if continueGateWarning}
      <div
        role="alert"
        data-testid="video-edit-continue-warning"
        class="flex items-start gap-2.5 rounded-lg border border-warning/40 bg-warning-subtle px-3.5 py-2.5 text-xs font-medium text-warning-subtle-foreground"
      >
        <AlertCircleIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
        <span>{continueGateWarning}</span>
      </div>
    {/if}
  </Card.Content>

  <Card.Footer class="flex justify-end">
    <Button
      type="button"
      variant="default"
      size="lg"
      data-testid="video-edit-continue"
      aria-disabled={!isReadyToContinue ? "true" : "false"}
      onclick={handleContinueClick}
      class={cn(
        !isReadyToContinue && "opacity-75",
        showTourBanner &&
          tourActiveStep === 3 &&
          isReadyToContinue &&
          "ring-2 ring-primary/60 motion-safe:animate-pulse",
      )}
    >
      <span>{m.tools_thumbnail_continue_action()}</span>
      <ArrowRightIcon data-icon="inline-end" aria-hidden="true" />
    </Button>
  </Card.Footer>
</Card.Root>
