<script lang="ts">
  import {
    AlertCircle,
    ArrowRight,
    Image as ImageIcon,
    RotateCcw,
    Trash2,
  } from "@lucide/svelte";
  import CompressOptionsPanel from "$lib/components/compress/CompressOptionsPanel.svelte";
  import CompressSavingsBanner from "$lib/components/compress/CompressSavingsBanner.svelte";
  import { Button } from "$lib/components/ui/button";
  import BatchQueueList from "$lib/components/workspace/BatchQueueList.svelte";
  import BatchThumbnailGrid from "$lib/components/workspace/BatchThumbnailGrid.svelte";
  import BeforeAfterSlider from "$lib/components/workspace/BeforeAfterSlider.svelte";
  import OptionsSidebar from "$lib/components/workspace/OptionsSidebar.svelte";
  import ToolLoadingStep from "$lib/components/workspace/ToolLoadingStep.svelte";
  import ToolProcessLayout from "$lib/components/workspace/ToolProcessLayout.svelte";
  import ToolResultStep from "$lib/components/workspace/ToolResultStep.svelte";
  import ToolUploadStep from "$lib/components/workspace/ToolUploadStep.svelte";
  import { useCompressWorkspace } from "$lib/hooks/useCompressWorkspace.svelte";
  import { toAssetSrc } from "$lib/ipc";
  import * as m from "$lib/paraglide/messages";
  import type { CompressOptions, CompressPreset } from "$lib/types/compress";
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

  const activeItemAfterSrc = $derived(
    workspace.selectedItem?.outputPath
      ? toAssetSrc(workspace.selectedItem.outputPath)
      : activeItemBeforeSrc,
  );

  const activeItemBeforeMeta = $derived(
    workspace.selectedItem?.originalSizeBytes !== null &&
      workspace.selectedItem?.originalSizeBytes !== undefined
      ? formatBytes(workspace.selectedItem.originalSizeBytes)
      : undefined,
  );

  const activeItemAfterMeta = $derived.by(() => {
    const item = workspace.selectedItem;
    if (
      !item ||
      item.outputSizeBytes === null ||
      item.outputSizeBytes === undefined
    ) {
      return undefined;
    }
    const sizeText = formatBytes(item.outputSizeBytes);
    if (item.percentSaved !== null && item.percentSaved !== undefined) {
      return `${sizeText} (${formatPercentDelta(item.percentSaved)})`;
    }
    return sizeText;
  });
</script>

<svelte:head>
  <title>{m.tools_compress_page_title()} — {m.common_head_title()}</title>
</svelte:head>

<ToolProcessLayout
  title={m.tools_compress_page_title()}
  batchCount={workspace.isBatchMode ? workspace.items.length : undefined}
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
      onProcessAnother={() => workspace.clearAll()}
    >
      {#if workspace.isBatchMode}
        <div class="flex h-full w-full flex-col gap-3 overflow-y-auto">
          <CompressSavingsBanner
            batchResult={workspace.batchResult}
            hasLargerWarning={workspace.hasLargerOutputWarning}
          />
          <BatchQueueList
            items={workspace.items}
            selectedId={workspace.selectedItemId}
            onSelectItem={(id: string) => workspace.selectItem(id)}
            onReveal={(path: string) => workspace.revealItem(path)}
          />
        </div>
      {:else if workspace.selectedItem}
        <div class="flex h-full w-full flex-col gap-3">
          <CompressSavingsBanner
            batchResult={workspace.batchResult}
            hasLargerWarning={workspace.hasLargerOutputWarning}
          />
          <div class="min-h-0 flex-1">
            <BeforeAfterSlider
              beforeSrc={activeItemBeforeSrc}
              afterSrc={activeItemAfterSrc}
              beforeMeta={activeItemBeforeMeta}
              afterMeta={activeItemAfterMeta}
              footerMeta={getBasename(workspace.selectedItem.inputPath)}
            />
          </div>
        </div>
      {/if}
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

  {#snippet batchStrip()}
    {#if workspace.step === "configure" || workspace.step === "result"}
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
      <CompressOptionsPanel
        options={workspace.options}
        disabled={isControlsDisabled}
        onPresetChange={(preset: CompressPreset) => workspace.setPreset(preset)}
        onOptionsChange={(patch: Partial<CompressOptions>) =>
          workspace.updateOptions(patch)}
      />

      {#snippet footer()}
        {#if workspace.step === "result"}
          <Button
            type="button"
            variant="outline"
            size="sm"
            onclick={() => workspace.backToConfigure()}
            class="w-full"
          >
            <RotateCcw class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
            <span>{m.common_action_options()}</span>
          </Button>
        {/if}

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
</ToolProcessLayout>
