<script lang="ts">
  import {
    AlertCircle,
    ArrowRight,
    CheckCircle2,
    Download,
    Layers,
    X,
  } from "@lucide/svelte";
  import MaskEditor from "$lib/components/editor/MaskEditor.svelte";
  import EraseOptionsPanel from "$lib/components/remove-object/EraseOptionsPanel.svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Dialog from "$lib/components/ui/dialog";
  import BeforeAfterSlider from "$lib/components/workspace/BeforeAfterSlider.svelte";
  import ModelRequiredBanner from "$lib/components/workspace/ModelRequiredBanner.svelte";
  import OptionsSidebar from "$lib/components/workspace/OptionsSidebar.svelte";
  import ToolLoadingStep from "$lib/components/workspace/ToolLoadingStep.svelte";
  import ToolProcessLayout from "$lib/components/workspace/ToolProcessLayout.svelte";
  import ToolResultStep from "$lib/components/workspace/ToolResultStep.svelte";
  import ToolUploadStep from "$lib/components/workspace/ToolUploadStep.svelte";
  import { useEraseWorkspace } from "$lib/hooks/useEraseWorkspace.svelte";
  import * as m from "$lib/paraglide/messages";
  import {
    ERASE_SUPPORTED_EXTENSIONS,
    ERASE_SUPPORTED_FORMAT_LABELS,
    type EraseOptions,
    type MaskExportResult,
    type MaskStroke,
    type MaskToolMode,
  } from "$lib/types/erase";
  import { DEFAULT_APP_SETTINGS } from "$lib/types/settings";
  import type { WorkspaceSelectedFiles } from "$lib/types/workspace";
  import { formatBytes, getBasename } from "$lib/utils/files";

  const workspace = useEraseWorkspace();
  let maskEditorRef = $state<{ exportMask: () => MaskExportResult } | null>(null);

  const isControlsDisabled = $derived(
    workspace.step === "upload" || workspace.isRunning,
  );

  const modeBadge = $derived.by(() => {
    if (!workspace.source) {
      return undefined;
    }
    const name = getBasename(workspace.source.inputPath);
    if (workspace.source.width && workspace.source.height) {
      return `${name} · ${workspace.source.width} × ${workspace.source.height} px`;
    }
    return name;
  });

  const saveActionLabel = $derived(
    workspace.isSaving
      ? m.tools_erase_saving_label()
      : m.tools_erase_action_save(),
  );

  const saveFeedbackText = $derived.by(() => {
    const result = workspace.saveResult;
    if (!result) {
      return null;
    }
    return m.tools_erase_save_success({ destination: result.destination });
  });

  const afterMeta = $derived.by(() => {
    const result = workspace.eraseResult;
    if (!result) {
      return undefined;
    }
    const parts = [`${result.width}×${result.height} px`];
    if (result.output_size_bytes > 0) {
      parts.push(formatBytes(result.output_size_bytes));
    }
    return parts.join(" · ");
  });

  function triggerErase(): void {
    if (!maskEditorRef || !workspace.canRun) {
      return;
    }
    const exported = maskEditorRef.exportMask();
    void workspace.runErase(exported);
  }

  function handleWindowKeyDown(event: KeyboardEvent): void {
    if (
      (event.ctrlKey || event.metaKey) &&
      event.key === "Enter" &&
      workspace.step === "configure" &&
      workspace.canRun &&
      !workspace.confirmDiscardOpen
    ) {
      event.preventDefault();
      triggerErase();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeyDown} />

<svelte:head>
  <title>{m.tools_erase_page_title()} — {m.common_head_title()}</title>
</svelte:head>

{#snippet configureSidebar()}
  <OptionsSidebar
    outputConfig={DEFAULT_APP_SETTINGS.output}
    onOutputConfigChange={() => {}}
    showOutputSettings={false}
    disabled={isControlsDisabled}
  >
    <EraseOptionsPanel
      options={workspace.options}
      models={workspace.featureModels}
      resolvedModelId={workspace.resolvedModelId}
      passIndex={workspace.passIndex}
      maskCoverage={workspace.maskCoverage}
      isLamaInstalled={workspace.isLamaInstalled}
      disabled={isControlsDisabled}
      onOptionsChange={(patch: Partial<EraseOptions>) =>
        workspace.updateOptions(patch)}
      onSwitchToLama={() => workspace.switchToLama()}
      onChangeImage={() => workspace.requestReplaceImage()}
    />

    {#snippet footer()}
      <div class="flex flex-col gap-2">
        {#if !workspace.hasMask || workspace.emptyMaskNotice}
          <p
            data-testid="erase-empty-mask-hint"
            class="text-center text-xs text-muted-foreground"
          >
            {m.tools_erase_empty_mask_hint()}
          </p>
        {/if}

        <Button
          type="button"
          variant="default"
          disabled={!workspace.canRun}
          onclick={triggerErase}
          class="w-full justify-center gap-2"
        >
          <span>{m.tools_erase_run_action()}</span>
          <ArrowRight class="size-4" strokeWidth={1.75} aria-hidden="true" />
        </Button>

        {#if workspace.passIndex > 0}
          <Button
            type="button"
            variant="outline"
            disabled={!workspace.canSave}
            onclick={() => void workspace.saveResultImage()}
            class="w-full justify-center gap-2"
          >
            <Download class="size-4" strokeWidth={1.75} aria-hidden="true" />
            <span>{saveActionLabel}</span>
          </Button>
        {/if}
      </div>
    {/snippet}
  </OptionsSidebar>
{/snippet}

<ToolProcessLayout
  title={m.tools_erase_page_title()}
  {modeBadge}
  onBack={workspace.step === "result"
    ? () => workspace.backToConfigure()
    : undefined}
  sidebar={workspace.step === "configure" ? configureSidebar : undefined}
>
  {#snippet banner()}
    <div class="flex flex-col gap-2">
      <ModelRequiredBanner
        feature="erase_object"
        requiredModelId={workspace.requiredModelId}
      />

      {#if workspace.activeError}
        <div
          role="alert"
          data-testid="erase-error-banner"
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
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onclick={() => workspace.dismissError()}
          >
            {m.common_action_close()}
          </Button>
        </div>
      {:else if workspace.singleImageNotice}
        <div
          role="status"
          data-testid="erase-single-image-notice"
          class="rounded-lg border border-info/30 bg-info-subtle px-3.5 py-2 text-xs font-medium text-info-subtle-foreground"
        >
          {m.tools_erase_single_image_notice()}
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

      {#if saveFeedbackText && workspace.step === "configure"}
        <div
          role="status"
          data-testid="erase-save-feedback"
          class="flex items-center justify-between gap-3 rounded-lg border border-success/30 bg-success-subtle px-3.5 py-2 text-xs font-medium text-success-subtle-foreground"
        >
          <div class="flex min-w-0 items-center gap-2">
            <CheckCircle2
              class="size-4 shrink-0"
              strokeWidth={1.75}
              aria-hidden="true"
            />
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
    </div>
  {/snippet}

  {#if workspace.step === "upload"}
    <ToolUploadStep
      accept={ERASE_SUPPORTED_EXTENSIONS}
      formatsLabel={ERASE_SUPPORTED_FORMAT_LABELS}
      multiple={false}
      allowFolder={false}
      onFilesSelected={(selected: WorkspaceSelectedFiles) =>
        void workspace.addFiles(selected)}
    />
  {:else if workspace.step === "loading" && workspace.activeJob}
    <ToolLoadingStep
      job={workspace.activeJob}
      cancelling={workspace.cancelling}
      onCancel={() => void workspace.cancelErase()}
    />
  {:else if workspace.step === "result" && workspace.resultSummary && workspace.eraseResult}
    <ToolResultStep
      summary={workspace.resultSummary}
      isWarning={workspace.hasWarning}
      onSave={() => void workspace.saveResultImage()}
      saveLabel={saveActionLabel}
      isSaving={workspace.isSaving}
      canSave={workspace.canSave}
      onProcessAnother={() => workspace.clearAll()}
    >
      <div
        data-testid="erase-result-content"
        class="flex h-full w-full flex-col gap-3 overflow-y-auto"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          {#if saveFeedbackText}
            <div
              role="status"
              data-testid="erase-save-feedback"
              class="flex flex-1 items-center justify-between gap-3 rounded-lg border border-success/30 bg-success-subtle px-3.5 py-2 text-xs font-medium text-success-subtle-foreground"
            >
              <div class="flex min-w-0 items-center gap-2">
                <CheckCircle2
                  class="size-4 shrink-0"
                  strokeWidth={1.75}
                  aria-hidden="true"
                />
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

          <Button
            type="button"
            variant="secondary"
            size="sm"
            onclick={() => workspace.applyAndContinue()}
            class="ml-auto gap-1.5"
          >
            <Layers class="size-4" strokeWidth={1.75} aria-hidden="true" />
            <span>{m.tools_erase_apply_continue_action()}</span>
          </Button>
        </div>

        {#if workspace.beforeSrc && workspace.afterSrc}
          <div class="min-h-72 flex-1">
            <BeforeAfterSlider
              beforeSrc={workspace.beforeSrc}
              afterSrc={workspace.afterSrc}
              {afterMeta}
              checkerboard={workspace.eraseResult.has_alpha}
            />
          </div>
        {/if}
      </div>
    </ToolResultStep>
  {:else if workspace.source && workspace.activeSnapshot}
    <MaskEditor
      bind:this={maskEditorRef}
      imageSrc={workspace.activeSnapshot.previewSrc}
      sourceWidth={workspace.source.width ?? 1024}
      sourceHeight={workspace.source.height ?? 1024}
      strokes={workspace.activeStrokes}
      mode={workspace.mode}
      brushSize={workspace.brushSize}
      maskVisible={workspace.maskVisible}
      canUndo={workspace.canUndo}
      canRedo={workspace.canRedo}
      disabled={isControlsDisabled}
      onModeChange={(next: MaskToolMode) => workspace.setMode(next)}
      onBrushSizeChange={(size: number) => workspace.setBrushSize(size)}
      onToggleMaskVisibility={() => workspace.toggleMaskVisibility()}
      onStrokeCommit={(stroke: MaskStroke) => workspace.commitStroke(stroke)}
      onUndo={() => workspace.undo()}
      onRedo={() => workspace.redo()}
      onClearMask={() => workspace.clearMask()}
      onMaskCoverageChange={(ratio: number) => workspace.setMaskCoverage(ratio)}
    />
  {/if}
</ToolProcessLayout>

<Dialog.Root bind:open={workspace.confirmDiscardOpen}>
  <Dialog.Content class="max-w-md">
    <Dialog.Header>
      <Dialog.Title>{m.tools_erase_unsaved_title()}</Dialog.Title>
      <Dialog.Description>
        {m.tools_erase_unsaved_description()}
      </Dialog.Description>
    </Dialog.Header>
    <Dialog.Footer>
      <Button
        type="button"
        variant="outline"
        onclick={() => workspace.cancelDiscardAction()}
      >
        {m.common_action_cancel()}
      </Button>
      <Button
        type="button"
        variant="destructive"
        onclick={() => workspace.confirmDiscardAction()}
      >
        {m.tools_erase_unsaved_confirm()}
      </Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
