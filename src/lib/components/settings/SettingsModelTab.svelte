<script lang="ts">
  import {
    AlertTriangle,
    ChevronLeft,
    ChevronRight,
    Search,
  } from "@lucide/svelte";
  import ModelCard from "$lib/components/settings/ModelCard.svelte";
  import ModelStorageSelector from "$lib/components/settings/ModelStorageSelector.svelte";
  import * as Pagination from "$lib/components/ui/pagination";
  import * as m from "$lib/paraglide/messages";
  import type {
    ModelDownloadProgressEvent,
    ModelFeature,
    ModelInfo,
  } from "$lib/types/ipc";
  import {
    MODEL_QUALITY_TIERS,
    type ModelQualityTier,
  } from "$lib/types/settings";
  import { cn } from "$lib/utils.js";
  import {
    MODEL_FILTER_CATEGORIES,
    calculateInstalledBytes,
    filterModels,
    type ModelFilterCategory,
  } from "$lib/utils/models";

  interface Props {
    storageDir: string | null;
    models: ModelInfo[];
    modelQualityTier: ModelQualityTier;
    changingFolder?: boolean;
    importingModel?: boolean;
    storageStatusMessage?: string | null;
    storageErrorMessage?: string | null;
    error?: string | null;
    getProgress: (modelId: string) => ModelDownloadProgressEvent | undefined;
    getModelError: (modelId: string) => string | null;
    isPaused: (modelId: string) => boolean;
    isBusy: (modelId: string) => boolean;
    onModelQualityTierChange: (tier: ModelQualityTier) => void;
    onChangeFolder: () => void;
    onImportModel: (feature: ModelFeature) => Promise<boolean> | void;
    onDownload: (modelId: string) => void;
    onPause: (modelId: string) => void;
    onCancel: (modelId: string) => void;
    onDelete: (modelId: string) => void;
    onRevealLocation: (installedPath: string) => void;
    onSetDefault: (feature: ModelFeature, modelId: string) => void;
  }

  let {
    storageDir,
    models,
    modelQualityTier,
    changingFolder = false,
    importingModel = false,
    storageStatusMessage = null,
    storageErrorMessage = null,
    error = null,
    getProgress,
    getModelError,
    isPaused,
    isBusy,
    onModelQualityTierChange,
    onChangeFolder,
    onImportModel,
    onDownload,
    onPause,
    onCancel,
    onDelete,
    onRevealLocation,
    onSetDefault,
  }: Props = $props();

  const MODELS_PER_PAGE = 5;

  let selectedCategory = $state<ModelFilterCategory>("all");
  let searchQuery = $state("");
  let currentPage = $state(1);

  const totalInstalledBytes = $derived(calculateInstalledBytes(models));
  const filteredModels = $derived(
    filterModels(models, selectedCategory, searchQuery),
  );
  const totalPages = $derived(
    Math.max(1, Math.ceil(filteredModels.length / MODELS_PER_PAGE)),
  );
  const safePage = $derived(Math.min(Math.max(1, currentPage), totalPages));
  const pageStartIndex = $derived((safePage - 1) * MODELS_PER_PAGE);
  const paginatedModels = $derived(
    filteredModels.slice(pageStartIndex, pageStartIndex + MODELS_PER_PAGE),
  );
  const rangeStart = $derived(
    filteredModels.length === 0 ? 0 : pageStartIndex + 1,
  );
  const rangeEnd = $derived(
    Math.min(pageStartIndex + MODELS_PER_PAGE, filteredModels.length),
  );

  function categoryLabel(category: ModelFilterCategory): string {
    switch (category) {
      case "all":
        return m.settings_model_filter_all({ count: String(models.length) });
      case "remove_bg":
        return m.settings_model_filter_remove_bg();
      case "upscale":
        return m.settings_model_filter_upscale();
      case "erase_object":
        return m.settings_model_filter_erase_object();
      case "thumbnail":
        return m.settings_model_filter_thumbnail();
    }
  }

  function tierLabel(tier: ModelQualityTier): string {
    switch (tier) {
      case "eco":
        return m.settings_model_tier_eco();
      case "balanced":
        return m.settings_model_tier_balanced();
      case "ultra":
        return m.settings_model_tier_ultra();
    }
  }

  function tierDescription(tier: ModelQualityTier): string {
    switch (tier) {
      case "eco":
        return m.settings_model_tier_eco_description();
      case "balanced":
        return m.settings_model_tier_balanced_description();
      case "ultra":
        return m.settings_model_tier_ultra_description();
    }
  }
