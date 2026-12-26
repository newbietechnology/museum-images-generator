<script lang="ts">
  import {
    AlertCircle,
    ArrowRight,
    CheckCircle2,
    FolderOpen,
    Image as ImageIcon,
    Trash2,
    TriangleAlert,
    X,
  } from "@lucide/svelte";
  import RemoveBgOptionsPanel from "$lib/components/remove-bg/RemoveBgOptionsPanel.svelte";
  import { Button } from "$lib/components/ui/button";
  import BatchQueueList from "$lib/components/workspace/BatchQueueList.svelte";
  import BatchThumbnailGrid from "$lib/components/workspace/BatchThumbnailGrid.svelte";
  import BeforeAfterSlider from "$lib/components/workspace/BeforeAfterSlider.svelte";
  import ModelRequiredBanner from "$lib/components/workspace/ModelRequiredBanner.svelte";
  import OptionsSidebar from "$lib/components/workspace/OptionsSidebar.svelte";
  import ToolLoadingStep from "$lib/components/workspace/ToolLoadingStep.svelte";
  import ToolProcessLayout from "$lib/components/workspace/ToolProcessLayout.svelte";
  import ToolResultStep from "$lib/components/workspace/ToolResultStep.svelte";
  import ToolUploadStep from "$lib/components/workspace/ToolUploadStep.svelte";
  import { useRemoveBgWorkspace } from "$lib/hooks/useRemoveBgWorkspace.svelte";
  import * as m from "$lib/paraglide/messages";
  import {
    REMOVE_BG_SUPPORTED_EXTENSIONS,
    REMOVE_BG_SUPPORTED_FORMAT_LABELS,
    type RemoveBgBackgroundModeKind,
    type RemoveBgOptions,
  } from "$lib/types/removeBg";
  import { DEFAULT_APP_SETTINGS } from "$lib/types/settings";
  import type { WorkspaceSelectedFiles } from "$lib/types/workspace";
  import { formatBytes, getBasename } from "$lib/utils/files";

  const workspace = useRemoveBgWorkspace();

  const processLabel = $derived(
    workspace.isBatchMode
      ? m.tools_remove_bg_action_run()
      : m.tools_remove_bg_action_run_single(),
  );

  const isControlsDisabled = $derived(
    workspace.step === "upload" || workspace.isRunning,
  );

  const activeItemBeforeSrc = $derived(workspace.selectedBeforeSrc);

  const activeItemAfterSrc = $derived(workspace.selectedAfterSrc);

  const showCheckerboardByDefault = $derived(
    workspace.options.background.mode === "transparent",
  );

  const saveActionLabel = $derived.by(() => {
    if (workspace.isSaving) {
      return m.tools_remove_bg_saving_label();
    }
    return workspace.isBatchMode
      ? m.tools_remove_bg_action_save_batch()
      : m.tools_remove_bg_action_save_single();
  });

  const saveFeedbackText = $derived.by(() => {
    const result = workspace.saveResult;
    if (!result) {
      return null;
    }
    if (result.failures.length > 0) {
      return m.tools_remove_bg_save_partial_warning({
        saved: result.saved_count,
        destination: result.destination,
        failed: result.failures.length,
      });
    }
    if (result.saved_count > 1) {
      return m.tools_remove_bg_save_success_batch({
        count: result.saved_count,
        destination: result.destination,
      });
    }
    return m.tools_remove_bg_save_success_single({
      destination: result.destination,
    });
  });

  const activeBeforeMeta = $derived(
    workspace.selectedItem?.originalSizeBytes
      ? formatBytes(workspace.selectedItem.originalSizeBytes)
      : undefined,
  );

  const activeAfterMeta = $derived(
    workspace.selectedItem?.outputSizeBytes
      ? formatBytes(workspace.selectedItem.outputSizeBytes)
      : undefined,
  );

  const activeFooterMeta = $derived.by(() => {
    const item = workspace.selectedItem;
    if (!item) {
      return undefined;
    }
    const parts: string[] = [getBasename(item.inputPath)];
    if (item.width && item.height) {
      parts.push(`${item.width}×${item.height}`);
    }
    return parts.join(" · ");
  });
</script>

<svelte:head>
  <title>{m.tools_remove_bg_page_title()} — {m.common_head_title()}</title>
</svelte:head>

