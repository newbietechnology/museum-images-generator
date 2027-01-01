<script lang="ts">
  import { AlertTriangle, CheckCircle2, FileUp } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Dialog from "$lib/components/ui/dialog";
  import * as Select from "$lib/components/ui/select";
  import * as m from "$lib/paraglide/messages";
  import type { ModelFeature } from "$lib/types/ipc";
  import { formatBytes } from "$lib/utils/files";
  import {
    MODEL_FEATURE_ORDER,
    getExpectedImportExtension,
  } from "$lib/utils/models";

  interface Props {
    storageDir: string | null;
    totalBytes: number;
    changingFolder?: boolean;
    importingModel?: boolean;
    statusMessage?: string | null;
    errorMessage?: string | null;
    onChangeFolder: () => void;
    onImportModel: (feature: ModelFeature) => Promise<boolean> | void;
  }

  let {
    storageDir,
    totalBytes,
    changingFolder = false,
    importingModel = false,
    statusMessage = null,
    errorMessage = null,
    onChangeFolder,
    onImportModel,
  }: Props = $props();

  let importDialogOpen = $state(false);
  let selectedFeature = $state<ModelFeature>("remove_bg");

  function featureLabel(feature: ModelFeature): string {
    switch (feature) {
      case "remove_bg":
        return m.settings_model_feature_remove_bg();
      case "upscale":
        return m.settings_model_feature_upscale();
      case "erase_object":
        return m.settings_model_feature_erase_object();
      case "yt_face_scoring":
        return m.settings_model_feature_yt_face_scoring();
      case "yt_context_vlm":
        return m.settings_model_feature_yt_context_vlm();
      case "yt_transcript":
        return m.settings_model_feature_yt_transcript();
      case "yt_generative":
        return m.settings_model_feature_yt_generative();
    }
  }

  function featureOptionLabel(feature: ModelFeature): string {
    return `${featureLabel(feature)} (.${getExpectedImportExtension(feature)})`;
  }

  const expectedExt = $derived(getExpectedImportExtension(selectedFeature));
  const selectedFeatureLabel = $derived(featureOptionLabel(selectedFeature));

  function handleFeatureChange(next: string): void {
    if ((MODEL_FEATURE_ORDER as readonly string[]).includes(next)) {
      selectedFeature = next as ModelFeature;
    }
  }

  async function handleConfirmImport(): Promise<void> {
    const imported = await onImportModel(selectedFeature);
    if (imported !== false) {
      importDialogOpen = false;
    }
  }
</script>

<section
  class="flex flex-col gap-4 rounded-xl border border-border bg-card px-5.5 py-5"
  aria-label={m.settings_model_storage_label()}
>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex min-w-0 flex-1 flex-col gap-0.5">
      <div class="flex flex-wrap items-center gap-2">
        <h2 class="text-base font-semibold text-foreground">
          {m.settings_model_storage_label()}
        </h2>
        <span
          class="inline-flex items-center rounded-full bg-info-subtle px-2 py-0.5 text-[11px] font-semibold text-info-subtle-foreground"
        >
          {m.settings_model_storage_badge_canonical()}
        </span>
      </div>
      <p class="text-[13px] leading-relaxed text-muted-foreground">
        {m.settings_model_storage_description()}
      </p>
    </div>

    <div class="flex shrink-0 flex-wrap items-center gap-2">
      <Button
        type="button"
        variant="outline"
        size="sm"
        disabled={importingModel || changingFolder}
        onclick={() => {
          importDialogOpen = true;
        }}
        class="h-9 rounded-md px-3.5 text-[13px] font-medium"
      >
        {importingModel
          ? m.settings_model_import_busy()
          : m.settings_model_import_action()}
      </Button>

      <Button
        type="button"
        size="sm"
        disabled={changingFolder || importingModel}
        onclick={onChangeFolder}
        class="h-9 rounded-md px-3.5 text-[13px] font-semibold"
      >
        {changingFolder
          ? m.settings_model_storage_migrating()
          : m.settings_model_storage_change_action()}
      </Button>
    </div>
  </div>

  <div
    class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-muted px-3.5 py-3"
  >
    <span class="break-all text-[13px] font-medium text-foreground">
      {storageDir ?? m.settings_model_storage_default_path()}
    </span>
    <span class="shrink-0 text-xs font-medium text-muted-foreground">
      {m.settings_model_storage_used({ size: formatBytes(totalBytes) })}
    </span>
  </div>

  {#if statusMessage}
    <div
      role="status"
      class="flex items-start gap-2 rounded-lg border border-success/30 bg-success-subtle px-3 py-2 text-xs font-medium text-success-subtle-foreground"
    >
      <CheckCircle2 class="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
      <span>{statusMessage}</span>
    </div>
  {/if}

  {#if errorMessage}
    <div
      role="alert"
      class="flex items-start gap-2 rounded-lg border border-destructive/30 bg-destructive-subtle px-3 py-2 text-xs font-medium text-destructive-subtle-foreground"
    >
      <AlertTriangle class="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
      <span>{errorMessage}</span>
    </div>
  {/if}
</section>

<Dialog.Root bind:open={importDialogOpen}>
  <Dialog.Content class="sm:max-w-md">
    <Dialog.Header>
      <Dialog.Title>{m.settings_model_import_dialog_title()}</Dialog.Title>
      <Dialog.Description>
        {m.settings_model_import_dialog_description()}
      </Dialog.Description>
    </Dialog.Header>

    <div class="flex flex-col gap-2 py-2">
      <label
        for="settings-import-model-feature"
        class="text-sm font-medium text-foreground"
      >
        {m.settings_model_import_feature_label()}
      </label>
      <Select.Root
        type="single"
        value={selectedFeature}
        onValueChange={handleFeatureChange}
      >
        <Select.Trigger
          id="settings-import-model-feature"
          aria-label={m.settings_model_import_feature_label()}
          class="h-10 w-full rounded-lg border border-border bg-card px-3.5 text-sm font-medium text-foreground"
        >
          <span>{selectedFeatureLabel}</span>
        </Select.Trigger>
        <Select.Content>
          {#each MODEL_FEATURE_ORDER as feature (feature)}
            {@const label = featureOptionLabel(feature)}
            <Select.Item value={feature} {label}>
              {label}
            </Select.Item>
          {/each}
        </Select.Content>
      </Select.Root>
      <p class="text-xs text-muted-foreground">
        {m.settings_model_import_format_hint({ ext: expectedExt })}
      </p>
    </div>

    <Dialog.Footer>
      <Button
        type="button"
        variant="outline"
        onclick={() => {
          importDialogOpen = false;
        }}
      >
        {m.common_action_cancel()}
      </Button>
      <Button
        type="button"
        disabled={importingModel}
        onclick={handleConfirmImport}
        class="gap-2"
      >
        <FileUp class="size-4" aria-hidden="true" />
        <span>
          {importingModel
            ? m.settings_model_import_busy()
            : m.settings_model_import_pick_format_action({ ext: expectedExt })}
        </span>
      </Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
