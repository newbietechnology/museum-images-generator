<script lang="ts">
  import { Image as ImageIcon, Plus, X } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";
  import type { BatchQueueItem } from "$lib/types/workspace";
  import { formatPercentDelta } from "$lib/utils/compress";
  import { getBasename } from "$lib/utils/files";
  import { cn } from "$lib/utils.js";

  interface Props {
    items: BatchQueueItem[];
    selectedId?: string | null;
    disabled?: boolean;
    onSelectItem?: (id: string) => void;
    onRemoveItem?: (id: string) => void;
    onAddMore?: () => void;
    class?: string;
  }

  let {
    items,
    selectedId = null,
    disabled = false,
    onSelectItem,
    onRemoveItem,
    onAddMore,
    class: className,
  }: Props = $props();
</script>

<div
  data-testid="batch-thumbnail-grid"
  class={cn("flex w-full items-center gap-2 overflow-x-auto py-1", className)}
>
  {#if onAddMore}
    <Button
      type="button"
      variant="outline"
      size="sm"
      {disabled}
      onclick={onAddMore}
      class="h-12 shrink-0 gap-1.5 border-dashed px-3"
    >
      <Plus class="size-4" strokeWidth={1.75} aria-hidden="true" />
      <span>{m.tools_compress_add_more_action()}</span>
    </Button>
  {/if}

  {#each items as item (item.id)}
    {@const fileName = getBasename(item.inputPath) || item.inputPath}
    {@const isSelected = selectedId === item.id}
    {@const hasDelta =
      item.percentSaved !== null && item.percentSaved !== undefined}
    {@const isLarger =
      item.bytesSaved !== null &&
      item.bytesSaved !== undefined &&
      item.bytesSaved < 0}
    <div
      class={cn(
        "relative flex h-12 shrink-0 items-center gap-2 rounded-md border bg-background pr-1.5 pl-1.5 transition-colors",
        isSelected ? "border-primary ring-1 ring-primary/35" : "border-border",
      )}
    >
      <button
        type="button"
        aria-label={m.tools_compress_batch_select_aria({ name: fileName })}
        aria-current={isSelected ? "true" : undefined}
        onclick={() => onSelectItem?.(item.id)}
        class="flex items-center gap-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <div
          class="flex size-8 shrink-0 items-center justify-center overflow-hidden rounded border border-border bg-viewport"
        >
          {#if item.previewSrc}
            <img
              src={item.previewSrc}
              alt={fileName}
              class="size-full object-cover"
            />
          {:else}
            <ImageIcon
              class="size-3.5 text-muted-foreground"
              strokeWidth={1.75}
              aria-hidden="true"
            />
          {/if}
        </div>

        <div class="flex max-w-28 flex-col">
          <span class="truncate text-xs font-medium text-foreground">
            {fileName}
          </span>
          {#if hasDelta}
            <span
              class={cn(
                "text-[10px] font-semibold tabular-nums",
                isLarger
                  ? "text-warning-subtle-foreground"
                  : "text-success-subtle-foreground",
              )}
            >
              {formatPercentDelta(item.percentSaved ?? 0)}
            </span>
          {/if}
        </div>
      </button>

      {#if onRemoveItem}
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          {disabled}
          aria-label={m.tools_compress_batch_remove_aria({ name: fileName })}
          onclick={() => onRemoveItem(item.id)}
          class="size-6 shrink-0"
        >
          <X class="size-3" strokeWidth={1.75} aria-hidden="true" />
        </Button>
      {/if}
    </div>
  {/each}
</div>

