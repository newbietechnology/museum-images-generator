<script lang="ts">
  import { AlertTriangle, Layers, RefreshCw, Search, Trash2 } from "@lucide/svelte";
  import RuntimeCard from "$lib/components/settings/RuntimeCard.svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import * as Select from "$lib/components/ui/select";
  import * as m from "$lib/paraglide/messages";
  import type {
    RuntimeChannel,
    RuntimeDownloadProgressEvent,
    RuntimePackInfo,
  } from "$lib/types/ipc";
  import {
    MAX_CONCURRENT_JOBS,
    MIN_CONCURRENT_JOBS,
    RUNTIME_CHANNELS,
  } from "$lib/types/settings";
  import { cn } from "$lib/utils.js";
  import {
    RUNTIME_BACKEND_FILTERS,
    filterRuntimes,
    formatRuntimeVersion,
    getSelectableRuntimes,
    type RuntimeBackendFilter,
  } from "$lib/utils/runtimes";

  interface Props {
    runtimes: RuntimePackInfo[];
    activeGgufRuntimeId?: string | null;
    activeSdRuntimeId?: string | null;
    runtimeAutoUpdate: boolean;
    runtimeUpdateChannel: RuntimeChannel;
    checkingUpdates?: boolean;
    lastUpdateCheckCount?: number | null;
    runtimeError?: string | null;
    getProgress: (runtimeId: string) => RuntimeDownloadProgressEvent | undefined;
    getRuntimeError: (runtimeId: string) => string | null;
    isBusy: (runtimeId: string) => boolean;
    onActiveRuntimeChange: (runtimeId: string) => void;
    onActiveSdRuntimeChange?: (runtimeId: string) => void;
    onRuntimeAutoUpdateChange: (enabled: boolean) => void;
    onRuntimeChannelChange: (channel: RuntimeChannel) => void;
    onCheckUpdates: () => void;
    onInstallRuntime: (runtimeId: string) => void;
    onSetActiveRuntimeCard: (pack: RuntimePackInfo) => void;
    maxConcurrentJobs: number;
    clearingCache?: boolean;
    cacheFeedback?: string | null;
    cacheError?: string | null;
    onMaxConcurrentJobsChange: (count: number) => void;
    onClearCache: () => void;
  }

  let {
    runtimes,
    activeGgufRuntimeId = null,
    activeSdRuntimeId = null,
    runtimeAutoUpdate,
    runtimeUpdateChannel,
    checkingUpdates = false,
    lastUpdateCheckCount = null,
    runtimeError = null,
    getProgress,
    getRuntimeError,
    isBusy,
    onActiveRuntimeChange,
    onActiveSdRuntimeChange,
    onRuntimeAutoUpdateChange,
    onRuntimeChannelChange,
    onCheckUpdates,
    onInstallRuntime,
    onSetActiveRuntimeCard,
    maxConcurrentJobs,
    clearingCache = false,
    cacheFeedback = null,
    cacheError = null,
    onMaxConcurrentJobsChange,
    onClearCache,
  }: Props = $props();

  let searchQuery = $state("");
  let compatibleOnly = $state(false);
  let backendType = $state<RuntimeBackendFilter>("all");

  const selectableGgufRuntimes = $derived(
    getSelectableRuntimes(runtimes, "gguf"),
  );

  const selectedGgufRuntime = $derived.by(() => {
    const byId = activeGgufRuntimeId
      ? selectableGgufRuntimes.find((pack) => pack.id === activeGgufRuntimeId)
      : undefined;
    return (
      byId ??
      selectableGgufRuntimes.find((pack) => pack.is_active) ??
      null
    );
  });

  const selectedGgufLabel = $derived.by(() => {
    if (!selectedGgufRuntime) {
      return m.settings_runtime_active_none();
    }
    const ver = formatRuntimeVersion(
      selectedGgufRuntime.installed_version ?? selectedGgufRuntime.version,
    );
    return ver ? `${selectedGgufRuntime.name} · ${ver}` : selectedGgufRuntime.name;
  });

  const selectableSdRuntimes = $derived(
    getSelectableRuntimes(runtimes, "stable_diffusion"),
  );

  const selectedSdRuntime = $derived.by(() => {
    const byId = activeSdRuntimeId
      ? selectableSdRuntimes.find((pack) => pack.id === activeSdRuntimeId)
      : undefined;
    return (
      byId ??
      selectableSdRuntimes.find((pack) => pack.is_active) ??
      null
    );
  });

  const selectedSdLabel = $derived.by(() => {
    if (!selectedSdRuntime) {
      return m.settings_runtime_active_none();
    }
    const ver = formatRuntimeVersion(
      selectedSdRuntime.installed_version ?? selectedSdRuntime.version,
    );
    return ver ? `${selectedSdRuntime.name} · ${ver}` : selectedSdRuntime.name;
  });

  const filteredRuntimes = $derived(
    filterRuntimes(runtimes, {
      searchQuery,
      compatibleOnly,
      backendType,
    }),
  );

  const concurrencyOptions = Array.from(
    { length: MAX_CONCURRENT_JOBS - MIN_CONCURRENT_JOBS + 1 },
    (_, index) => MIN_CONCURRENT_JOBS + index,
  );

  const selectedConcurrencyLabel = $derived(
    m.settings_general_concurrency_option({ count: String(maxConcurrentJobs) }),
  );

  function backendFilterLabel(filter: RuntimeBackendFilter): string {
    switch (filter) {
      case "all":
        return m.settings_runtime_filter_all();
      case "cpu":
        return "CPU";
      case "rocm":
        return "ROCm";
      case "vulkan":
        return "Vulkan";
      case "cuda":
        return "CUDA";
    }
  }

  function channelLabel(channel: RuntimeChannel): string {
    return channel === "beta"
      ? m.settings_runtime_channel_beta()
      : m.settings_runtime_channel_stable();
  }

  function handleActiveRuntimeSelect(next: string): void {
    if (next && next !== selectedGgufRuntime?.id) {
      onActiveRuntimeChange(next);
    }
  }

  function handleActiveSdRuntimeSelect(next: string): void {
    if (next && next !== selectedSdRuntime?.id) {
      onActiveSdRuntimeChange?.(next);
    }
  }

  function handleBackendFilterChange(next: string): void {
    if (
      next === "all" ||
      next === "cpu" ||
      next === "rocm" ||
      next === "vulkan" ||
      next === "cuda"
    ) {
      backendType = next;
    }
  }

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

