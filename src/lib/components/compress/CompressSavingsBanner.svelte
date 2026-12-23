<script lang="ts">
  import {
    CheckCircle2,
    Download,
    RotateCcw,
    TriangleAlert,
    X,
  } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";
  import type { CompressBatchResult } from "$lib/types/compress";
  import type { SaveImagesResult } from "$lib/types/ipc";
  import { formatSavedPercentNumber } from "$lib/utils/compress";
  import { formatBytes } from "$lib/utils/files";
  import { cn } from "$lib/utils.js";

  interface Props {
    batchResult: CompressBatchResult;
    hasLargerWarning?: boolean;
    keptOriginalCount?: number;
    isSaving?: boolean;
    canSave?: boolean;
    saveResult?: SaveImagesResult | null;
    onSave?: () => void | Promise<void>;
    onProcessAnother?: () => void;
    onDismissSaveResult?: () => void;
    class?: string;
  }

  let {
    batchResult,
    hasLargerWarning = false,
    keptOriginalCount = 0,
    isSaving = false,
    canSave = false,
    saveResult = null,
    onSave,
    onProcessAnother,
    onDismissSaveResult,
    class: className,
  }: Props = $props();

  const RING_RADIUS = 31;
  const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

  const isBatch = $derived(batchResult.items.length > 1);
  const isLargerTotal = $derived(batchResult.total_bytes_saved < 0);
  const isWarningAppearance = $derived(hasLargerWarning || isLargerTotal);
  const beforeStr = $derived(formatBytes(batchResult.total_original_bytes));
  const afterStr = $derived(formatBytes(batchResult.total_compressed_bytes));

  const percentMagnitude = $derived(
    formatSavedPercentNumber(Math.abs(batchResult.total_percent_saved)),
  );

  const ringDisplayPercent = $derived(
    isLargerTotal ? `+${percentMagnitude}%` : `${percentMagnitude}%`,
  );

  const ringCaption = $derived(
    isLargerTotal
      ? m.tools_compress_larger_ring_label()
      : m.tools_compress_saved_ring_label(),
  );

  const ringProgressRatio = $derived(
    isLargerTotal
      ? 1
      : Math.min(1, Math.max(0, batchResult.total_percent_saved / 100)),
  );

  const ringDashOffset = $derived(
    RING_CIRCUMFERENCE * (1 - ringProgressRatio),
  );

  const completionDescription = $derived(
    isBatch
      ? m.tools_compress_complete_description_batch({
          count: batchResult.processed_count,
        })
      : m.tools_compress_complete_description_single(),
  );

  const saveActionLabel = $derived.by(() => {
    if (isSaving) {
      return m.tools_compress_saving_label();
    }
    return isBatch
      ? m.tools_compress_action_save_batch()
      : m.tools_compress_action_save_single();
  });

  const headlineText = $derived.by(() => {
    if (isLargerTotal) {
      return m.tools_compress_larger_delta({
        percent: percentMagnitude,
        before: beforeStr,
        after: afterStr,
      });
    }
    if (isBatch) {
      return m.tools_compress_result_batch_smaller_headline({
        percent: percentMagnitude,
      });
    }
    return m.tools_compress_result_smaller_headline({
      percent: percentMagnitude,
    });
  });

  const saveFeedbackText = $derived.by(() => {
    if (!saveResult) {
      return null;
    }
    if (saveResult.failures.length > 0) {
      return m.tools_compress_save_partial_warning({
        saved: saveResult.saved_count,
        destination: saveResult.destination,
        failed: saveResult.failures.length,
      });
    }
    if (saveResult.saved_count > 1) {
      return m.tools_compress_save_success_batch({
        count: saveResult.saved_count,
        destination: saveResult.destination,
      });
    }
    return m.tools_compress_save_success_single({
      destination: saveResult.destination,
    });
  });
</script>

<section
  data-testid="compress-savings-banner"
  role="status"
  aria-live="polite"
  class={cn(
    "flex flex-col gap-3 rounded-xl border-2 px-5 py-4 shadow-sm",
    isWarningAppearance
      ? "border-warning/40 bg-warning-subtle text-warning-subtle-foreground"
      : "border-success/40 bg-card text-card-foreground",
    className,
  )}
