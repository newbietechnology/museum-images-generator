<script lang="ts">
  import { TriangleAlert } from "@lucide/svelte";
  import * as m from "$lib/paraglide/messages";
  import type { CompressBatchResult } from "$lib/types/compress";
  import { formatSavedPercentNumber } from "$lib/utils/compress";
  import { formatBytes } from "$lib/utils/files";
  import { cn } from "$lib/utils.js";

  interface Props {
    batchResult: CompressBatchResult;
    hasLargerWarning?: boolean;
    class?: string;
  }

  let {
    batchResult,
    hasLargerWarning = false,
    class: className,
  }: Props = $props();

  const RING_RADIUS = 24;
  const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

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

  const headlineText = $derived.by(() => {
    if (isLargerTotal) {
      return m.tools_compress_larger_delta({
        percent: percentMagnitude,
        before: beforeStr,
        after: afterStr,
      });
    }
    if (batchResult.items.length > 1) {
      return m.tools_compress_result_batch_smaller_headline({
        percent: percentMagnitude,
      });
    }
    return m.tools_compress_result_smaller_headline({
      percent: percentMagnitude,
    });
  });
</script>

<div
  data-testid="compress-savings-banner"
  role="status"
  aria-live="polite"
  class={cn(
    "flex flex-wrap items-center gap-4 rounded-xl border px-4 py-3",
    isWarningAppearance
      ? "border-warning/35 bg-warning-subtle text-warning-subtle-foreground"
      : "border-border bg-card text-card-foreground shadow-xs",
    className,
  )}
>
  <!-- Paper Kompress Img -> Result circular savings donut ring -->
  <div
    data-testid="compress-savings-ring"
    class="relative flex size-15 shrink-0 items-center justify-center"
  >
    <svg
      viewBox="0 0 56 56"
      aria-hidden="true"
      class="size-full -rotate-90"
    >
      <circle
        cx="28"
        cy="28"
        r={RING_RADIUS}
        fill="none"
        stroke="currentColor"
        stroke-width="5"
        class="text-muted"
      />
      <circle
        cx="28"
        cy="28"
        r={RING_RADIUS}
        fill="none"
        stroke="currentColor"
        stroke-width="5"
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
      class="pointer-events-none absolute inset-0 flex flex-col items-center justify-center leading-none"
    >
      <span class="text-xs font-bold text-foreground tabular-nums">
        {ringDisplayPercent}
      </span>
      <span
        class="mt-0.5 text-[8px] font-semibold tracking-wider text-muted-foreground uppercase"
      >
        {ringCaption}
      </span>
    </div>
  </div>

  <!-- Savings headline & before -> after byte diff -->
  <div class="flex min-w-0 flex-1 flex-col gap-0.5">
    <p class="text-sm font-semibold text-foreground">
      {headlineText}
    </p>

    <div class="flex flex-wrap items-center gap-2 text-xs tabular-nums">
      <span class="font-bold text-foreground">
        {beforeStr} → {afterStr}
      </span>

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
</div>
