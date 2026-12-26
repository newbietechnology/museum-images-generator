<script lang="ts">
  import { Layers, Trash2 } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import * as Select from "$lib/components/ui/select";
  import * as m from "$lib/paraglide/messages";
  import { MAX_CONCURRENT_JOBS, MIN_CONCURRENT_JOBS } from "$lib/types/settings";

  interface Props {
    maxConcurrentJobs: number;
    clearingCache?: boolean;
    cacheFeedback?: string | null;
    cacheError?: string | null;
    onMaxConcurrentJobsChange: (count: number) => void;
    onClearCache: () => void;
  }

  let {
    maxConcurrentJobs,
    clearingCache = false,
    cacheFeedback = null,
    cacheError = null,
    onMaxConcurrentJobsChange,
    onClearCache,
  }: Props = $props();

  const concurrencyOptions = Array.from(
    { length: MAX_CONCURRENT_JOBS - MIN_CONCURRENT_JOBS + 1 },
    (_, index) => MIN_CONCURRENT_JOBS + index,
  );

  const selectedConcurrencyLabel = $derived(
    m.settings_general_concurrency_option({ count: String(maxConcurrentJobs) }),
  );

  function handleConcurrencyChange(next: string): void {
    const parsed = Number.parseInt(next, 10);
    if (
      !Number.isNaN(parsed) &&
      parsed >= MIN_CONCURRENT_JOBS &&
      parsed <= MAX_CONCURRENT_JOBS &&
      parsed !== maxConcurrentJobs
    ) {
      onMaxConcurrentJobsChange(parsed);
    }
  }
</script>

<section class="flex flex-col gap-5" aria-label={m.settings_tab_runtime()}>
  <Card.Root>
    <Card.Header>
      <Card.Title>
        <label for="settings-concurrency-select">
          {m.settings_general_concurrency_label()}
        </label>
      </Card.Title>
      <Card.Description>
        {m.settings_general_concurrency_description()}
      </Card.Description>
    </Card.Header>
    <Card.Content>
      <Select.Root
        type="single"
        value={String(maxConcurrentJobs)}
        onValueChange={handleConcurrencyChange}
      >
        <Select.Trigger
          id="settings-concurrency-select"
          aria-label={m.settings_general_concurrency_label()}
          class="h-11 w-full rounded-xl border border-border bg-card px-4 text-sm font-medium text-foreground hover:bg-accent/40"
        >
          <span class="flex items-center gap-2.5 truncate">
            <Layers
              class="size-4 shrink-0 text-muted-foreground"
              aria-hidden="true"
            />
            <span>{selectedConcurrencyLabel}</span>
          </span>
        </Select.Trigger>
        <Select.Content>
          {#each concurrencyOptions as count (count)}
            {@const label = m.settings_general_concurrency_option({
              count: String(count),
            })}
            <Select.Item value={String(count)} {label}>
              {label}
            </Select.Item>
          {/each}
        </Select.Content>
      </Select.Root>
    </Card.Content>
  </Card.Root>

  <Card.Root>
    <Card.Header>
      <Card.Title>{m.settings_general_cache_title()}</Card.Title>
      <Card.Description>
        {m.settings_general_cache_description()}
      </Card.Description>
    </Card.Header>
    <Card.Content class="flex flex-col gap-3">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <Button
          type="button"
          variant="outline"
          disabled={clearingCache}
          onclick={onClearCache}
          class="gap-2"
        >
          <Trash2 class="size-4" aria-hidden="true" />
          <span>
            {clearingCache
              ? m.settings_general_clear_cache_busy()
              : m.settings_general_clear_cache_action()}
          </span>
        </Button>
      </div>

      {#if cacheFeedback}
        <p
          role="status"
          class="rounded-lg border border-success/30 bg-success-subtle px-3 py-2 text-xs font-medium text-success-subtle-foreground"
        >
          {cacheFeedback}
        </p>
      {/if}

      {#if cacheError}
        <p
          role="alert"
          class="rounded-lg border border-destructive/30 bg-destructive-subtle px-3 py-2 text-xs font-medium text-destructive-subtle-foreground"
        >
          {cacheError}
        </p>
      {/if}
    </Card.Content>
  </Card.Root>
</section>
