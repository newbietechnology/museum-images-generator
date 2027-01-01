<script lang="ts">
  import { AlertTriangle, FolderOpen } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";
  import type {
    ModelDownloadProgressEvent,
    ModelFeature,
    ModelInfo,
  } from "$lib/types/ipc";
  import { cn } from "$lib/utils.js";
  import { formatBytes } from "$lib/utils/files";
  import {
    calculateDownloadPercent,
    formatTransferSpeed,
    getModelHardwareRecommendation,
    isModelInstalled,
  } from "$lib/utils/models";

  interface Props {
    model: ModelInfo;
    progress?: ModelDownloadProgressEvent;
    isPaused?: boolean;
    isBusy?: boolean;
    errorMessage?: string | null;
    onDownload: (modelId: string) => void;
    onPause: (modelId: string) => void;
    onCancel: (modelId: string) => void;
    onDelete: (modelId: string) => void;
    onRevealLocation: (installedPath: string) => void;
    onSetDefault: (feature: ModelFeature, modelId: string) => void;
    class?: string;
  }

  let {
    model,
    progress,
    isPaused = false,
    isBusy = false,
    errorMessage = null,
    onDownload,
    onPause,
    onCancel,
    onDelete,
    onRevealLocation,
    onSetDefault,
    class: className,
  }: Props = $props();

  const installed = $derived(isModelInstalled(model));
  const isDownloading = $derived(model.status === "downloading");
  const isVerifying = $derived(model.status === "verifying");
  const isUpdateAvailable = $derived(model.status === "update_available");

  const totalBytes = $derived(
    progress && progress.total_bytes > 0
      ? progress.total_bytes
      : model.size_bytes,
  );
  const downloadedBytes = $derived(progress?.bytes_downloaded ?? 0);
  const percent = $derived(
    calculateDownloadPercent(downloadedBytes, totalBytes),
  );
  const speedLabel = $derived(
    isDownloading && progress ? formatTransferSpeed(progress.speed_bps) : "",
  );
  const showProgressBar = $derived(
    isDownloading || (isPaused && downloadedBytes > 0),
  );

  const featureShortLabel = $derived.by(() => {
    switch (model.feature) {
      case "remove_bg":
        return m.settings_model_filter_remove_bg();
      case "upscale":
        return m.settings_model_filter_upscale();
      case "erase_object":
        return m.settings_model_filter_erase_object();
      case "yt_face_scoring":
      case "yt_context_vlm":
      case "yt_transcript":
      case "yt_generative":
        return m.settings_model_filter_thumbnail();
    }
  });

  const modelDescription = $derived.by(() => {
    switch (model.feature) {
      case "remove_bg":
        return m.settings_model_desc_remove_bg();
      case "upscale":
        return m.settings_model_desc_upscale();
      case "erase_object":
        return m.settings_model_desc_erase_object();
      case "yt_face_scoring":
        return m.settings_model_desc_yt_face_scoring();
      case "yt_context_vlm":
        return m.settings_model_desc_yt_context_vlm();
      case "yt_transcript":
        return m.settings_model_desc_yt_transcript();
      case "yt_generative":
        return m.settings_model_desc_yt_generative();
    }
  });

  const statusBadge = $derived.by(() => {
    switch (model.status) {
      case "installed":
        return {
          label: m.settings_model_status_installed(),
          className: "bg-success-subtle text-success-subtle-foreground",
        };
      case "downloading":
        return {
          label: m.settings_model_status_downloading({
            percent: String(percent),
          }),
          className: "bg-info-subtle text-info-subtle-foreground",
        };
      case "verifying":
        return {
          label: m.settings_model_status_verifying(),
          className: "bg-warning-subtle text-warning-subtle-foreground",
        };
      case "update_available":
        return {
          label: m.settings_model_status_update(),
          className: "bg-warning-subtle text-warning-subtle-foreground",
        };
      case "not_installed":
        return {
          label: m.settings_model_status_not_installed(),
          className: "bg-muted text-muted-foreground",
        };
    }
  });

  const cardBorderClass = $derived.by(() => {
    if (errorMessage) {
      return "border-destructive";
    }
    if (model.status === "installed") {
      return "border-success";
    }
    if (model.status === "downloading") {
      return "border-info";
    }
    return "border-border";
  });

  const displaySize = $derived(
    installed && model.bytes_on_disk > 0
      ? formatBytes(model.bytes_on_disk)
      : formatBytes(model.size_bytes),
  );

  const hardwareRecommendationText = $derived.by(() => {
    const rec = getModelHardwareRecommendation(model);
    if (rec.device === "gpu" && rec.minVramGb !== null) {
      return m.settings_model_recommend_gpu({ vram: String(rec.minVramGb) });
    }
    return m.settings_model_recommend_cpu({ cores: String(rec.minCpuCores) });
  });
</script>

<article
  class={cn(
    "flex flex-col gap-3 rounded-xl border bg-card px-5 py-4.5 transition-colors",
    cardBorderClass,
    className,
  )}
  aria-label={model.name}
