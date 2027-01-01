<script lang="ts">
  import AlertCircleIcon from "@lucide/svelte/icons/alert-circle";
  import CheckIcon from "@lucide/svelte/icons/check";
  import CopyIcon from "@lucide/svelte/icons/copy";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";
  import TypeIcon from "@lucide/svelte/icons/type";
  import { Button } from "$lib/components/ui/button";
  import * as Dialog from "$lib/components/ui/dialog";
  import * as m from "$lib/paraglide/messages";
  import type { IpcError } from "$lib/types/ipc";

  interface Props {
    open: boolean;
    titles: readonly string[];
    loading: boolean;
    error: IpcError | null;
    hasSession: boolean;
    copiedIndex: number | null;
    onRegenerate: () => void;
    onCopy: (index: number) => void;
    onApplyHeadline: (title: string) => void;
  }

  let {
    open = $bindable(false),
    titles,
    loading,
    error,
    hasSession,
    copiedIndex,
    onRegenerate,
    onCopy,
    onApplyHeadline,
  }: Props = $props();
</script>

<Dialog.Root bind:open>
  <Dialog.Content class="max-w-lg">
    <Dialog.Header>
      <Dialog.Title>{m.tools_thumbnail_titles_dialog_title()}</Dialog.Title>
      <Dialog.Description>
        {m.tools_thumbnail_titles_dialog_description()}
      </Dialog.Description>
    </Dialog.Header>

    <div class="flex flex-col gap-3 py-2">
      {#if !hasSession}
        <p class="rounded-lg border border-border bg-muted/50 px-3 py-2.5 text-xs text-muted-foreground">
          {m.tools_thumbnail_titles_no_session_hint()}
        </p>
      {:else if loading}
        <div
          role="status"
          data-testid="thumbnail-titles-loading"
          class="flex items-center justify-center gap-2 py-8 text-sm text-muted-foreground"
        >
          <LoaderCircleIcon class="size-4 animate-spin" aria-hidden="true" />
          <span>{m.tools_thumbnail_titles_loading()}</span>
        </div>
      {:else if error}
        <div
          role="alert"
          class="flex items-start gap-2 rounded-lg border border-destructive/30 bg-destructive-subtle px-3 py-2.5 text-xs text-destructive-subtle-foreground"
        >
          <AlertCircleIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
          <div class="flex flex-col gap-0.5">
            <span class="font-semibold">{error.message}</span>
            <span class="opacity-90">{error.recovery}</span>
          </div>
        </div>
      {:else if titles.length === 0}
        <p class="py-4 text-center text-xs text-muted-foreground">
          {m.tools_thumbnail_titles_empty()}
        </p>
      {:else}
        <ul class="flex flex-col gap-2" data-testid="thumbnail-titles-list">
          {#each titles as title, idx (idx)}
            <li
              class="flex flex-col gap-2 rounded-lg border border-border bg-card p-3"
            >
              <p class="text-sm font-medium text-foreground">{title}</p>
              <div class="flex flex-wrap items-center gap-2">
                <Button
                  type="button"
                  variant="outline"
                  size="xs"
                  onclick={() => onCopy(idx)}
                >
                  {#if copiedIndex === idx}
                    <CheckIcon data-icon="inline-start" aria-hidden="true" />
                    <span>{m.tools_thumbnail_titles_copied_label()}</span>
                  {:else}
                    <CopyIcon data-icon="inline-start" aria-hidden="true" />
                    <span>{m.tools_thumbnail_titles_copy_action()}</span>
                  {/if}
                </Button>

                <Button
                  type="button"
                  variant="secondary"
                  size="xs"
                  onclick={() => onApplyHeadline(title)}
                >
                  <TypeIcon data-icon="inline-start" aria-hidden="true" />
                  <span>{m.tools_thumbnail_titles_apply_headline_action()}</span>
                </Button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </div>

    <Dialog.Footer>
      {#if hasSession}
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={loading}
          onclick={onRegenerate}
        >
          <RefreshCwIcon data-icon="inline-start" aria-hidden="true" />
          <span>{m.tools_thumbnail_titles_regenerate_action()}</span>
        </Button>
      {/if}

      <Dialog.Close>
        {#snippet child({ props })}
          <Button type="button" variant="default" size="sm" {...props}>
            {m.common_action_close()}
          </Button>
        {/snippet}
      </Dialog.Close>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
