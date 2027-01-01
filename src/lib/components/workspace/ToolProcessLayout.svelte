<script lang="ts">
  import type { Snippet } from "svelte";
  import { resolve } from "$app/paths";
  import { ArrowLeft, Settings, SlidersHorizontal } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Sheet from "$lib/components/ui/sheet";
  import * as m from "$lib/paraglide/messages";
  import { cn } from "$lib/utils.js";

  interface Props {
    title: string;
    modeBadge?: string;
    batchCount?: number;
    backLabel?: string;
    onBack?: () => void;
    banner?: Snippet;
    children: Snippet;
    batchStrip?: Snippet;
    toolbar?: Snippet;
    sidebar?: Snippet;
    class?: string;
  }

  let {
    title,
    modeBadge,
    batchCount,
    backLabel,
    onBack,
    banner,
    children,
    batchStrip,
    toolbar,
    sidebar,
    class: className,
  }: Props = $props();

  let optionsSheetOpen = $state(false);
</script>

<div
  class={cn(
    "flex h-screen w-full flex-col overflow-hidden bg-background text-foreground",
    className,
  )}
>
  <header
    class="flex h-workspace-header shrink-0 items-center justify-between gap-3 border-b border-border bg-background px-4"
  >
    <div class="flex min-w-0 items-center gap-3">
      {#if onBack}
        <Button type="button" variant="secondary" size="sm" onclick={onBack}>
          <ArrowLeft class="size-4" strokeWidth={1.75} aria-hidden="true" />
          <span>{backLabel ?? m.common_nav_back_home()}</span>
        </Button>
      {:else}
        <Button href={resolve("/")} variant="secondary" size="sm">
          <ArrowLeft class="size-4" strokeWidth={1.75} aria-hidden="true" />
          <span>{m.common_nav_back_home()}</span>
        </Button>
      {/if}

      <h1 class="truncate text-sm font-semibold text-foreground sm:text-base">
        {title}
      </h1>

      {#if modeBadge}
        <span
          class="hidden shrink-0 rounded-full border border-border bg-muted px-2.5 py-0.5 text-xs font-medium text-muted-foreground sm:inline-flex"
        >
          {modeBadge}
        </span>
      {/if}
    </div>

    <div class="flex shrink-0 items-center gap-2">
      {#if batchCount !== undefined && batchCount > 0}
        <span
          class="inline-flex items-center rounded-full border border-border bg-secondary px-2.5 py-0.5 text-xs font-medium text-secondary-foreground tabular-nums"
        >
          {m.common_batch_count({ count: batchCount })}
        </span>
      {/if}

      {#if sidebar}
        <Sheet.Root bind:open={optionsSheetOpen}>
          <Sheet.Trigger>
            {#snippet child({ props })}
              <Button
                variant="outline"
                size="sm"
                class="lg:hidden"
                {...props}
              >
                <SlidersHorizontal
                  class="size-4"
                  strokeWidth={1.75}
                  aria-hidden="true"
                />
                <span>{m.common_action_options()}</span>
              </Button>
            {/snippet}
          </Sheet.Trigger>
          <Sheet.Content
            side="right"
            class="w-workspace-sidebar max-w-[90vw] p-0"
          >
            <Sheet.Title class="sr-only">
              {m.common_action_options()}
            </Sheet.Title>
            {@render sidebar()}
          </Sheet.Content>
        </Sheet.Root>
      {/if}

      <Button
        href={resolve("/settings")}
        variant="outline"
        size="icon-sm"
        aria-label={m.settings_page_title()}
        title={m.settings_page_title()}
      >
        <Settings class="size-4" strokeWidth={1.75} aria-hidden="true" />
      </Button>
    </div>
  </header>

  <div class="flex min-h-0 min-w-0 flex-1 overflow-hidden">
    <section
      class="flex min-h-0 min-w-0 flex-1 flex-col bg-viewport text-viewport-foreground"
    >
      {#if banner}
        <div class="shrink-0 px-4 pt-3">
          {@render banner()}
        </div>
      {/if}

      <div class="relative min-h-0 flex-1 overflow-hidden">
        {@render children()}
      </div>

      {#if batchStrip}
        <div
          class="flex h-workspace-strip shrink-0 items-center gap-2 overflow-x-auto border-t border-border bg-card px-3 text-card-foreground"
        >
          {@render batchStrip()}
        </div>
      {/if}

      {#if toolbar}
        <div
          class="flex h-workspace-toolbar shrink-0 items-center justify-between gap-3 border-t border-border bg-card px-4 text-card-foreground"
        >
          {@render toolbar()}
        </div>
      {/if}
    </section>

    {#if sidebar}
      <aside
        class="hidden min-h-0 w-workspace-sidebar shrink-0 flex-col border-l border-border bg-sidebar text-sidebar-foreground lg:flex"
      >
        {@render sidebar()}
      </aside>
    {/if}
  </div>
</div>
