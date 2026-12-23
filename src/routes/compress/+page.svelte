<script lang="ts">
  import {
    AlertCircle,
    ArrowRight,
    Image as ImageIcon,
    Trash2,
  } from "@lucide/svelte";
  import CompressOptionsPanel from "$lib/components/compress/CompressOptionsPanel.svelte";
  import CompressSavingsBanner from "$lib/components/compress/CompressSavingsBanner.svelte";
  import { Button } from "$lib/components/ui/button";
  import BatchQueueList from "$lib/components/workspace/BatchQueueList.svelte";
  import BatchThumbnailGrid from "$lib/components/workspace/BatchThumbnailGrid.svelte";
  import OptionsSidebar from "$lib/components/workspace/OptionsSidebar.svelte";
  import ToolLoadingStep from "$lib/components/workspace/ToolLoadingStep.svelte";
  import ToolProcessLayout from "$lib/components/workspace/ToolProcessLayout.svelte";
  import ToolResultStep from "$lib/components/workspace/ToolResultStep.svelte";
  import ToolUploadStep from "$lib/components/workspace/ToolUploadStep.svelte";
  import { useCompressWorkspace } from "$lib/hooks/useCompressWorkspace.svelte";
  import { toAssetSrc } from "$lib/ipc";
  import * as m from "$lib/paraglide/messages";
  import {
    COMPRESS_SUPPORTED_EXTENSIONS,
    COMPRESS_SUPPORTED_FORMAT_LABELS,
    type CompressOptions,
    type CompressPreset,
  } from "$lib/types/compress";
  import { DEFAULT_APP_SETTINGS } from "$lib/types/settings";
  import type { WorkspaceSelectedFiles } from "$lib/types/workspace";
  import { formatPercentDelta } from "$lib/utils/compress";
  import { formatBytes, getBasename } from "$lib/utils/files";

  const workspace = useCompressWorkspace();

  const processLabel = $derived(
    workspace.isBatchMode
      ? m.tools_compress_action_run()
      : m.tools_compress_action_run_single(),
  );

  const isControlsDisabled = $derived(
    workspace.step === "upload" || workspace.isRunning,
  );

  const activeItemBeforeSrc = $derived(
    workspace.selectedItem?.previewSrc ||
      toAssetSrc(workspace.selectedItem?.inputPath),
  );
</script>

<svelte:head>
  <title>{m.tools_compress_page_title()} — {m.common_head_title()}</title>
</svelte:head>