</script>

<section class="flex flex-col gap-6" aria-label={m.settings_tab_model()}>
  <ModelStorageSelector
    {storageDir}
    totalBytes={totalInstalledBytes}
    {changingFolder}
    {importingModel}
    statusMessage={storageStatusMessage}
    errorMessage={storageErrorMessage}
    {onChangeFolder}
    {onImportModel}
  />

  <div class="flex flex-col gap-2.5">
    <h2 class="text-base font-semibold text-foreground">
      {m.settings_hardware_performance_title()}
    </h2>

    <div
      class="flex flex-col gap-3.5 rounded-xl border border-border bg-card px-5 py-4.5"
    >
      <div class="flex flex-col gap-0.5">
        <span class="text-sm font-semibold text-foreground">
          {m.settings_model_tier_label()}
        </span>
        <span class="text-xs text-muted-foreground">
          {m.settings_model_tier_description()}
        </span>
      </div>

      <div
        role="radiogroup"
        aria-label={m.settings_model_tier_label()}
        class="flex flex-col gap-2.5"
      >
        {#each MODEL_QUALITY_TIERS as tier (tier)}
          {@const selected = modelQualityTier === tier}
          <button
            type="button"
            role="radio"
            aria-checked={selected}
            onclick={() => {
              if (!selected) {
                onModelQualityTierChange(tier);
              }
            }}
            class={cn(
              "flex w-full cursor-pointer items-start gap-3 rounded-lg border px-3.5 py-3 text-left transition-colors outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50",
              selected
                ? "border-info bg-info-subtle"
                : "border-border bg-background hover:border-foreground/30",
            )}
          >
            <span
              class={cn(
                "mt-0.5 flex size-4.5 shrink-0 items-center justify-center rounded-full border-2",
                selected
                  ? "border-info bg-info"
                  : "border-border bg-background",
              )}
              aria-hidden="true"
            >
              {#if selected}
                <span class="size-1.5 rounded-full bg-background"></span>
              {/if}
            </span>

            <span class="flex flex-1 flex-col gap-0.5">
              <span class="flex flex-wrap items-center gap-2">
                <span
                  class={cn(
                    "text-sm text-foreground",
                    selected ? "font-semibold" : "font-medium",
                  )}
                >
                  {tierLabel(tier)}
                </span>
                {#if tier === "balanced"}
                  <span
                    class="rounded-full bg-info px-2 py-px text-[11px] font-semibold text-primary-foreground"
                  >
                    {m.settings_hardware_ep_recommended_badge()}
                  </span>
                {/if}
              </span>
              <span
                class={cn(
                  "text-xs",
                  selected
                    ? "text-info-subtle-foreground"
                    : "text-muted-foreground",
                )}
              >
                {tierDescription(tier)}
              </span>
            </span>
          </button>
        {/each}
      </div>
    </div>
  </div>

  <div class="flex flex-col gap-3.5">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div class="flex flex-col gap-0.5">
        <h2 class="text-base font-semibold text-foreground">
          {m.settings_model_catalog_title()}
        </h2>
        <p class="text-[13px] leading-4.5 text-muted-foreground">
          {m.settings_model_catalog_description()}
        </p>
      </div>

      <div class="relative w-full sm:w-60">
        <Search
          class="pointer-events-none absolute top-1/2 left-3 size-3.5 -translate-y-1/2 text-muted-foreground"
          aria-hidden="true"
        />
        <input
          type="search"
          bind:value={searchQuery}
          oninput={() => {
            currentPage = 1;
          }}
          placeholder={m.settings_model_search_placeholder()}
          aria-label={m.settings_model_search_aria()}
          class="h-9 w-full rounded-md border border-input bg-background py-1.5 pr-3 pl-8.5 text-[13px] text-foreground placeholder:text-muted-foreground outline-none transition-colors focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
        />
      </div>
    </div>

    <div
      role="group"
      aria-label={m.settings_model_catalog_title()}
      class="flex flex-wrap items-center gap-2"
    >
      {#each MODEL_FILTER_CATEGORIES as category (category)}
        {@const active = selectedCategory === category}
        <button
          type="button"
          aria-pressed={active}
          onclick={() => {
            selectedCategory = category;
            currentPage = 1;
          }}
          class={cn(
            "cursor-pointer rounded-full px-3.5 py-1.5 text-xs transition-colors outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50",
            active
              ? "bg-primary font-semibold text-primary-foreground"
              : "border border-border bg-card font-medium text-muted-foreground hover:border-foreground/30 hover:text-foreground",
          )}
        >
          {categoryLabel(category)}
        </button>
      {/each}
    </div>

    {#if error}
      <div
        role="alert"
        class="flex items-start gap-2 rounded-xl border border-destructive/30 bg-destructive-subtle px-4 py-3 text-sm font-medium text-destructive-subtle-foreground"
      >
        <AlertTriangle class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
        <span>{error}</span>
      </div>
    {/if}

    {#if models.length === 0}
      <div
        class="rounded-xl border border-dashed border-border bg-card px-6 py-10 text-center text-sm text-muted-foreground"
      >
        {m.settings_model_empty_catalog()}
      </div>
    {:else if filteredModels.length === 0}
      <div
        class="rounded-xl border border-dashed border-border bg-card px-6 py-10 text-center text-sm text-muted-foreground"
      >
        {m.settings_model_no_matches()}
      </div>
    {:else}
      <div class="flex flex-col gap-3.5">
        {#each paginatedModels as model (model.id)}
          <ModelCard
            {model}
            progress={getProgress(model.id)}
            isPaused={isPaused(model.id)}
            isBusy={isBusy(model.id)}
            errorMessage={getModelError(model.id)}
            {onDownload}
            {onPause}
            {onCancel}
            {onDelete}
            {onRevealLocation}
            {onSetDefault}
          />
        {/each}
      </div>

      {#if totalPages > 1}
        <div
          class="flex flex-wrap items-center justify-between gap-3 border-t border-border pt-3.5"
        >
          <p class="text-xs font-medium text-muted-foreground tabular-nums">
            {m.settings_model_pagination_summary({
              start: String(rangeStart),
              end: String(rangeEnd),
              total: String(filteredModels.length),
            })}
          </p>

          <Pagination.Root
            count={filteredModels.length}
            perPage={MODELS_PER_PAGE}
            page={safePage}
            onPageChange={(nextPage: number) => {
              currentPage = nextPage;
            }}
            aria-label={m.settings_model_pagination_aria()}
            class="mx-0 w-auto justify-end"
          >
            {#snippet children({ pages, currentPage: activePage })}
              <Pagination.Content>
                <Pagination.Item>
                  <Pagination.PrevButton
                    aria-label={m.settings_model_pagination_prev_aria()}
                  >
                    <ChevronLeft
                      data-icon="inline-start"
                      class="cn-rtl-flip"
                      aria-hidden="true"
                    />
                    <span class="hidden sm:inline">
                      {m.settings_model_pagination_prev()}
                    </span>
                  </Pagination.PrevButton>
                </Pagination.Item>

                {#each pages as page (page.key)}
                  {#if page.type === "ellipsis"}
                    <Pagination.Item>
                      <Pagination.Ellipsis />
                    </Pagination.Item>
                  {:else}
                    <Pagination.Item>
                      <Pagination.Link
                        {page}
                        isActive={activePage === page.value}
                      >
                        {page.value}
                      </Pagination.Link>
                    </Pagination.Item>
                  {/if}
                {/each}

                <Pagination.Item>
                  <Pagination.NextButton
                    aria-label={m.settings_model_pagination_next_aria()}
                  >
                    <span class="hidden sm:inline">
                      {m.settings_model_pagination_next()}
                    </span>
                    <ChevronRight
                      data-icon="inline-end"
                      class="cn-rtl-flip"
                      aria-hidden="true"
                    />
                  </Pagination.NextButton>
                </Pagination.Item>
              </Pagination.Content>
            {/snippet}
          </Pagination.Root>
        </div>
      {/if}
    {/if}
  </div>
</section>