{#snippet configureSidebar()}
  <OptionsSidebar
    outputConfig={DEFAULT_APP_SETTINGS.output}
    onOutputConfigChange={() => {}}
    showOutputSettings={false}
    disabled={isControlsDisabled}
  >
    <RemoveBgOptionsPanel
      options={workspace.options}
      models={workspace.featureModels}
      resolvedModelId={workspace.resolvedModelId}
      isBatchMode={workspace.isBatchMode}
      disabled={isControlsDisabled}
      onOptionsChange={(patch: Partial<RemoveBgOptions>) =>
        workspace.updateOptions(patch)}
      onBackgroundModeChange={(mode: RemoveBgBackgroundModeKind) =>
        workspace.setBackgroundMode(mode)}
      onSolidColorChange={(hex: string) => workspace.setSolidColorHex(hex)}
      onPickCustomImage={() => workspace.pickCustomBackgroundImage()}
    />

    {#snippet footer()}
      <Button
        type="button"
        variant="default"
        disabled={!workspace.canRun}
        onclick={() => void workspace.startRemoveBg()}
        class="w-full justify-center gap-2"
      >
        <span>{processLabel}</span>
        <ArrowRight class="size-4" strokeWidth={1.75} aria-hidden="true" />
      </Button>
    {/snippet}
  </OptionsSidebar>
{/snippet}

{#snippet configureBatchStrip()}
  <BatchThumbnailGrid
    items={workspace.items}
    selectedId={workspace.selectedItemId}
    disabled={workspace.isRunning}
    onSelectItem={(id: string) => workspace.selectItem(id)}
    onRemoveItem={(id: string) => workspace.removeItem(id)}
    onAddMore={() => void workspace.pickMoreFiles()}
  />
{/snippet}

<ToolProcessLayout
  title={m.tools_remove_bg_page_title()}
  batchCount={workspace.isBatchMode ? workspace.items.length : undefined}
  onBack={workspace.step === "result"
    ? () => workspace.backToConfigure()
    : undefined}
  batchStrip={workspace.step === "configure" ? configureBatchStrip : undefined}
  sidebar={workspace.step === "configure" ? configureSidebar : undefined}
>
  {#snippet banner()}
    <div class="flex flex-col gap-2">
      <ModelRequiredBanner
        feature="remove_bg"
        requiredModelId={workspace.requiredModelId}
      />

      {#if workspace.activeError}
        <div
          role="alert"
          data-testid="remove-bg-error-banner"
          class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-destructive/30 bg-destructive-subtle px-3.5 py-2.5 text-xs text-destructive-subtle-foreground"
        >
          <div class="flex min-w-0 items-center gap-2">
            <AlertCircle
              class="size-4 shrink-0"
              strokeWidth={1.75}
              aria-hidden="true"
            />
            <div class="flex min-w-0 flex-col">
              <span class="font-semibold">{workspace.activeError.message}</span>
              <span class="opacity-85">
                {m.common_state_error_code_label({
                  code: workspace.activeError.code,
                })}
              </span>
            </div>
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={!workspace.canRun}
              onclick={() => void workspace.startRemoveBg()}
            >
              {m.common_action_retry()}
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onclick={() => workspace.dismissError()}
            >
              {m.common_action_close()}
            </Button>
          </div>
        </div>
      {:else if workspace.skippedUploadCount > 0}
        <div
          role="status"
          class="rounded-lg border border-warning/30 bg-warning-subtle px-3.5 py-2 text-xs font-medium text-warning-subtle-foreground"
        >
          {m.common_dropzone_skipped_warning({
            count: workspace.skippedUploadCount,
          })}
        </div>
      {/if}
    </div>
  {/snippet}

  {#if workspace.step === "upload"}
    <ToolUploadStep
      accept={REMOVE_BG_SUPPORTED_EXTENSIONS}
      formatsLabel={REMOVE_BG_SUPPORTED_FORMAT_LABELS}
      multiple={true}
      allowFolder={true}
      onFilesSelected={(selected: WorkspaceSelectedFiles) =>
        void workspace.addFiles(selected)}
      onFolderSelected={(folderPath: string) => workspace.addFolder(folderPath)}
    />
  {:else if workspace.step === "loading" && workspace.activeJob}
    <ToolLoadingStep
      job={workspace.activeJob}
      cancelling={workspace.cancelling}
      onCancel={() => void workspace.cancelRemoveBg()}
    />
  {:else if workspace.step === "result" && workspace.resultSummary && workspace.batchResult}
    <ToolResultStep
      summary={workspace.resultSummary}
      isWarning={workspace.hasCpuFallbackWarning ||
        workspace.batchResult.failed_count > 0}
      onSave={() => void workspace.saveRemovedImages()}
      saveLabel={saveActionLabel}
      isSaving={workspace.isSaving}
      canSave={workspace.canSave}
      onProcessAnother={() => workspace.clearAll()}
    >
      <div
        data-testid="remove-bg-result-content"
        class="flex h-full w-full flex-col gap-3 overflow-y-auto"
      >
        {#if saveFeedbackText && workspace.saveResult}
          <div
            role="status"
            data-testid="remove-bg-save-feedback"
            class={workspace.saveResult.failures.length > 0
              ? "flex items-center justify-between gap-3 rounded-lg border border-warning/30 bg-warning-subtle px-3.5 py-2.5 text-xs font-medium text-warning-subtle-foreground"
              : "flex items-center justify-between gap-3 rounded-lg border border-success/30 bg-success-subtle px-3.5 py-2.5 text-xs font-medium text-success-subtle-foreground"}
          >
            <div class="flex min-w-0 items-center gap-2">
              {#if workspace.saveResult.failures.length > 0}
                <TriangleAlert
                  class="size-4 shrink-0"
                  strokeWidth={1.75}
                  aria-hidden="true"
                />
              {:else}
                <CheckCircle2
                  class="size-4 shrink-0"
                  strokeWidth={1.75}
                  aria-hidden="true"
                />
              {/if}
              <span class="truncate">{saveFeedbackText}</span>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              aria-label={m.common_action_close()}
              onclick={() => workspace.dismissSaveResult()}
            >
              <X class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
            </Button>
          </div>
        {/if}

        {#if workspace.selectedItem && activeItemBeforeSrc && activeItemAfterSrc}
          <div class="min-h-72 flex-1">
            <BeforeAfterSlider
              beforeSrc={activeItemBeforeSrc}
              afterSrc={activeItemAfterSrc}
              beforeMeta={activeBeforeMeta}
              afterMeta={activeAfterMeta}
              footerMeta={activeFooterMeta}
              checkerboard={showCheckerboardByDefault}
            />
          </div>
        {/if}

        {#if workspace.isBatchMode}
          <BatchQueueList
            items={workspace.items}
            selectedId={workspace.selectedItemId}
            onSelectItem={(id: string) => workspace.selectItem(id)}
            onRemoveItem={(id: string) => workspace.removeItem(id)}
          />
        {/if}
      </div>
    </ToolResultStep>
  {:else}
    <!-- Configure step -->
    <div class="flex h-full w-full flex-col gap-4 overflow-y-auto p-5">
      {#if workspace.isBatchMode}
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="text-xs font-medium text-muted-foreground tabular-nums">
            {m.common_batch_count({ count: workspace.items.length })}
            {#if workspace.totalOriginalBytes > 0}
              · {formatBytes(workspace.totalOriginalBytes)}
            {/if}
          </span>
          <div class="flex items-center gap-1.5">
            <Button
              type="button"
              variant="outline"
              size="sm"
              onclick={() => void workspace.pickMoreFolder()}
            >
              <FolderOpen
                class="size-3.5"
                strokeWidth={1.75}
                aria-hidden="true"
              />
              <span>{m.tools_convert_add_folder_action()}</span>
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onclick={() => workspace.clearAll()}
            >
              <Trash2 class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
              <span>{m.tools_compress_clear_queue_action()}</span>
            </Button>
          </div>
        </div>

        <BatchQueueList
          items={workspace.items}
          selectedId={workspace.selectedItemId}
          onSelectItem={(id: string) => workspace.selectItem(id)}
          onRemoveItem={(id: string) => workspace.removeItem(id)}
        />
      {:else if workspace.selectedItem}
        <div
          class="flex h-full w-full flex-col items-center justify-center gap-3 rounded-lg border border-border bg-card/40 p-4"
        >
          {#if activeItemBeforeSrc}
            <img
              src={activeItemBeforeSrc}
              alt={getBasename(workspace.selectedItem.inputPath)}
              class="max-h-full max-w-full rounded object-contain"
            />
          {:else}
            <ImageIcon
              class="size-12 text-muted-foreground"
              strokeWidth={1.5}
              aria-hidden="true"
            />
          {/if}

          <div
            class="flex flex-wrap items-center justify-center gap-2 text-xs text-muted-foreground tabular-nums"
          >
            <span class="font-medium text-foreground">
              {getBasename(workspace.selectedItem.inputPath)}
            </span>
            {#if workspace.selectedItem.width && workspace.selectedItem.height}
              <span>
                {workspace.selectedItem.width}×{workspace.selectedItem.height}
              </span>
            {/if}
            {#if workspace.selectedItem.originalSizeBytes}
              <span>{formatBytes(workspace.selectedItem.originalSizeBytes)}</span>
            {/if}
          </div>
        </div>
      {/if}
    </div>
  {/if}
</ToolProcessLayout>