{#snippet configureSidebar()}
  <OptionsSidebar
    outputConfig={DEFAULT_APP_SETTINGS.output}
    onOutputConfigChange={() => {}}
    showOutputSettings={false}
    disabled={isControlsDisabled}
  >
    <CompressOptionsPanel
      options={workspace.options}
      disabled={isControlsDisabled}
      onPresetChange={(preset: CompressPreset) => workspace.setPreset(preset)}
      onOptionsChange={(patch: Partial<CompressOptions>) =>
        workspace.updateOptions(patch)}
    />

    {#snippet footer()}
      <Button
        type="button"
        variant="default"
        disabled={isControlsDisabled}
        onclick={() => void workspace.startCompress()}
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
  title={m.tools_compress_page_title()}
  batchCount={workspace.isBatchMode ? workspace.items.length : undefined}
  onBack={workspace.step === "result"
    ? () => workspace.backToConfigure()
    : undefined}
  batchStrip={workspace.step === "configure" ? configureBatchStrip : undefined}
  sidebar={workspace.step === "configure" ? configureSidebar : undefined}
>
  {#snippet banner()}
    {#if workspace.activeError}
      <div
        role="alert"
        data-testid="compress-error-banner"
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
            onclick={() => void workspace.startCompress()}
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
  {/snippet}

  {#if workspace.step === "upload"}
    <ToolUploadStep
      accept={COMPRESS_SUPPORTED_EXTENSIONS}
      formatsLabel={COMPRESS_SUPPORTED_FORMAT_LABELS}
      multiple={true}
      allowFolder={false}
      onFilesSelected={(selected: WorkspaceSelectedFiles) =>
        void workspace.addFiles(selected)}
    />
  {:else if workspace.step === "loading" && workspace.activeJob}
    <ToolLoadingStep
      job={workspace.activeJob}
      cancelling={workspace.cancelling}
      onCancel={() => void workspace.cancelCompress()}
    />
  {:else if workspace.step === "result" && workspace.resultSummary && workspace.batchResult}
    <ToolResultStep
      summary={workspace.resultSummary}
      isWarning={workspace.hasLargerOutputWarning}
      showStatusBanner={false}
      showActionsBar={false}
    >
      <div
        data-testid="compress-result-content"
        class="flex h-full w-full flex-col gap-3 overflow-y-auto"
      >
        <CompressSavingsBanner
          batchResult={workspace.batchResult}
          hasLargerWarning={workspace.hasLargerOutputWarning}
          keptOriginalCount={workspace.keptOriginalCount}
          isSaving={workspace.isSaving}
          canSave={workspace.canSave}
          saveResult={workspace.saveResult}
          onSave={() => void workspace.saveCompressedImages()}
          onProcessAnother={() => workspace.clearAll()}
          onDismissSaveResult={() => workspace.dismissSaveResult()}
        />

        {#if workspace.isBatchMode}
          <BatchQueueList
            items={workspace.items}
            selectedId={workspace.selectedItemId}
            onSelectItem={(id: string) => workspace.selectItem(id)}
            onRemoveItem={(id: string) => workspace.removeItem(id)}
          />
        {:else if workspace.selectedItem}
          {@const selectedFileName = getBasename(
            workspace.selectedItem.inputPath,
          )}
          <div
            data-testid="compress-single-result-summary"
            class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-card px-4 py-3 text-xs text-muted-foreground tabular-nums"
          >
            <div class="flex min-w-0 items-center gap-3">
              <div
                class="flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-md border border-border bg-viewport"
              >
                {#if workspace.selectedItem.previewSrc}
                  <img
                    src={workspace.selectedItem.previewSrc}
                    alt={selectedFileName}
                    class="size-full object-cover"
                  />
                {:else}
                  <ImageIcon
                    class="size-4 text-muted-foreground"
                    strokeWidth={1.75}
                    aria-hidden="true"
                  />
                {/if}
              </div>

              <div class="flex min-w-0 flex-wrap items-center gap-2">
                <span class="truncate font-medium text-foreground">
                  {selectedFileName}
                </span>
                {#if workspace.selectedItem.width && workspace.selectedItem.height}
                  <span>
                    {workspace.selectedItem.width}×{workspace.selectedItem.height}
                  </span>
                {/if}
              </div>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              {#if workspace.selectedItem.originalSizeBytes !== null && workspace.selectedItem.originalSizeBytes !== undefined && workspace.selectedItem.outputSizeBytes !== null && workspace.selectedItem.outputSizeBytes !== undefined}
                <span>
                  {formatBytes(workspace.selectedItem.originalSizeBytes)} →
                  {formatBytes(workspace.selectedItem.outputSizeBytes)}
                </span>
              {/if}
              {#if workspace.selectedItem.percentSaved !== null && workspace.selectedItem.percentSaved !== undefined}
                <span class="font-semibold text-foreground">
                  ({formatPercentDelta(workspace.selectedItem.percentSaved)})
                </span>
              {/if}
              {#if workspace.selectedItem.warningText}
                <span
                  class="rounded-full border border-border bg-muted px-2 py-0.5 text-[11px] font-medium text-foreground"
                >
                  {workspace.selectedItem.warningText}
                </span>
              {/if}
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                aria-label={m.tools_compress_batch_remove_aria({
                  name: selectedFileName,
                })}
                title={m.tools_compress_batch_remove_aria({
                  name: selectedFileName,
                })}
                onclick={() => workspace.removeItem(workspace.selectedItem!.id)}
              >
                <Trash2 class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
              </Button>
            </div>
          </div>
        {/if}
      </div>
    </ToolResultStep>
  {:else}
    <!-- Configure step -->
    <div class="flex h-full w-full flex-col gap-4 overflow-y-auto p-5">
      {#if workspace.isBatchMode}
        <div class="flex items-center justify-between gap-2">
          <span class="text-xs font-medium text-muted-foreground tabular-nums">
            {m.common_batch_count({ count: workspace.items.length })}
            {#if workspace.totalOriginalBytes > 0}
              · {formatBytes(workspace.totalOriginalBytes)}
            {/if}
          </span>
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
