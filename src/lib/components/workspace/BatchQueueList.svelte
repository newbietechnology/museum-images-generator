<script lang="ts">
  import {
    CheckCircle2,
    Clock,
    FolderOpen,
    Image as ImageIcon,
    Loader2,
    TriangleAlert,
    X,
    XCircle,
  } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";
  import type { BatchQueueItem } from "$lib/types/workspace";
  import { formatPercentDelta } from "$lib/utils/compress";
  import { formatBytes, getBasename } from "$lib/utils/files";
  import { cn } from "$lib/utils.js";

  interface Props {
    items: BatchQueueItem[];
    selectedId?: string | null;
    disabled?: boolean;
    onSelectItem?: (id: string) => void;
    onRemoveItem?: (id: string) => void;
    onReveal?: (path: string) => void | Promise<void>;
    class?: string;
  }

  let {
    items,
    selectedId = null,
    disabled = false,
    onSelectItem,
    onRemoveItem,
    onReveal,
    class: className,
  }: Props = $props();

  function statusLabel(status: BatchQueueItem["status"]): string {
    switch (status) {
      case "pending":
        return m.tools_compress_status_pending();
      case "processing":
        return m.common_status_processing();
      case "completed":
        return m.common_status_completed();
      case "skipped":
        return m.tools_compress_status_skipped();
      case "failed":
        return m.common_status_failed();
    }
  }
</script>

<ul
  data-testid="batch-queue-list"
  class={cn("flex w-full flex-col gap-2", className)}
>
  {#each items as item (item.id)}
    {@const fileName = getBasename(item.inputPath) || item.inputPath}
    {@const isSelected = selectedId === item.id}
    {@const isLarger =
      item.bytesSaved !== null &&
      item.bytesSaved !== undefined &&
      item.bytesSaved < 0}
    {@const hasResultSizes =
      item.originalSizeBytes !== null &&
      item.originalSizeBytes !== undefined &&
      item.outputSizeBytes !== null &&
      item.outputSizeBytes !== undefined}
    <li
      data-testid="batch-queue-item"
      class={cn(
        "flex items-center justify-between gap-3 rounded-lg border bg-card p-2.5 text-card-foreground transition-colors",
        isSelected ? "border-primary ring-1 ring-primary/30" : "border-border",
      )}
    >
      <button
        type="button"
        aria-label={m.tools_compress_batch_select_aria({ name: fileName })}
        aria-current={isSelected ? "true" : undefined}
        onclick={() => onSelectItem?.(item.id)}
        class="flex min-w-0 flex-1 items-center gap-3 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <div
          class="flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-md border border-border bg-viewport"
        >
          {#if item.previewSrc}
            <img
              src={item.previewSrc}
              alt={fileName}
              class="size-full object-cover"
            />
          {:else}
            <ImageIcon
              class="size-4 text-muted-foreground"
              strokeWidth={1.75}
              aria-hidden="true"
            />
          {/if}
        </div>

        <div class="flex min-w-0 flex-1 flex-col gap-0.5">
          <div class="flex items-center gap-2">
            <span class="truncate text-sm font-medium text-foreground">
              {fileName}
            </span>
            {#if item.format}
              <span
                class="shrink-0 rounded bg-muted px-1.5 py-0.5 text-[10px] font-semibold text-muted-foreground uppercase"
              >
                {item.format}
              </span>
            {/if}
          </div>

          <div
            class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground tabular-nums"
          >
            {#if item.width && item.height}
              <span>{item.width}×{item.height}</span>
            {/if}

            {#if hasResultSizes}
              <span>
                {formatBytes(item.originalSizeBytes ?? 0)} → {formatBytes(
                  item.outputSizeBytes ?? 0,
                )}
              </span>
              {#if item.percentSaved !== null && item.percentSaved !== undefined}
                <span
                  data-testid="batch-item-delta"
                  class={cn(
                    "inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-semibold",
                    isLarger
                      ? "bg-warning-subtle text-warning-subtle-foreground"
                      : "bg-success-subtle text-success-subtle-foreground",
                  )}
                >
                  {formatPercentDelta(item.percentSaved)}
                </span>
              {/if}
            {:else if item.originalSizeBytes !== null && item.originalSizeBytes !== undefined}
              <span>{formatBytes(item.originalSizeBytes)}</span>
            {/if}

            {#if item.warningText}
              <span
                class="inline-flex items-center gap-1 text-warning-subtle-foreground"
              >
                <TriangleAlert
                  class="size-3 shrink-0"
                  strokeWidth={1.75}
                  aria-hidden="true"
                />
                <span class="truncate">{item.warningText}</span>
              </span>
            {/if}
          </div>
        </div>
      </button>

      <div class="flex shrink-0 items-center gap-1.5">
        <span
          class={cn(
            "inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium",
            item.status === "completed" &&
              "bg-success-subtle text-success-subtle-foreground",
            item.status === "processing" &&
              "bg-info-subtle text-info-subtle-foreground",
            item.status === "failed" &&
              "bg-destructive-subtle text-destructive-subtle-foreground",
            (item.status === "pending" || item.status === "skipped") &&
              "bg-muted text-muted-foreground",
          )}
        >
          {#if item.status === "completed"}
            <CheckCircle2 class="size-3" strokeWidth={2} aria-hidden="true" />
          {:else if item.status === "processing"}
            <Loader2
              class="size-3 animate-spin"
              strokeWidth={2}
              aria-hidden="true"
            />
          {:else if item.status === "failed"}
            <XCircle class="size-3" strokeWidth={2} aria-hidden="true" />
          {:else}
            <Clock class="size-3" strokeWidth={2} aria-hidden="true" />
          {/if}
          <span>{statusLabel(item.status)}</span>
        </span>

        {#if item.outputPath && onReveal}
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={m.tools_compress_batch_reveal_aria({ name: fileName })}
            title={m.common_action_reveal_explorer()}
            onclick={() => void onReveal(item.outputPath!)}
          >
            <FolderOpen class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
          </Button>
        {/if}

        {#if onRemoveItem}
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            {disabled}
            aria-label={m.tools_compress_batch_remove_aria({ name: fileName })}
            onclick={() => onRemoveItem(item.id)}
          >
            <X class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
          </Button>
        {/if}
      </div>
    </li>
  {/each}
</ul>

