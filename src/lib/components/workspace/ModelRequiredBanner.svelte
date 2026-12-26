<script lang="ts">
  import {
    AlertCircle,
    CloudDownload,
    Loader2,
    Pause,
    Play,
    Settings,
    ShieldCheck,
    X,
  } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";
  import { modelsStore } from "$lib/stores/models.svelte";
  import type { ModelFeature, ModelInfo } from "$lib/types/ipc";
  import { formatBytes } from "$lib/utils/files";
  import { cn } from "$lib/utils.js";

  interface Props {
    feature: ModelFeature;
    requiredModelId?: string;
    onDownloadComplete?: (modelId: string) => void;
    class?: string;
  }

  let {
    feature,
    requiredModelId,
    onDownloadComplete,
    class: className,
  }: Props = $props();

  const isFeatureReady = $derived(modelsStore.isFeatureReady(feature));

  const targetModel = $derived<ModelInfo | undefined>(
    (requiredModelId ? modelsStore.getModel(requiredModelId) : undefined) ??
      modelsStore.getDefaultModel(feature),
  );

  const targetModelId = $derived(
    targetModel?.id ?? requiredModelId ?? "",
  );

  const progress = $derived(
    targetModelId ? modelsStore.getProgress(targetModelId) : undefined,
  );

  const isDownloading = $derived(
    targetModelId ? modelsStore.isDownloading(targetModelId) : false,
  );

  const isPaused = $derived(
    targetModelId ? modelsStore.isPaused(targetModelId) : false,
  );

  const isBusy = $derived(
    targetModelId ? modelsStore.isBusy(targetModelId) : false,
  );

  const modelError = $derived(
    targetModelId ? modelsStore.getModelError(targetModelId) : undefined,
  );

  const isVerifying = $derived(
    progress?.status === "verifying" || targetModel?.status === "verifying",
  );

  const downloadPercent = $derived.by(() => {
    if (!progress) {
      return 0;
    }
    const total = progress.total_bytes || targetModel?.size_bytes || 0;
    if (total <= 0) {
      return 0;
    }
    return Math.min(100, Math.round((progress.bytes_downloaded / total) * 100));
  });

  const displayName = $derived(targetModel?.name ?? targetModelId);
  const displaySize = $derived(
    formatBytes(progress?.total_bytes || targetModel?.size_bytes || 0),
  );
  const downloadedSize = $derived(
    formatBytes(progress?.bytes_downloaded ?? 0),
  );

  let wasNotReady = false;

  $effect(() => {
    if (!isFeatureReady) {
      wasNotReady = true;
      return;
    }
    if (wasNotReady && targetModelId) {
      wasNotReady = false;
      onDownloadComplete?.(targetModelId);
    }
  });

  function handleDownload(): void {
    if (!targetModelId || isBusy) {
      return;
    }
    void modelsStore.download(targetModelId);
  }

  function handlePause(): void {
    if (!targetModelId || isBusy) {
      return;
    }
    void modelsStore.pauseDownload(targetModelId);
  }

  function handleCancel(): void {
    if (!targetModelId || isBusy) {
      return;
    }
    void modelsStore.cancelDownload(targetModelId);
  }
</script>

