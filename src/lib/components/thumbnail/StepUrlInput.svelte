<script lang="ts">
  import AlertCircleIcon from "@lucide/svelte/icons/alert-circle";
  import ArrowRightIcon from "@lucide/svelte/icons/arrow-right";
  import CaptionsIcon from "@lucide/svelte/icons/captions";
  import CheckCircle2Icon from "@lucide/svelte/icons/check-circle-2";
  import ClockIcon from "@lucide/svelte/icons/clock";
  import DownloadIcon from "@lucide/svelte/icons/download";
  import FolderOpenIcon from "@lucide/svelte/icons/folder-open";
  import Link2Icon from "@lucide/svelte/icons/link-2";
  import ListVideoIcon from "@lucide/svelte/icons/list-video";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import SearchIcon from "@lucide/svelte/icons/search";
  import ThumbnailTosNotice from "$lib/components/thumbnail/ThumbnailTosNotice.svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import { Separator } from "$lib/components/ui/separator";
  import * as m from "$lib/paraglide/messages";
  import type { IpcError } from "$lib/types/ipc";
  import type {
    YoutubeUrlInvalidReason,
    YoutubeUrlValidationResult,
    YtMetadata,
    YtThumbnailQuality,
  } from "$lib/types/thumbnail";
  import {
    formatVideoDuration,
    pickBestOfficialThumbnail,
  } from "$lib/utils/thumbnail";
  import { cn } from "$lib/utils.js";

  interface Props {
    url: string;
    urlTouched: boolean;
    urlValidation: YoutubeUrlValidationResult;
    isFetchingMetadata: boolean;
    metadata: YtMetadata | null;
    metadataError: IpcError | null;
    downloadingQuality: YtThumbnailQuality | null;
    officialSavedPath: string | null;
    officialError: IpcError | null;
    onUrlChange: (value: string) => void;
    onUrlBlur: () => void;
    onFetch: () => void | Promise<unknown>;
    onContinue: () => void | Promise<unknown>;
    onDownloadOfficial: (quality: YtThumbnailQuality) => void | Promise<unknown>;
    onRevealPath?: (path: string) => void | Promise<unknown>;
    class?: string;
  }

  let {
    url,
    urlTouched,
    urlValidation,
    isFetchingMetadata,
    metadata,
    metadataError,
    downloadingQuality,
    officialSavedPath,
    officialError,
    onUrlChange,
    onUrlBlur,
    onFetch,
    onContinue,
    onDownloadOfficial,
    onRevealPath,
    class: className,
  }: Props = $props();

  let urlInputEl: HTMLInputElement | null = $state(null);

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
    if (!urlValidation.valid) {
      onUrlBlur();
      urlInputEl?.focus();
      return;
    }
    void onContinue();
  }
</script>

<Card.Root class={cn("w-full max-w-2xl", className)}>
  <Card.Header>
    <Card.Title class="text-base font-semibold">
      {m.tools_thumbnail_url_label()}
    </Card.Title>
  </Card.Header>

  <Card.Content class="flex flex-col gap-4">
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
                    <span class="text-muted-foreground tabular-nums">
                      ({variant.width}×{variant.height})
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
                <span class="flex min-w-0 items-center gap-1.5">
                  <CheckCircle2Icon class="size-3.5 shrink-0" aria-hidden="true" />
                  <span class="truncate">
                    {m.tools_thumbnail_official_saved({
                      path: officialSavedPath,
                    })}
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
              <p
                role="alert"
                class="flex items-center gap-1.5 text-xs font-medium text-destructive"
              >
                <AlertCircleIcon class="size-3.5 shrink-0" aria-hidden="true" />
                <span>{officialError.message}</span>
              </p>
            {/if}
          </div>
        {/if}
      </div>
    {/if}
  </Card.Content>

  <Card.Footer class="flex items-center justify-end gap-2">
    <Button
      type="button"
      variant="default"
      size="lg"
      disabled={isFetchingMetadata}
      onclick={handleContinueClick}
    >
      <span>{m.tools_thumbnail_continue_action()}</span>
      <ArrowRightIcon data-icon="inline-end" aria-hidden="true" />
    </Button>
  </Card.Footer>
</Card.Root>
