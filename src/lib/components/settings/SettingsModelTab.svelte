<script lang="ts">
  import { AlertTriangle, Search } from "@lucide/svelte";
  import ModelCard from "$lib/components/settings/ModelCard.svelte";
  import ModelStorageSelector from "$lib/components/settings/ModelStorageSelector.svelte";
  import * as m from "$lib/paraglide/messages";
  import type {
    ModelDownloadProgressEvent,
    ModelFeature,
    ModelInfo,
  } from "$lib/types/ipc";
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
    changingFolder?: boolean;
    importingModel?: boolean;
    storageStatusMessage?: string | null;
    storageErrorMessage?: string | null;
    error?: string | null;
    getProgress: (modelId: string) => ModelDownloadProgressEvent | undefined;
    getModelError: (modelId: string) => string | null;
    isPaused: (modelId: string) => boolean;
    isBusy: (modelId: string) => boolean;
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
    changingFolder = false,
    importingModel = false,
    storageStatusMessage = null,
    storageErrorMessage = null,
    error = null,
    getProgress,
    getModelError,
    isPaused,
    isBusy,
    onChangeFolder,
    onImportModel,
    onDownload,
    onPause,
    onCancel,
    onDelete,
    onRevealLocation,
    onSetDefault,
  }: Props = $props();

  let selectedCategory = $state<ModelFilterCategory>("all");
  let searchQuery = $state("");

  const totalInstalledBytes = $derived(calculateInstalledBytes(models));
  const filteredModels = $derived(
    filterModels(models, selectedCategory, searchQuery),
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
        {#each filteredModels as model (model.id)}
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
    {/if}
  </div>
</section>
