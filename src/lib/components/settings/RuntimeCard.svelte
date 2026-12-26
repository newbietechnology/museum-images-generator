<script lang="ts">
  import { AlertTriangle, ChevronDown, ChevronUp } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";
  import type {
    RuntimeDownloadProgressEvent,
    RuntimePackInfo,
  } from "$lib/types/ipc";
  import { cn } from "$lib/utils.js";
  import { formatBytes } from "$lib/utils/files";
  import {
    calculateDownloadPercent,
    formatTransferSpeed,
  } from "$lib/utils/models";
  import {
    formatRuntimeVersion,
    isRuntimeBusy,
    isRuntimeInstalled,
  } from "$lib/utils/runtimes";

  interface Props {
    pack: RuntimePackInfo;
    progress?: RuntimeDownloadProgressEvent;
    isBusy?: boolean;
    errorMessage?: string | null;
    onInstall: (runtimeId: string) => void;
    onSetActive: (pack: RuntimePackInfo) => void;
  }

  let {
    pack,
    progress,
    isBusy = false,
    errorMessage = null,
    onInstall,
    onSetActive,
  }: Props = $props();

  let notesExpanded = $state(false);

  const isCompatible = $derived(pack.compatibility === "compatible");
  const installed = $derived(isRuntimeInstalled(pack));
  const activeTransfer = $derived(isRuntimeBusy(pack));
  const hasUpdate = $derived(pack.status === "update_available");

  const percent = $derived.by(() => {
    if (!progress) {
      return 0;
    }
    return calculateDownloadPercent(
      progress.bytes_downloaded,
      progress.total_bytes || pack.size_bytes,
    );
  });

  const speedLabel = $derived(
    progress ? formatTransferSpeed(progress.speed_bps) : "",
  );

  const versionBadgeText = $derived.by(() => {
    const targetVer = formatRuntimeVersion(pack.version);
    if (hasUpdate && pack.installed_version) {
      return `${formatRuntimeVersion(pack.installed_version)} → ${targetVer}`;
    }
    return `${m.settings_runtime_status_latest()} · ${targetVer}`;
  });

  const transferStatusLabel = $derived.by(() => {
    if (pack.status === "verifying") {
      return m.settings_model_status_verifying();
    }
    if (pack.status === "extracting") {
      return m.settings_runtime_status_extracting();
    }
    return m.settings_model_status_downloading({ percent: String(percent) });
  });
</script>

<article
  aria-label={pack.name}
  class={cn(
    "flex flex-col gap-3 rounded-xl border px-5 py-4.5 transition-colors",
    pack.is_active
      ? "border-info bg-card"
      : !isCompatible
        ? "border-border bg-muted/60"
        : "border-border bg-card",
  )}