{#if !isFeatureReady}
  {#if isDownloading || isVerifying}
    <div
      role="status"
      aria-live="polite"
      data-testid="model-required-banner"
      data-state="downloading"
      class={cn(
        "flex flex-col gap-2.5 rounded-lg border border-info/30 bg-info-subtle px-4 py-3.5 text-info-subtle-foreground",
        className,
      )}
    >
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="flex min-w-0 items-center gap-2.5">
          <Loader2
            class="size-4.5 shrink-0 animate-spin"
            strokeWidth={2}
            aria-hidden="true"
          />
          <span class="truncate text-xs font-semibold tabular-nums sm:text-sm">
            {#if isVerifying}
              {m.common_state_model_verifying({ model: displayName })}
            {:else}
              {m.common_state_model_downloading({
                model: displayName,
                percent: downloadPercent,
                downloaded: downloadedSize,
                total: displaySize,
              })}
            {/if}
          </span>
        </div>

        <div class="flex shrink-0 items-center gap-2">
          <span class="hidden items-center gap-1 text-xs font-medium sm:inline-flex">
            <ShieldCheck class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
            {m.common_state_model_sha256_note()}
          </span>

          {#if !isVerifying}
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={isBusy}
              onclick={handlePause}
              class="h-7 gap-1 border-info/30 bg-card px-2.5 text-xs text-info-subtle-foreground hover:bg-card/80"
            >
              <Pause class="size-3" strokeWidth={2} aria-hidden="true" />
              <span>{m.common_state_model_pause_action()}</span>
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              disabled={isBusy}
              aria-label={m.common_action_cancel()}
              onclick={handleCancel}
              class="size-7 text-info-subtle-foreground"
            >
              <X class="size-3.5" strokeWidth={2} aria-hidden="true" />
            </Button>
          {/if}
        </div>
      </div>

      <div
        role="progressbar"
        aria-label={displayName}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={isVerifying ? 100 : downloadPercent}
        class="h-1.5 w-full overflow-hidden rounded-full bg-info/20"
      >
        <div
          class={cn(
            "h-full rounded-full bg-info transition-all duration-150",
            isVerifying && "animate-pulse",
          )}
          style:width={`${isVerifying ? 100 : downloadPercent}%`}
        ></div>
      </div>
    </div>
  {:else}
    <div
      role="status"
      aria-live="polite"
      data-testid="model-required-banner"
      data-state={isPaused ? "paused" : "missing"}
      class={cn(
        "flex flex-wrap items-center justify-between gap-4 rounded-lg border border-warning/30 bg-warning-subtle px-4 py-3.5 text-warning-subtle-foreground",
        className,
      )}
    >
      <div class="flex min-w-0 flex-1 items-start gap-3">
        <CloudDownload
          class="mt-0.5 size-5 shrink-0"
          strokeWidth={1.9}
          aria-hidden="true"
        />
        <div class="flex min-w-0 flex-col gap-1">
          <div class="flex flex-wrap items-center gap-2">
            <span class="text-sm font-semibold">
              {m.common_state_model_required_title()}
            </span>
            {#if targetModel}
              <span
                class="inline-flex items-center rounded-full bg-warning/15 px-2 py-0.5 text-[11px] font-semibold tabular-nums"
              >
                {targetModel.name} · {targetModel.license} · {displaySize}
              </span>
            {/if}
          </div>

          <p class="text-xs leading-relaxed sm:text-[13px]">
            {m.common_state_model_required_body({
              model: displayName,
              size: displaySize,
            })}
          </p>

          {#if modelError}
            <p
              role="alert"
              class="flex items-center gap-1.5 text-xs font-medium text-destructive"
            >
              <AlertCircle class="size-3.5 shrink-0" strokeWidth={2} aria-hidden="true" />
              <span>{modelError}</span>
            </p>
          {/if}
        </div>
      </div>

      <div class="flex shrink-0 flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="default"
          size="sm"
          disabled={!targetModelId || isBusy}
          onclick={handleDownload}
          class="gap-1.5"
        >
          {#if isPaused}
            <Play class="size-3.5" strokeWidth={2} aria-hidden="true" />
            <span>{m.common_state_model_resume_action()}</span>
          {:else}
            <CloudDownload class="size-3.5" strokeWidth={2} aria-hidden="true" />
            <span>{m.common_state_model_download_action()}</span>
          {/if}
        </Button>

        <Button
          href="/settings#models"
          variant="outline"
          size="sm"
          class="gap-1.5 border-warning/35 bg-card/80 text-warning-subtle-foreground hover:bg-card"
        >
          <Settings class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
          <span>{m.common_state_model_settings_action()}</span>
        </Button>
      </div>
    </div>
  {/if}
{/if}