>
  <div class="flex flex-wrap items-center justify-between gap-4">
    <div class="flex min-w-0 flex-1 flex-col gap-1.5">
      <div class="flex flex-wrap items-center gap-2">
        <h3 class="text-[15px] leading-5.5 font-semibold text-foreground">
          {model.name}
        </h3>

        <span
          class="inline-flex items-center rounded-sm bg-muted px-2 py-0.5 text-[11px] font-semibold text-muted-foreground"
        >
          {featureShortLabel} · {model.format.toUpperCase()}
        </span>

        <span
          class={cn(
            "inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-semibold",
            statusBadge.className,
          )}
        >
          {statusBadge.label}
        </span>

        {#if model.status === "installed" && model.is_active_default}
          <span
            class="inline-flex items-center rounded-full bg-info-subtle px-2 py-0.5 text-[11px] font-semibold text-info-subtle-foreground"
          >
            {m.settings_model_badge_default()}
          </span>
        {/if}
      </div>

      <p class="text-[13px] leading-4.5 text-muted-foreground">
        {modelDescription}
      </p>

      <div
        class="flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs font-medium text-muted-foreground"
      >
        {#if (isDownloading || (isPaused && downloadedBytes > 0)) && totalBytes > 0}
          <span>
            {m.settings_model_progress_bytes({
              downloaded: formatBytes(downloadedBytes),
              total: formatBytes(totalBytes),
            })}
          </span>
          {#if speedLabel}
            <span aria-hidden="true">·</span>
            <span>{speedLabel}</span>
          {/if}
          <span aria-hidden="true">·</span>
          <span>{m.settings_model_license_label({ license: model.license })}</span>
          <span aria-hidden="true">·</span>
          <span>{m.settings_model_resumable_stream_label()}</span>
        {:else}
          <span>{displaySize}</span>
          <span aria-hidden="true">·</span>
          <span>{m.settings_model_license_label({ license: model.license })}</span>
          <span aria-hidden="true">·</span>
          <span>{hardwareRecommendationText}</span>
          {#if model.status === "installed"}
            <span aria-hidden="true">·</span>
            <span>{m.settings_model_sha_verified_label()}</span>
          {/if}
        {/if}
      </div>
    </div>

    <div class="flex shrink-0 flex-wrap items-center gap-2">
      {#if isDownloading}
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={isBusy}
          onclick={() => onPause(model.id)}
          class="h-9 rounded-md px-3.5 text-[13px] font-medium"
        >
          {m.settings_model_action_pause()}
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={isBusy}
          onclick={() => onCancel(model.id)}
          class="h-9 rounded-md px-3.5 text-[13px] font-medium text-muted-foreground hover:text-foreground"
        >
          {m.common_action_cancel()}
        </Button>
      {:else if isVerifying}
        <Button
          type="button"
          size="sm"
          variant="secondary"
          disabled
          class="h-9 rounded-md border border-border bg-muted px-3.5 text-[13px] font-medium text-muted-foreground"
        >
          {m.settings_model_status_verifying_short()}
        </Button>
      {:else if isUpdateAvailable}
        {#if !model.is_active_default}
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={isBusy}
            onclick={() => onSetDefault(model.feature, model.id)}
            class="h-9 rounded-md px-3.5 text-[13px] font-medium"
          >
            {m.settings_model_action_set_default()}
          </Button>
        {/if}
        <Button
          type="button"
          size="sm"
          disabled={isBusy}
          onclick={() => onDownload(model.id)}
          class="h-9 rounded-md px-3.5 text-[13px] font-semibold"
        >
          {m.settings_runtime_action_update()}
        </Button>
      {:else if installed}
        {#if !model.is_active_default}
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={isBusy}
            onclick={() => onSetDefault(model.feature, model.id)}
            class="h-9 rounded-md px-3.5 text-[13px] font-medium"
          >
            {m.settings_model_action_set_default()}
          </Button>
        {/if}
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={isBusy || !model.installed_path}
          onclick={() => {
            if (model.installed_path) {
              onRevealLocation(model.installed_path);
            }
          }}
          class="h-9 gap-1.5 rounded-md px-3.5 text-[13px] font-medium"
        >
          <FolderOpen class="size-3.5" aria-hidden="true" />
          <span>{m.settings_model_action_reveal_location()}</span>
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={isBusy}
          onclick={() => onDelete(model.id)}
          class="h-9 rounded-md px-3.5 text-[13px] font-medium text-destructive hover:bg-destructive-subtle hover:text-destructive-subtle-foreground"
        >
          {m.settings_model_action_delete()}
        </Button>
      {:else}
        <Button
          type="button"
          size="sm"
          disabled={isBusy}
          onclick={() => onDownload(model.id)}
          class="h-9 rounded-md px-4 text-[13px] font-semibold"
        >
          {isPaused
            ? m.settings_model_action_resume()
            : m.settings_model_action_download()}
        </Button>
      {/if}
    </div>
  </div>

  {#if showProgressBar}
    <div
      role="progressbar"
      aria-label={m.settings_model_progress_aria({ model: model.name })}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent}
      class="h-1.5 w-full overflow-hidden rounded-full bg-muted"
    >
      <div
        class="h-full rounded-full bg-info transition-all duration-200"
        style="width: {percent}%"
      ></div>
    </div>
  {/if}

  {#if errorMessage}
    <div
      role="alert"
      class="flex items-start gap-2 rounded-lg border border-destructive/30 bg-destructive-subtle px-3 py-2 text-xs font-medium text-destructive-subtle-foreground"
    >
      <AlertTriangle class="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
      <span>{errorMessage}</span>
    </div>
  {/if}
</article>
