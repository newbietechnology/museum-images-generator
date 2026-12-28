<script lang="ts">
  import {
    Ban,
    CheckCircle2,
    LoaderCircle,
    X,
    XCircle,
  } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";
  import { isTerminalJobStatus, type JobProgressEvent } from "$lib/types/ipc";
  import {
    clampProgressPercent,
    formatElapsedDuration,
  } from "$lib/utils/viewer";
  import { cn } from "$lib/utils.js";

  interface Props {
    job: JobProgressEvent;
    onCancel?: () => void | Promise<void>;
    cancelling?: boolean;
    tileCurrent?: number;
    tileTotal?: number;
    elapsedSeconds?: number;
    enableEscShortcut?: boolean;
    class?: string;
  }

  let {
    job,
    onCancel,
    cancelling = false,
    tileCurrent,
    tileTotal,
    elapsedSeconds,
    enableEscShortcut = true,
    class: className,
  }: Props = $props();

  let internalCancelling = $state(false);
  let autoElapsedSeconds = $state(0);

  const isTerminal = $derived(isTerminalJobStatus(job.status));
  const isCancelling = $derived(!isTerminal && (cancelling || internalCancelling));
  const canCancel = $derived(Boolean(onCancel) && !isTerminal && !isCancelling);
  const percent = $derived(clampProgressPercent(job.progress));

  const resolvedElapsedSeconds = $derived(
    elapsedSeconds !== undefined ? elapsedSeconds : autoElapsedSeconds,
  );

  const statusLabel = $derived.by(() => {
    if (isCancelling) {
      return m.common_status_cancelling();
    }
    switch (job.status) {
      case "queued":
        return m.common_status_queued();
      case "running":
        return m.common_status_processing();
      case "completed":
        return m.common_status_completed();
      case "failed":
        return m.common_status_failed();
      case "cancelled":
        return m.common_status_cancelled();
    }
  });

  const resolvedTileCurrent = $derived.by(() => {
    if (tileCurrent !== undefined) {
      return tileCurrent;
    }
    const raw =
      job.message_params?.tile_current ?? job.message_params?.tile;
    return typeof raw === "number" ? raw : undefined;
  });

  const resolvedTileTotal = $derived.by(() => {
    if (tileTotal !== undefined) {
      return tileTotal;
    }
    const raw =
      job.message_params?.tile_total ?? job.message_params?.total;
    return typeof raw === "number" ? raw : undefined;
  });

  const counterText = $derived.by(() => {
    const parts: string[] = [];
    const isUpscaleTileEvent = job.message_key === "job_upscale_tile";
    if (job.item_total > 0 && !isUpscaleTileEvent) {
      const clampedCurrent = Math.min(
        Math.max(job.item_index, 0),
        job.item_total,
      );
      parts.push(
        m.common_batch_progress({
          current: clampedCurrent,
          total: job.item_total,
        }),
      );
    }
    if (
      resolvedTileCurrent !== undefined &&
      resolvedTileTotal !== undefined &&
      resolvedTileTotal > 0
    ) {
      parts.push(
        m.tools_enhance_tile_progress({
          current: resolvedTileCurrent,
          total: resolvedTileTotal,
        }),
      );
    }
    return parts.join(" · ");
  });

  const barFillClass = $derived.by(() => {
    switch (job.status) {
      case "completed":
        return "bg-success";
      case "failed":
        return "bg-destructive";
      case "cancelled":
        return "bg-muted-foreground";
      default:
        return "bg-info";
    }
  });

  // Reset internal state when tracking a new job ID.
  $effect(() => {
    const _jobId = job.job_id;
    void _jobId;
    internalCancelling = false;
    autoElapsedSeconds = 0;
  });

  // Increment elapsed timer every second while the job is active and uncontrolled.
  $effect(() => {
    if (elapsedSeconds !== undefined || isTerminal) {
      return;
    }
    const timer = setInterval(() => {
      autoElapsedSeconds += 1;
    }, 1000);
    return () => {
      clearInterval(timer);
    };
  });

  async function handleCancel(): Promise<void> {
    if (!canCancel || !onCancel) {
      return;
    }
    internalCancelling = true;
    try {
      await onCancel();
    } catch {
      internalCancelling = false;
    }
  }

  $effect(() => {
    if (!enableEscShortcut || !canCancel || typeof window === "undefined") {
      return;
    }

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) {
        event.preventDefault();
        void handleCancel();
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  });
</script>

<div
  role="status"
  aria-live="polite"
  aria-busy={!isTerminal}
  class={cn(
    "flex w-full max-w-md flex-col gap-4 rounded-xl border border-border bg-card p-6 text-card-foreground shadow-lg",
    className,
  )}
>
  <div class="flex items-center justify-between gap-3">
    <div class="flex items-center gap-2.5">
      {#if job.status === "completed"}
        <CheckCircle2
          class="size-4.5 shrink-0 text-success"
          strokeWidth={2}
          aria-hidden="true"
        />
      {:else if job.status === "failed"}
        <XCircle
          class="size-4.5 shrink-0 text-destructive"
          strokeWidth={2}
          aria-hidden="true"
        />
      {:else if job.status === "cancelled"}
        <Ban
          class="size-4.5 shrink-0 text-muted-foreground"
          strokeWidth={2}
          aria-hidden="true"
        />
      {:else}
        <LoaderCircle
          class="size-4.5 shrink-0 animate-spin text-info"
          strokeWidth={2}
          aria-hidden="true"
        />
      {/if}
      <span class="text-sm font-semibold">{statusLabel}</span>
    </div>

    <span class="text-sm font-bold tabular-nums">{percent}%</span>
  </div>

  <div
    role="progressbar"
    aria-label={statusLabel}
    aria-valuemin={0}
    aria-valuemax={100}
    aria-valuenow={percent}
    class="h-2 w-full overflow-hidden rounded-full bg-muted"
  >
    <div
      class={cn(
        "h-full rounded-full transition-[width] duration-150",
        barFillClass,
      )}
      style:width={`${percent}%`}
    ></div>
  </div>

  <div
    class="flex items-center justify-between gap-3 text-xs font-medium text-muted-foreground tabular-nums"
  >
    <span>{counterText}</span>
    <span>
      {m.common_state_loading_elapsed_label({
        duration: formatElapsedDuration(resolvedElapsedSeconds),
      })}
    </span>
  </div>

  {#if onCancel && !isTerminal}
    <div
      class="flex items-center justify-between gap-3 border-t border-border pt-3"
    >
      <span class="text-xs text-muted-foreground">
        {enableEscShortcut ? m.common_state_loading_cancel_hint() : ""}
      </span>

      <Button
        type="button"
        variant="outline"
        size="sm"
        disabled={!canCancel}
        onclick={() => void handleCancel()}
      >
        <X class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
        {isCancelling ? m.common_status_cancelling() : m.common_action_cancel()}
      </Button>
    </div>
  {/if}
</div>