<section class="flex flex-col gap-6" aria-label={m.settings_tab_runtime()}>
  <div
    class="flex flex-col gap-4 rounded-xl border border-border bg-card px-5.5 py-5"
  >
    <div class="flex flex-col gap-0.5">
      <h2 class="text-base font-semibold text-foreground">
        {m.settings_runtime_selections_title()}
      </h2>
      <p class="text-[13px] leading-4.5 text-muted-foreground">
        {m.settings_runtime_selections_description()}
      </p>
    </div>

    <div
      class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-muted px-3.5 py-3"
    >
      <div class="flex items-center gap-2.5">
        <span
          class="rounded-sm bg-info-subtle px-2 py-0.5 text-[11px] font-bold text-info-subtle-foreground"
        >
          GGUF
        </span>
        <label
          for="settings-active-runtime-select"
          class="text-sm font-medium text-foreground"
        >
          {m.settings_runtime_active_label()}
        </label>
      </div>

      <Select.Root
        type="single"
        value={selectedGgufRuntime?.id ?? ""}
        disabled={selectableGgufRuntimes.length === 0}
        onValueChange={handleActiveRuntimeSelect}
      >
        <Select.Trigger
          id="settings-active-runtime-select"
          aria-label={m.settings_runtime_active_label()}
          class="h-9.5 w-full rounded-md border border-input bg-background px-3 text-[13px] font-medium text-foreground sm:w-80"
        >
          <span class="truncate">{selectedGgufLabel}</span>
        </Select.Trigger>
        <Select.Content>
          {#each selectableGgufRuntimes as pack (pack.id)}
            {@const ver = formatRuntimeVersion(
              pack.installed_version ?? pack.version,
            )}
            {@const label = ver ? `${pack.name} · ${ver}` : pack.name}
            <Select.Item value={pack.id} {label}>
              {label}
            </Select.Item>
          {/each}
        </Select.Content>
      </Select.Root>
    </div>

    <div
      class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-muted px-3.5 py-3"
    >
      <div class="flex items-center gap-2.5">
        <span
          class="rounded-sm bg-info-subtle px-2 py-0.5 text-[11px] font-bold text-info-subtle-foreground"
        >
          SD
        </span>
        <label
          for="settings-active-sd-runtime-select"
          class="text-sm font-medium text-foreground"
        >
          {m.settings_runtime_active_label()}
        </label>
      </div>

      <Select.Root
        type="single"
        value={selectedSdRuntime?.id ?? ""}
        disabled={selectableSdRuntimes.length === 0}
        onValueChange={handleActiveSdRuntimeSelect}
      >
        <Select.Trigger
          id="settings-active-sd-runtime-select"
          aria-label={`SD ${m.settings_runtime_active_label()}`}
          class="h-9.5 w-full rounded-md border border-input bg-background px-3 text-[13px] font-medium text-foreground sm:w-80"
        >
          <span class="truncate">{selectedSdLabel}</span>
        </Select.Trigger>
        <Select.Content>
          {#each selectableSdRuntimes as pack (pack.id)}
            {@const ver = formatRuntimeVersion(
              pack.installed_version ?? pack.version,
            )}
            {@const label = ver ? `${pack.name} · ${ver}` : pack.name}
            <Select.Item value={pack.id} {label}>
              {label}
            </Select.Item>
          {/each}
        </Select.Content>
      </Select.Root>
    </div>

    <div class="flex flex-wrap items-center justify-between gap-3 pt-1">
      <div class="flex flex-col gap-0.5">
        <span class="text-sm font-medium text-foreground">
          {m.settings_runtime_autoupdate_label()}
        </span>
        <span class="text-xs text-muted-foreground">
          {m.settings_runtime_autoupdate_description()}
        </span>
      </div>

      <button
        type="button"
        role="switch"
        aria-checked={runtimeAutoUpdate}
        aria-label={m.settings_runtime_autoupdate_label()}
        onclick={() => onRuntimeAutoUpdateChange(!runtimeAutoUpdate)}
        class={cn(
          "flex h-5.5 w-10 shrink-0 cursor-pointer items-center rounded-full p-0.5 transition-colors outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
          runtimeAutoUpdate
            ? "justify-end bg-info"
            : "justify-start bg-muted border border-border",
        )}
      >
        <span
          class={cn(
            "size-4.5 rounded-full transition-colors",
            runtimeAutoUpdate ? "bg-background" : "bg-muted-foreground",
          )}
        ></span>
      </button>
    </div>

    <div
      class="flex flex-wrap items-center justify-between gap-3 border-t border-border pt-3.5"
    >
      <div class="flex flex-col gap-0.5">
        <span class="text-sm font-medium text-foreground">
          {m.settings_runtime_channel_label()}
        </span>
        <span class="text-xs text-muted-foreground">
          {m.settings_runtime_channel_description()}
        </span>
      </div>

      <div class="flex flex-wrap items-center gap-2.5">
        <div
          role="radiogroup"
          aria-label={m.settings_runtime_channel_label()}
          class="flex items-center rounded-md border border-border bg-muted p-0.75"
        >
          {#each RUNTIME_CHANNELS as channel (channel)}
            {@const selected = runtimeUpdateChannel === channel}
            <button
              type="button"
              role="radio"
              aria-checked={selected}
              onclick={() => {
                if (!selected) {
                  onRuntimeChannelChange(channel);
                }
              }}
              class={cn(
                "cursor-pointer rounded-sm px-3 py-1.25 text-xs transition-colors outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
                selected
                  ? "bg-background font-semibold text-foreground"
                  : "font-medium text-muted-foreground hover:text-foreground",
              )}
            >
              {channelLabel(channel)}
            </button>
          {/each}
        </div>

        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={checkingUpdates}
          onclick={onCheckUpdates}
          class="gap-1.5"
        >
          <RefreshCw
            class={cn("size-3.5", checkingUpdates && "animate-spin")}
            aria-hidden="true"
          />
          <span>
            {checkingUpdates
              ? m.settings_runtime_checking_updates()
              : m.settings_runtime_check_updates_action()}
          </span>
        </Button>
      </div>
    </div>

    {#if lastUpdateCheckCount !== null}
      <p
        role="status"
        class="rounded-lg border border-info/30 bg-info-subtle px-3 py-2 text-xs font-medium text-info-subtle-foreground"
      >
        {lastUpdateCheckCount > 0
          ? m.settings_runtime_updates_found({
              count: String(lastUpdateCheckCount),
            })
          : m.settings_runtime_updates_none()}
      </p>
    {/if}
  </div>

  <div class="flex flex-col gap-3.5">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div class="flex flex-col gap-0.5">
        <h2 class="text-base font-semibold text-foreground">
          {m.settings_runtime_engines_title()}
        </h2>
        <p class="text-[13px] leading-4.5 text-muted-foreground">
          {m.settings_runtime_engines_description()}
        </p>
      </div>

      <div class="flex flex-wrap items-center gap-2.5">
        <div class="relative w-full sm:w-55">
          <Search
            class="pointer-events-none absolute top-1/2 left-3 size-3.5 -translate-y-1/2 text-muted-foreground"
            aria-hidden="true"
          />
          <input
            type="search"
            bind:value={searchQuery}
            placeholder={m.settings_runtime_search_placeholder()}
            aria-label={m.settings_runtime_search_aria()}
            class="h-9 w-full rounded-md border border-input bg-background py-1.5 pr-3 pl-8.5 text-[13px] text-foreground placeholder:text-muted-foreground outline-none transition-colors focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
          />
        </div>

        <button
          type="button"
          role="switch"
          aria-checked={compatibleOnly}
          onclick={() => {
            compatibleOnly = !compatibleOnly;
          }}
          class="flex h-9 cursor-pointer items-center gap-2 rounded-md border border-border bg-card px-3 text-xs font-medium text-foreground transition-colors hover:bg-accent/40 outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          <span>{m.settings_runtime_filter_compatible()}</span>
          <span
            class={cn(
              "flex h-4 w-7.5 shrink-0 items-center rounded-full p-0.5 transition-colors",
              compatibleOnly
                ? "justify-end bg-info"
                : "justify-start bg-muted",
            )}
            aria-hidden="true"
          >
            <span
              class={cn(
                "size-3 rounded-full",
                compatibleOnly ? "bg-background" : "bg-muted-foreground",
              )}
            ></span>
          </span>
        </button>

        <Select.Root
          type="single"
          value={backendType}
          onValueChange={handleBackendFilterChange}
        >
          <Select.Trigger
            aria-label={m.settings_runtime_filter_type_aria()}
            class="h-9 w-32 rounded-md border border-border bg-card px-3 text-xs font-medium text-foreground"
          >
            <span class="truncate">{backendFilterLabel(backendType)}</span>
          </Select.Trigger>
          <Select.Content>
            {#each RUNTIME_BACKEND_FILTERS as filter (filter)}
              {@const label = backendFilterLabel(filter)}
              <Select.Item value={filter} {label}>
                {label}
              </Select.Item>
            {/each}
          </Select.Content>
        </Select.Root>
      </div>
    </div>

    {#if runtimeError}
      <div
        role="alert"
        class="flex items-start gap-2 rounded-xl border border-destructive/30 bg-destructive-subtle px-4 py-3 text-sm font-medium text-destructive-subtle-foreground"
      >
        <AlertTriangle class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
        <span>{runtimeError}</span>
      </div>
    {/if}

    {#if runtimes.length === 0}
      <div
        class="rounded-xl border border-dashed border-border bg-card px-6 py-10 text-center text-sm text-muted-foreground"
      >
        {m.settings_runtime_empty_catalog()}
      </div>
    {:else if filteredRuntimes.length === 0}
      <div
        class="rounded-xl border border-dashed border-border bg-card px-6 py-10 text-center text-sm text-muted-foreground"
      >
        {m.settings_runtime_no_matches()}
      </div>
    {:else}
      <div class="flex flex-col gap-3">
        {#each filteredRuntimes as pack (pack.id)}
          <RuntimeCard
            {pack}
            progress={getProgress(pack.id)}
            isBusy={isBusy(pack.id)}
            errorMessage={getRuntimeError(pack.id)}
            onInstall={onInstallRuntime}
            onSetActive={onSetActiveRuntimeCard}
          />
        {/each}
      </div>
    {/if}
  </div>

  <div class="flex flex-col gap-5">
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
  </div>
</section>
