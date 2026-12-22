<script lang="ts">
  import type { Snippet } from "svelte";
  import {
    CheckCircle2,
    Download,
    FolderOpen,
    RotateCcw,
    TriangleAlert,
  } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import { revealInExplorer } from "$lib/ipc/client";
  import * as m from "$lib/paraglide/messages";
  import type { WorkspaceResultSummary } from "$lib/types/workspace";
  import { cn } from "$lib/utils.js";

  interface Props {
    summary: WorkspaceResultSummary;
    checkerboard?: boolean;
    isWarning?: boolean;
    showActionsBar?: boolean;
    showStatusBanner?: boolean;
    onReveal?: (paths: string[]) => void | Promise<void>;
    onExport?: () => void;
    onProcessAnother?: () => void;
    children?: Snippet;
    class?: string;
  }

  let {
    summary,
    checkerboard = false,
    isWarning = false,
    showActionsBar = true,
    showStatusBanner = true,
    onReveal,
    onExport,
    onProcessAnother,
    children,
    class: className,
  }: Props = $props();

  const hasWarningState = $derived(
    isWarning ||
      Boolean(summary.warningText) ||
      summary.failedCount > 0 ||
      (summary.cancelledCount ?? 0) > 0,
  );

  const summaryMessage = $derived.by(() => {
    if (summary.warningText) {
      return summary.warningText;
    }
    if (summary.mode === "batch") {
      if (summary.failedCount > 0) {
        return m.common_state_result_partial_warning({
          succeeded: summary.succeededCount,
          failed: summary.failedCount,
        });
      }
      return m.common_state_result_batch_summary({
        succeeded: summary.succeededCount,
        total: summary.totalCount,
      });
    }
    return summary.summaryText ?? m.common_status_completed();
  });

  const canReveal = $derived(summary.outputPaths.length > 0);

  async function handleReveal(): Promise<void> {
    if (!canReveal) {
      return;
    }
    if (onReveal) {
      await onReveal(summary.outputPaths);
      return;
    }
    await revealInExplorer(summary.outputPaths);
  }

  $effect(() => {
    if (!onExport || typeof window === "undefined") {
      return;
    }

    const onKeyDown = (event: KeyboardEvent) => {
      if (
        (event.ctrlKey || event.metaKey) &&
        !event.shiftKey &&
        !event.altKey &&
        event.key.toLowerCase() === "s"
      ) {
        event.preventDefault();
        onExport();
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  });
</script>

<div class={cn("flex h-full w-full flex-col", className)}>
  {#if showStatusBanner}
    <div
      role="status"
      aria-live="polite"
      class={cn(
        "flex shrink-0 flex-wrap items-center justify-between gap-3 border-b px-4 py-2.5 text-xs font-semibold",
        hasWarningState
          ? "border-warning/30 bg-warning-subtle text-warning-subtle-foreground"
          : "border-success/25 bg-success-subtle text-success-subtle-foreground",
      )}
    >
      <div class="flex items-center gap-2">
        {#if hasWarningState}
          <TriangleAlert
            class="size-4 shrink-0"
            strokeWidth={1.75}
            aria-hidden="true"
          />
        {:else}
          <CheckCircle2
            class="size-4 shrink-0"
            strokeWidth={1.75}
            aria-hidden="true"
          />
        {/if}
        <span>{m.common_status_completed()}</span>
      </div>

      <span class="tabular-nums">{summaryMessage}</span>
    </div>
  {/if}

  <div
    class={cn(
      "relative flex min-h-0 flex-1 items-center justify-center overflow-hidden p-5",
      checkerboard ? "bg-checkerboard" : "bg-viewport",
    )}
  >
    {@render children?.()}
  </div>

  {#if showActionsBar}
    <div
      class="flex shrink-0 flex-wrap items-center justify-end gap-2 border-t border-border bg-card px-4 py-3 text-card-foreground"
    >
      {#if onProcessAnother}
        <Button
          type="button"
          variant="outline"
          size="sm"
          onclick={onProcessAnother}
        >
          <RotateCcw class="size-4" strokeWidth={1.75} aria-hidden="true" />
          {m.common_action_process_another()}
        </Button>
      {/if}

      {#if onExport}
        <Button type="button" variant="secondary" size="sm" onclick={onExport}>
          <Download class="size-4" strokeWidth={1.75} aria-hidden="true" />
          {m.common_action_export()}
        </Button>
      {/if}

      <Button
        type="button"
        variant="default"
        size="sm"
        disabled={!canReveal}
        onclick={() => void handleReveal()}
      >
        <FolderOpen class="size-4" strokeWidth={1.75} aria-hidden="true" />
        {m.common_action_reveal_explorer()}
      </Button>
    </div>
  {/if}
</div>
