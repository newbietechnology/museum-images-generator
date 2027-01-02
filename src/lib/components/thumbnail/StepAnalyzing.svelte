<script lang="ts">
  import AlertCircleIcon from "@lucide/svelte/icons/alert-circle";
  import ArrowLeftIcon from "@lucide/svelte/icons/arrow-left";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";
  import XIcon from "@lucide/svelte/icons/x";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import * as m from "$lib/paraglide/messages";
  import {
    isTerminalJobStatus,
    type IpcError,
    type JobProgressEvent,
  } from "$lib/types/ipc";
  import type { ThumbnailAnalyzeStage } from "$lib/types/thumbnail";
  import {
    clampProgressPercent,
    formatElapsedDuration,
  } from "$lib/utils/viewer";
  import { cn } from "$lib/utils.js";

  interface Props {
    job: JobProgressEvent | undefined;
    stage: ThumbnailAnalyzeStage | null;
    cancelling?: boolean;
    jobError?: IpcError | null;
    emptyResultWarning?: boolean;
    onCancel: () => void | Promise<void>;
    onRetry: () => void | Promise<unknown>;
    onBack: () => void;
    class?: string;
  }

  let {
    job,
    stage,
    cancelling = false,
    jobError = null,
    emptyResultWarning = false,
    onCancel,
    onRetry,
    onBack,
    class: className,
  }: Props = $props();

  const GAUGE_RADIUS = 52;
  const GAUGE_CIRCUMFERENCE = 2 * Math.PI * GAUGE_RADIUS;

  let elapsedSeconds = $state(0);

  const isTerminal = $derived(
    job ? isTerminalJobStatus(job.status) : Boolean(jobError || emptyResultWarning),
  );

  const isRunning = $derived(!isTerminal && !jobError && !emptyResultWarning);

  const percent = $derived(
    job ? clampProgressPercent(job.progress) : 0,
  );

  const strokeDashoffset = $derived(
    GAUGE_CIRCUMFERENCE * (1 - percent / 100),
  );

  const stageLabel = $derived.by<string>(() => {
    if (cancelling) {
      return m.common_status_cancelling();
    }
    switch (stage) {
      case "staging_video":
        return m.tools_thumbnail_stage_staging_video();
      case "downloading_video":
        return m.tools_thumbnail_stage_downloading_video();
      case "scanning_frames":
        return m.tools_thumbnail_stage_scanning_frames();
      case "extracting_context":
        return m.tools_thumbnail_stage_extracting_context();
      case "scoring_frames":
        return m.tools_thumbnail_stage_scoring_frames();
      case "analyzing_vlm":
        return m.tools_thumbnail_stage_analyzing_vlm();
      case "harmonizing_face":
        return m.tools_thumbnail_stage_harmonizing_face();
      case "rendering_variants":
        return m.tools_thumbnail_stage_rendering_variants();
      default:
        return job?.status === "queued"
          ? m.common_status_queued()
          : m.common_status_processing();
    }
  });

  $effect(() => {
    const _jobId = job?.job_id ?? null;
    void _jobId;
    elapsedSeconds = 0;
  });

  $effect(() => {
    if (!isRunning) {
      return;
    }
    const timer = setInterval(() => {
      elapsedSeconds += 1;
    }, 1000);
    return () => {
      clearInterval(timer);
    };
  });

  function handleWindowKeyDown(event: KeyboardEvent): void {
    if (event.key === "Escape" && isRunning && !cancelling) {
      event.preventDefault();
      void onCancel();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeyDown} />

<Card.Root class={cn("w-full max-w-lg", className)}>
  <Card.Content class="flex flex-col items-center gap-5 py-8 text-center">
    {#if jobError}
      <div
        role="alert"
        data-testid="thumbnail-analyze-error"
        class="flex w-full flex-col items-center gap-3"
      >
        <div
          class="flex size-12 items-center justify-center rounded-full bg-destructive-subtle text-destructive-subtle-foreground"
        >
          <AlertCircleIcon class="size-6" aria-hidden="true" />
        </div>
        <div class="flex flex-col gap-1">
          <h2 class="text-base font-semibold text-foreground">
            {m.common_state_error_title()}
          </h2>
          <p class="text-sm text-foreground">{jobError.message}</p>
          <p class="text-xs text-muted-foreground">{jobError.recovery}</p>
          <p class="text-[11px] text-muted-foreground tabular-nums">
            {m.common_state_error_code_label({ code: jobError.code })}
          </p>
        </div>

        <div class="flex flex-wrap items-center justify-center gap-2 pt-2">
          <Button type="button" variant="outline" size="lg" onclick={onBack}>
            <ArrowLeftIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.tools_thumbnail_back_action()}</span>
          </Button>
          <Button type="button" variant="default" size="lg" onclick={onRetry}>
            <RefreshCwIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.common_action_retry()}</span>
          </Button>
        </div>
      </div>
    {:else if emptyResultWarning}
      <div
        role="status"
        data-testid="thumbnail-analyze-empty"
        class="flex w-full flex-col items-center gap-3"
      >
        <div
          class="flex size-12 items-center justify-center rounded-full bg-warning-subtle text-warning-subtle-foreground"
        >
          <AlertCircleIcon class="size-6" aria-hidden="true" />
        </div>
        <div class="flex flex-col gap-1">
          <h2 class="text-base font-semibold text-foreground">
            {m.tools_thumbnail_empty_result_title()}
          </h2>
          <p class="text-xs text-muted-foreground">
            {m.tools_thumbnail_empty_result_body()}
          </p>
        </div>

        <div class="flex flex-wrap items-center justify-center gap-2 pt-2">
          <Button type="button" variant="outline" size="lg" onclick={onBack}>
            <ArrowLeftIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.tools_thumbnail_back_action()}</span>
          </Button>
          <Button type="button" variant="default" size="lg" onclick={onRetry}>
            <RefreshCwIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.common_action_retry()}</span>
          </Button>
        </div>
      </div>
    {:else}
      <div
        role="progressbar"
        aria-label={m.tools_thumbnail_analyzing_title()}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        class="relative flex size-32 items-center justify-center"
      >
        <svg class="size-full -rotate-90" viewBox="0 0 120 120" aria-hidden="true">
          <circle
            cx="60"
            cy="60"
            r={GAUGE_RADIUS}
            fill="none"
            stroke="currentColor"
            stroke-width="8"
            class="text-muted"
          />
          <circle
            cx="60"
            cy="60"
            r={GAUGE_RADIUS}
            fill="none"
            stroke="currentColor"
            stroke-width="8"
            stroke-linecap="round"
            stroke-dasharray={GAUGE_CIRCUMFERENCE}
            stroke-dashoffset={strokeDashoffset}
            class="text-info transition-all duration-200"
          />
        </svg>
        <span
          data-testid="thumbnail-analyze-percent"
          class="absolute text-2xl font-bold text-foreground tabular-nums"
        >
          {percent}%
        </span>
      </div>

      <div class="flex flex-col gap-1">
        <h2 class="text-base font-semibold text-foreground">
          {m.tools_thumbnail_analyzing_title()}
        </h2>
        <p
          role="status"
          aria-live="polite"
          data-testid="thumbnail-analyze-stage"
          class="text-sm text-muted-foreground"
        >
          {stageLabel}
        </p>
        <p class="text-xs text-muted-foreground tabular-nums">
          {m.common_state_loading_elapsed_label({
            duration: formatElapsedDuration(elapsedSeconds),
          })}
          · {m.common_state_loading_cancel_hint()}
        </p>
      </div>

      <Button
        type="button"
        variant="outline"
        size="lg"
        disabled={cancelling}
        onclick={onCancel}
      >
        <XIcon data-icon="inline-start" aria-hidden="true" />
        <span>
          {cancelling
            ? m.common_status_cancelling()
            : m.common_action_cancel()}
        </span>
      </Button>
    {/if}
  </Card.Content>
</Card.Root>
