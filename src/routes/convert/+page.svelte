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
  import ConvertOptionsPanel from "$lib/components/convert/ConvertOptionsPanel.svelte";
  import { Button } from "$lib/components/ui/button";
  import BatchQueueList from "$lib/components/workspace/BatchQueueList.svelte";
  import BatchThumbnailGrid from "$lib/components/workspace/BatchThumbnailGrid.svelte";
  import OptionsSidebar from "$lib/components/workspace/OptionsSidebar.svelte";
  import ToolLoadingStep from "$lib/components/workspace/ToolLoadingStep.svelte";
  import ToolProcessLayout from "$lib/components/workspace/ToolProcessLayout.svelte";
  import ToolResultStep from "$lib/components/workspace/ToolResultStep.svelte";
  import ToolUploadStep from "$lib/components/workspace/ToolUploadStep.svelte";
  import { useConvertWorkspace } from "$lib/hooks/useConvertWorkspace.svelte";
  import { toAssetSrc } from "$lib/ipc";
  import * as m from "$lib/paraglide/messages";
  import type { ConvertOptions } from "$lib/types/convert";
  import { DEFAULT_APP_SETTINGS } from "$lib/types/settings";
  import type { WorkspaceSelectedFiles } from "$lib/types/workspace";
  import {
    convertFormatSupportsAlpha,
    formatConvertFormatLabel,
  } from "$lib/utils/convert";
  import { formatBytes, getBasename } from "$lib/utils/files";

  const workspace = useConvertWorkspace();

  let resultPreviewFailedForPath = $state<string | null>(null);

  const processLabel = $derived(
    workspace.isBatchMode
      ? m.tools_convert_action_run()
      : m.tools_convert_action_run_single(),
  );

  const isControlsDisabled = $derived(
    workspace.step === "upload" || workspace.isRunning,
  );

  const activeItemBeforeSrc = $derived(
    workspace.selectedItem?.previewSrc ||
      toAssetSrc(workspace.selectedItem?.inputPath),
  );

  const activeResultOutputPath = $derived(
    workspace.selectedItem?.outputPath ?? null,
  );

  const activeItemAfterSrc = $derived.by(() => {
    if (
      activeResultOutputPath &&
      resultPreviewFailedForPath !== activeResultOutputPath
    ) {
      return toAssetSrc(activeResultOutputPath);
    }
    return activeItemBeforeSrc;
  });

  const activeResultTargetFormat = $derived(
    workspace.selectedResultItem?.target_format ?? workspace.options.format,
  );

  const activeResultHasAlphaBackdrop = $derived(
    convertFormatSupportsAlpha(activeResultTargetFormat),
  );

  const targetFormatBadgeLabel = $derived(
    formatConvertFormatLabel(workspace.options.format),
  );

  const saveActionLabel = $derived.by(() => {
    if (workspace.isSaving) {
      return m.tools_convert_saving_label();
    }
    return workspace.isBatchMode
      ? m.tools_convert_action_save_batch()
      : m.tools_convert_action_save_single();
  });

  const saveFeedbackText = $derived.by(() => {
    const result = workspace.saveResult;
    if (!result) {
      return null;
    }
    if (result.failures.length > 0) {
      return m.tools_convert_save_partial_warning({
        saved: result.saved_count,
        destination: result.destination,
        failed: result.failures.length,
      });
    }
    if (result.saved_count > 1) {
      return m.tools_convert_save_success_batch({
        count: result.saved_count,
        destination: result.destination,
      });
    }
    return m.tools_convert_save_success_single({
      destination: result.destination,
    });
  });
</script>

<svelte:head>
  <title>{m.tools_convert_page_title()} — {m.common_head_title()}</title>
</svelte:head>

<ToolProcessLayout
  title={m.tools_convert_page_title()}
  batchCount={workspace.isBatchMode ? workspace.items.length : undefined}