>
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div class="flex min-w-0 flex-1 flex-col gap-1.5">
      <div class="flex flex-wrap items-center gap-2">
        <h3
          class={cn(
            "text-[15px] leading-5.5 font-semibold",
            isCompatible ? "text-foreground" : "text-muted-foreground",
          )}
        >
          {pack.name}
        </h3>

        {#if !isCompatible}
          <span
            class="rounded-full bg-destructive-subtle px-2 py-0.5 text-[11px] font-semibold text-destructive-subtle-foreground"
          >
            {m.settings_runtime_status_non_compatible()}
          </span>
        {:else if hasUpdate}
          <span
            class="rounded-full bg-warning-subtle px-2 py-0.5 text-[11px] font-semibold text-warning-subtle-foreground"
          >
            {versionBadgeText}
          </span>
        {:else}
          <span
            class="rounded-full bg-success-subtle px-2 py-0.5 text-[11px] font-semibold text-success-subtle-foreground"
          >
            {versionBadgeText}
          </span>
        {/if}

        {#if pack.is_active}
          <span
            class="rounded-full bg-info-subtle px-2 py-0.5 text-[11px] font-semibold text-info-subtle-foreground"
          >
            {m.settings_runtime_badge_active()}
          </span>
        {/if}

        <span
          class="rounded-sm bg-muted px-2 py-0.5 text-[11px] font-semibold uppercase text-muted-foreground"
        >
          {pack.backend_type}
        </span>
      </div>

      <p class="text-[13px] leading-4.5 text-muted-foreground">
        {!isCompatible && pack.compatibility_reason
          ? pack.compatibility_reason
          : pack.description}
      </p>

      <div class="flex flex-wrap items-center gap-3.5 text-xs font-medium">
        <span class="text-muted-foreground">
          {formatBytes(pack.size_bytes)}
        </span>
        <span class="text-muted-foreground">
          {m.settings_model_license_label({ license: pack.license })}
        </span>

        {#if pack.release_notes.trim().length > 0}
          <button
            type="button"
            aria-expanded={notesExpanded}
            onclick={() => {
              notesExpanded = !notesExpanded;
            }}
            class={cn(
              "inline-flex cursor-pointer items-center gap-1 transition-colors outline-none focus-visible:underline",
              isCompatible
                ? "text-info hover:underline"
                : "text-muted-foreground hover:text-foreground",
            )}
          >
            <span>{m.settings_runtime_release_notes_label()}</span>
            {#if notesExpanded}
              <ChevronUp class="size-3.5" aria-hidden="true" />
            {:else}
              <ChevronDown class="size-3.5" aria-hidden="true" />
            {/if}
          </button>
        {/if}
      </div>
    </div>

    <div class="flex shrink-0 flex-wrap items-center gap-2">
      {#if !isCompatible}
        <Button type="button" variant="outline" size="sm" disabled>
          {m.settings_runtime_action_unavailable()}
        </Button>
      {:else if activeTransfer}
        <Button type="button" variant="outline" size="sm" disabled>
          {transferStatusLabel}
        </Button>
      {:else if hasUpdate}
        {#if !pack.is_active}
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={isBusy}
            onclick={() => onSetActive(pack)}
          >
            {m.settings_runtime_action_set_active()}
          </Button>
        {/if}
        <Button
          type="button"
          variant="default"
          size="sm"
          disabled={isBusy}
          onclick={() => onInstall(pack.id)}
        >
          {m.settings_runtime_action_update()}
        </Button>
      {:else if installed}
        {#if pack.is_active}
          <Button type="button" variant="secondary" size="sm" disabled>
            {m.settings_model_status_installed()}
          </Button>
        {:else}
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={isBusy}
            onclick={() => onSetActive(pack)}
          >
            {m.settings_runtime_action_set_active()}
          </Button>
        {/if}
      {:else}
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={isBusy}
          onclick={() => onInstall(pack.id)}
        >
          {m.settings_model_action_download()}
        </Button>
      {/if}
    </div>
  </div>

  {#if activeTransfer}
    <div class="flex flex-col gap-1.5 pt-1">
      <div
        role="progressbar"
        aria-label={m.settings_runtime_progress_aria({ runtime: pack.name })}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        class="h-2 w-full overflow-hidden rounded-full bg-muted"
      >
        <div
          class="h-full rounded-full bg-primary transition-[width] duration-150"
          style={`width: ${percent}%`}
        ></div>
      </div>

      <div
        class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground"
      >
        <span>{transferStatusLabel}</span>
        {#if progress}
          <span>
            {m.settings_model_progress_bytes({
              downloaded: formatBytes(progress.bytes_downloaded),
              total: formatBytes(progress.total_bytes || pack.size_bytes),
            })}
            {#if speedLabel}
              · {speedLabel}
            {/if}
          </span>
        {/if}
      </div>
    </div>
  {/if}

  {#if notesExpanded && pack.release_notes.trim().length > 0}
    <div
      class="rounded-lg border border-border bg-muted/50 px-3.5 py-2.5 text-xs leading-5 text-muted-foreground"
    >
      {pack.release_notes}
    </div>
  {/if}

  {#if errorMessage}
    <p
      role="alert"
      class="flex items-start gap-2 rounded-lg border border-destructive/30 bg-destructive-subtle px-3 py-2 text-xs font-medium text-destructive-subtle-foreground"
    >
      <AlertTriangle class="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
      <span>{errorMessage}</span>
    </p>
  {/if}
</article>