>
  <div class="flex flex-wrap items-center gap-4">
    <!-- Paper Kompress Img -> Result circular savings donut ring -->
    <div
      data-testid="compress-savings-ring"
      class="relative flex size-20 shrink-0 items-center justify-center"
    >
      <svg viewBox="0 0 72 72" aria-hidden="true" class="size-full -rotate-90">
        <circle
          cx="36"
          cy="36"
          r={RING_RADIUS}
          fill="none"
          stroke="currentColor"
          stroke-width="4.5"
          class="text-muted"
        />
        <circle
          cx="36"
          cy="36"
          r={RING_RADIUS}
          fill="none"
          stroke="currentColor"
          stroke-width="4.5"
          stroke-linecap="round"
          stroke-dasharray={RING_CIRCUMFERENCE}
          stroke-dashoffset={ringDashOffset}
          class={cn(
            "transition-all duration-300",
            isWarningAppearance ? "text-warning" : "text-primary",
          )}
        />
      </svg>
      <div
        class="pointer-events-none absolute inset-0 flex flex-col items-center justify-center px-2 text-center leading-none"
      >
        <span class="text-sm font-bold text-foreground tabular-nums">
          {ringDisplayPercent}
        </span>
        <span
          class="mt-1 max-w-full truncate text-[8px] font-semibold tracking-tight text-muted-foreground uppercase"
        >
          {ringCaption}
        </span>
      </div>
    </div>

    <!-- Unmistakable completion message + savings telemetry -->
    <div class="flex min-w-0 flex-1 flex-col gap-1">
      <div class="flex flex-wrap items-center gap-2">
        {#if isWarningAppearance}
          <TriangleAlert
            class="size-4 shrink-0 text-warning"
            strokeWidth={2}
            aria-hidden="true"
          />
        {:else}
          <CheckCircle2
            class="size-4 shrink-0 text-success"
            strokeWidth={2}
            aria-hidden="true"
          />
        {/if}
        <h2 class="text-base font-bold text-foreground">
          {m.tools_compress_complete_title()}
        </h2>
      </div>

      <p
        data-testid="compress-complete-description"
        class="text-sm font-medium text-foreground"
      >
        {completionDescription}
      </p>

      <div
        class="flex flex-wrap items-center gap-x-2.5 gap-y-1 text-xs tabular-nums"
      >
        <span class="font-medium text-muted-foreground">{headlineText}</span>
        <span class="font-bold text-foreground">
          {beforeStr} → {afterStr}
        </span>

        {#if keptOriginalCount > 0}
          <span
            class="inline-flex items-center rounded-full border border-border bg-muted px-2 py-0.5 text-[11px] font-medium text-muted-foreground"
          >
            {m.tools_compress_complete_kept_original_note({
              count: keptOriginalCount,
            })}
          </span>
        {/if}

        {#if isWarningAppearance}
          <span
            class="inline-flex items-center gap-1 font-medium text-warning-subtle-foreground"
          >
            <TriangleAlert
              class="size-3.5 shrink-0"
              strokeWidth={1.75}
              aria-hidden="true"
            />
            <span>{m.tools_compress_larger_warning()}</span>
          </span>
        {/if}
      </div>
    </div>

    <!-- Direct actions aligned with Paper Result -->
    {#if onProcessAnother || onSave}
      <div class="flex shrink-0 flex-wrap items-center gap-2">
        {#if onProcessAnother}
          <Button
            type="button"
            variant="outline"
            size="default"
            onclick={onProcessAnother}
            class="gap-2"
          >
            <RotateCcw class="size-4" strokeWidth={1.75} aria-hidden="true" />
            <span>{m.common_action_process_another()}</span>
          </Button>
        {/if}

        {#if onSave}
          <Button
            type="button"
            variant="default"
            size="default"
            disabled={!canSave}
            onclick={() => void onSave()}
            class="gap-2"
          >
            <Download class="size-4" strokeWidth={1.75} aria-hidden="true" />
            <span>{saveActionLabel}</span>
          </Button>
        {/if}
      </div>
    {/if}
  </div>

  {#if saveResult && saveFeedbackText}
    <div
      data-testid="compress-save-feedback"
      role="status"
      aria-live="polite"
      class={cn(
        "flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs font-medium",
        saveResult.failures.length > 0
          ? "border-warning/35 bg-warning-subtle text-warning-subtle-foreground"
          : "border-success/30 bg-success-subtle text-success-subtle-foreground",
      )}
    >
      <div class="flex min-w-0 items-center gap-2">
        {#if saveResult.failures.length > 0}
          <TriangleAlert
            class="size-3.5 shrink-0"
            strokeWidth={1.75}
            aria-hidden="true"
          />
        {:else}
          <CheckCircle2
            class="size-3.5 shrink-0"
            strokeWidth={1.75}
            aria-hidden="true"
          />
        {/if}
        <span class="truncate">{saveFeedbackText}</span>
      </div>

      {#if onDismissSaveResult}
        <button
          type="button"
          aria-label={m.common_action_close()}
          onclick={onDismissSaveResult}
          class="shrink-0 rounded p-0.5 opacity-75 transition-opacity hover:opacity-100"
        >
          <X class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
        </button>
      {/if}
    </div>
  {/if}
</section>