>
  {#snippet banner()}
    {#if workspace.activeError}
      <div
        role="alert"
        data-testid="convert-error-banner"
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
            onclick={() => void workspace.startConvert()}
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
    {:else if saveFeedbackText && workspace.saveResult}
      <div
        role="status"
        aria-live="polite"
        data-testid="convert-save-feedback"
        class={workspace.saveResult.failures.length > 0
          ? "flex items-center justify-between gap-3 rounded-lg border border-warning/30 bg-warning-subtle px-3.5 py-2 text-xs font-medium text-warning-subtle-foreground"
          : "flex items-center justify-between gap-3 rounded-lg border border-success/25 bg-success-subtle px-3.5 py-2 text-xs font-medium text-success-subtle-foreground"}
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
  {/snippet}

  {#if workspace.step === "upload"}
    <ToolUploadStep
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
      onCancel={() => void workspace.cancelConvert()}
    />
  {:else if workspace.step === "result" && workspace.resultSummary && workspace.batchResult}
    <ToolResultStep
      summary={workspace.resultSummary}
      checkerboard={activeResultHasAlphaBackdrop && !workspace.isBatchMode}
      isWarning={workspace.hasConversionWarning}
      saveLabel={saveActionLabel}
      isSaving={workspace.isSaving}
      canSave={workspace.canSave}
      onSave={() => void workspace.saveConvertedImages()}
      onProcessAnother={() => workspace.clearAll()}
    >
      {#if workspace.isBatchMode}
        <div class="flex h-full w-full flex-col gap-3 overflow-y-auto">
          <BatchQueueList
            items={workspace.items}
            selectedId={workspace.selectedItemId}
            onSelectItem={(id: string) => workspace.selectItem(id)}
          />
        </div>
      {:else if workspace.selectedItem}
        <div
          data-testid="convert-single-result"
          class="flex h-full w-full flex-col items-center justify-center gap-3 rounded-lg border border-border bg-card/60 p-4"
        >
          {#if activeItemAfterSrc}
            <img
              src={activeItemAfterSrc}
              alt={getBasename(
                workspace.selectedItem.outputPath ??
                  workspace.selectedItem.inputPath,
              )}
              onerror={() => {
                if (activeResultOutputPath) {
                  resultPreviewFailedForPath = activeResultOutputPath;
                }
              }}
              class="max-h-full min-h-0 flex-1 rounded object-contain"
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
              {getBasename(
                workspace.selectedItem.outputPath ??
                  workspace.selectedItem.inputPath,
              )}
            </span>

            {#if workspace.selectedResultItem}
              <span
                data-testid="convert-result-format-badge"
                class="rounded bg-muted px-2 py-0.5 text-[11px] font-semibold text-foreground uppercase"
              >
                {formatConvertFormatLabel(
                  workspace.selectedResultItem.source_format,
                )}
                →
                {formatConvertFormatLabel(
                  workspace.selectedResultItem.target_format,
                )}
              </span>

              {#if workspace.selectedResultItem.ico_sizes && workspace.selectedResultItem.ico_sizes.length > 0}
                <span
                  data-testid="convert-result-ico-sizes"
                  class="rounded bg-info-subtle px-2 py-0.5 text-[11px] font-medium text-info-subtle-foreground"
                >
                  {workspace.selectedResultItem.ico_sizes.join(", ")} px
                </span>
              {/if}
            {/if}

            {#if workspace.selectedItem.width && workspace.selectedItem.height}
              <span>
                {workspace.selectedItem.width}×{workspace.selectedItem.height}
              </span>
            {/if}

            {#if workspace.selectedItem.originalSizeBytes !== null && workspace.selectedItem.originalSizeBytes !== undefined && workspace.selectedItem.outputSizeBytes !== null && workspace.selectedItem.outputSizeBytes !== undefined}
              <span>
                {formatBytes(workspace.selectedItem.originalSizeBytes)} →
                {formatBytes(workspace.selectedItem.outputSizeBytes)}
              </span>
            {/if}

            {#if workspace.selectedItem.warningText}
              <span
                class="inline-flex items-center gap-1 text-warning-subtle-foreground"
              >
                <TriangleAlert
                  class="size-3.5 shrink-0"
                  strokeWidth={1.75}
                  aria-hidden="true"
                />
                <span>{workspace.selectedItem.warningText}</span>
              </span>
            {/if}
          </div>
        </div>
      {/if}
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
              class="max-h-full min-h-0 flex-1 rounded object-contain"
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

            <span
              class="rounded bg-muted px-2 py-0.5 text-[11px] font-semibold text-foreground uppercase"
            >
              {#if workspace.selectedItem.format}
                {formatConvertFormatLabel(workspace.selectedItem.format)} →
              {/if}
              {targetFormatBadgeLabel}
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

  {#snippet batchStrip()}
    {#if !workspace.hasFolderItems && (workspace.step === "configure" || workspace.step === "result")}
      <BatchThumbnailGrid
        items={workspace.items}
        selectedId={workspace.selectedItemId}
        disabled={workspace.isRunning}
        onSelectItem={(id: string) => workspace.selectItem(id)}
        onRemoveItem={workspace.step === "configure"
          ? (id: string) => workspace.removeItem(id)
          : undefined}
        onAddMore={workspace.step === "configure"
          ? () => void workspace.pickMoreFiles()
          : undefined}
      />
    {/if}
  {/snippet}

  {#snippet sidebar()}
    <OptionsSidebar
      outputConfig={DEFAULT_APP_SETTINGS.output}
      onOutputConfigChange={() => {}}
      showOutputSettings={false}
      disabled={isControlsDisabled}
    >
      <ConvertOptionsPanel
        options={workspace.options}
        disabled={isControlsDisabled}
        onOptionsChange={(patch: Partial<ConvertOptions>) =>
          workspace.updateOptions(patch)}
        onToggleIcoSize={(size: number) => workspace.toggleIcoSize(size)}
      />

      {#snippet footer()}
        <Button
          type="button"
          variant="default"
          disabled={isControlsDisabled}
          onclick={() => void workspace.startConvert()}
          class="w-full justify-center gap-2"
        >
          <span>{processLabel}</span>
          <ArrowRight class="size-4" strokeWidth={1.75} aria-hidden="true" />
        </Button>
      {/snippet}
    </OptionsSidebar>
  {/snippet}
</ToolProcessLayout>
