<script lang="ts">
  import AlertCircleIcon from "@lucide/svelte/icons/alert-circle";
  import CheckCircle2Icon from "@lucide/svelte/icons/check-circle-2";
  import DownloadIcon from "@lucide/svelte/icons/download";
  import FolderDownIcon from "@lucide/svelte/icons/folder-down";
  import FolderOpenIcon from "@lucide/svelte/icons/folder-open";
  import InfoIcon from "@lucide/svelte/icons/info";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import PencilIcon from "@lucide/svelte/icons/pencil";
  import RotateCcwIcon from "@lucide/svelte/icons/rotate-ccw";
  import TriangleAlertIcon from "@lucide/svelte/icons/triangle-alert";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import * as m from "$lib/paraglide/messages";
  import type { IpcError, SaveImagesResult } from "$lib/types/ipc";
  import type { ThumbnailResultItem } from "$lib/types/thumbnail";
  import { formatBytes } from "$lib/utils/files";
  import { evaluateExportSizeStatus } from "$lib/utils/thumbnail";
  import { cn } from "$lib/utils.js";

  interface Props {
    results: readonly ThumbnailResultItem[];
    usedVlmFallback?: boolean;
    savingItemId?: string | null;
    isSavingAll?: boolean;
    lastSaveResult?: SaveImagesResult | null;
    saveError?: IpcError | null;
    onSave: (item: ThumbnailResultItem) => void | Promise<unknown>;
    onSaveAll: () => void | Promise<unknown>;
    onEdit: (itemId: string) => void;
    onStartOver: () => void;
    onRevealPath?: (path: string) => void | Promise<unknown>;
    class?: string;
  }

  let {
    results,
    usedVlmFallback = false,
    savingItemId = null,
    isSavingAll = false,
    lastSaveResult = null,
    saveError = null,
    onSave,
    onSaveAll,
    onEdit,
    onStartOver,
    onRevealPath,
    class: className,
  }: Props = $props();

  const isBusySaving = $derived(savingItemId !== null || isSavingAll);

  const saveSuccessMessage = $derived.by<string | null>(() => {
    if (!lastSaveResult || lastSaveResult.saved_count <= 0) {
      return null;
    }
    if (lastSaveResult.saved_count > 1) {
      return m.tools_thumbnail_save_all_success({
        count: lastSaveResult.saved_count,
        destination: lastSaveResult.destination,
      });
    }
    return m.tools_thumbnail_save_success({
      destination: lastSaveResult.destination,
    });
  });

  const revealTarget = $derived(
    lastSaveResult?.saved_paths[0] ?? lastSaveResult?.destination ?? null,
  );
</script>

<section
  aria-label={m.tools_thumbnail_results_title({ count: results.length })}
  class={cn("mx-auto flex w-full max-w-6xl flex-col gap-5 px-4 py-6 sm:px-6", className)}
>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-col gap-1">
      <h2 class="text-lg font-semibold text-foreground">
        {m.tools_thumbnail_results_title({ count: results.length })}
      </h2>
    </div>

    <div class="flex flex-wrap items-center gap-2">
      <Button
        type="button"
        variant="default"
        size="lg"
        disabled={results.length === 0 || isBusySaving}
        onclick={onSaveAll}
      >
        {#if isSavingAll}
          <LoaderCircleIcon
            class="animate-spin"
            data-icon="inline-start"
            aria-hidden="true"
          />
          <span>{m.tools_thumbnail_saving_label()}</span>
        {:else}
          <FolderDownIcon data-icon="inline-start" aria-hidden="true" />
          <span>{m.tools_thumbnail_save_all_action()}</span>
        {/if}
      </Button>

      <Button
        type="button"
        variant="outline"
        size="lg"
        disabled={isBusySaving}
        onclick={onStartOver}
      >
        <RotateCcwIcon data-icon="inline-start" aria-hidden="true" />
        <span>{m.tools_thumbnail_start_over_action()}</span>
      </Button>
    </div>
  </div>

  {#if usedVlmFallback}
    <div
      role="note"
      data-testid="thumbnail-result-vlm-fallback"
      class="flex items-start gap-2.5 rounded-lg border border-info/30 bg-info-subtle px-3.5 py-2.5 text-xs text-info-subtle-foreground"
    >
      <InfoIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
      <span>{m.tools_thumbnail_vlm_fallback_hint()}</span>
    </div>
  {/if}

  {#if saveSuccessMessage}
    <div
      role="status"
      data-testid="thumbnail-save-success"
      class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-success/30 bg-success-subtle px-3.5 py-2.5 text-xs text-success-subtle-foreground"
    >
      <span class="flex min-w-0 items-center gap-2">
        <CheckCircle2Icon class="size-4 shrink-0" aria-hidden="true" />
        <span class="truncate">{saveSuccessMessage}</span>
      </span>
      {#if revealTarget && onRevealPath}
        <Button
          type="button"
          variant="ghost"
          size="xs"
          onclick={() => onRevealPath(revealTarget)}
        >
          <FolderOpenIcon data-icon="inline-start" aria-hidden="true" />
          <span>{m.common_action_reveal_explorer()}</span>
        </Button>
      {/if}
    </div>
  {/if}

  {#if saveError}
    <div
      role="alert"
      data-testid="thumbnail-save-error"
      class="flex items-start gap-2.5 rounded-lg border border-destructive/30 bg-destructive-subtle px-3.5 py-2.5 text-xs text-destructive-subtle-foreground"
    >
      <AlertCircleIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
      <div class="flex min-w-0 flex-1 flex-col gap-0.5">
        <span class="font-semibold">{saveError.message}</span>
        <span class="opacity-90">{saveError.recovery}</span>
      </div>
    </div>
  {/if}

  <div
    data-testid="thumbnail-results-grid"
    class="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3"
  >
    {#each results as item (item.id)}
      {@const sizeEval = evaluateExportSizeStatus(item.size_bytes)}
      {@const isSavingThis = savingItemId === item.id}

      <Card.Root data-testid="thumbnail-result-card" class="overflow-hidden pt-0">
        <div class="relative aspect-video w-full overflow-hidden bg-viewport">
          <img
            src={item.preview_src}
            alt={item.title}
            class="size-full object-cover"
          />

          <div
            class="absolute top-2 right-2 flex items-center gap-1.5 rounded-full bg-background/90 px-2.5 py-0.5 text-[11px] font-medium text-foreground shadow-xs backdrop-blur-xs tabular-nums"
          >
            <span>{item.width}×{item.height}</span>
            {#if item.size_bytes > 0}
              <span>·</span>
              <span
                class={cn(
                  sizeEval.status === "over_limit" && "font-semibold text-destructive",
                  sizeEval.status === "near_limit" && "font-semibold text-warning",
                )}
              >
                {formatBytes(item.size_bytes)}
              </span>
            {/if}
          </div>
        </div>

        <Card.Header class="pb-2">
          <Card.Title class="line-clamp-2 text-sm font-semibold">
            {item.title}
          </Card.Title>
          {#if sizeEval.status === "over_limit"}
            <Card.Description class="flex items-center gap-1 text-xs text-destructive">
              <TriangleAlertIcon class="size-3.5 shrink-0" aria-hidden="true" />
              <span>{m.tools_thumbnail_export_over_limit_hint()}</span>
            </Card.Description>
          {/if}
        </Card.Header>

        <Card.Footer class="flex items-center justify-between gap-2">
          <Button
            type="button"
            variant="default"
            size="sm"
            disabled={isBusySaving}
            onclick={() => onSave(item)}
            class="flex-1"
          >
            {#if isSavingThis}
              <LoaderCircleIcon
                class="animate-spin"
                data-icon="inline-start"
                aria-hidden="true"
              />
              <span>{m.tools_thumbnail_saving_label()}</span>
            {:else}
              <DownloadIcon data-icon="inline-start" aria-hidden="true" />
              <span>{m.tools_thumbnail_save_action()}</span>
            {/if}
          </Button>

          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={isBusySaving}
            onclick={() => onEdit(item.id)}
            class="flex-1"
          >
            <PencilIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.tools_thumbnail_edit_action()}</span>
          </Button>
        </Card.Footer>
      </Card.Root>
    {/each}
  </div>
</section>
