<script lang="ts">
  import {
    AlertCircle,
    ArrowRight,
    CheckCircle2,
    Image as ImageIcon,
    RefreshCw,
    TriangleAlert,
    X,
  } from "@lucide/svelte";
  import EnhanceOptionsPanel from "$lib/components/enhance/EnhanceOptionsPanel.svelte";
  import UpscaleSizeGuardModal from "$lib/components/enhance/UpscaleSizeGuardModal.svelte";
  import { Button } from "$lib/components/ui/button";
  import BeforeAfterSlider from "$lib/components/workspace/BeforeAfterSlider.svelte";
  import ModelRequiredBanner from "$lib/components/workspace/ModelRequiredBanner.svelte";
  import OptionsSidebar from "$lib/components/workspace/OptionsSidebar.svelte";
  import ToolLoadingStep from "$lib/components/workspace/ToolLoadingStep.svelte";
  import ToolProcessLayout from "$lib/components/workspace/ToolProcessLayout.svelte";
  import ToolResultStep from "$lib/components/workspace/ToolResultStep.svelte";
  import ToolUploadStep from "$lib/components/workspace/ToolUploadStep.svelte";
  import { useEnhanceWorkspace } from "$lib/hooks/useEnhanceWorkspace.svelte";
  import * as m from "$lib/paraglide/messages";
  import {
    UPSCALE_SUPPORTED_EXTENSIONS,
    UPSCALE_SUPPORTED_FORMAT_LABELS,
    type UpscaleOptions,
  } from "$lib/types/enhance";
  import { DEFAULT_APP_SETTINGS } from "$lib/types/settings";
  import type { WorkspaceSelectedFiles } from "$lib/types/workspace";
  import { formatBytes, getBasename } from "$lib/utils/files";

  const workspace = useEnhanceWorkspace();

  const isControlsDisabled = $derived(
    workspace.step === "upload" || workspace.isRunning,
  );

  const saveActionLabel = $derived(
    workspace.isSaving
      ? m.tools_enhance_saving_label()
      : m.tools_enhance_action_save(),
  );

  const saveFeedbackText = $derived.by(() => {
    const result = workspace.saveResult;
    if (!result) {
      return null;
    }
    return m.tools_enhance_save_success({ destination: result.destination });
  });

  const beforeMeta = $derived.by(() => {
    const result = workspace.upscaleResult;
    if (!result) {
      return undefined;
    }
    const parts = [`${result.source_width}×${result.source_height} px`];
    if (result.original_size_bytes > 0) {
      parts.push(formatBytes(result.original_size_bytes));
    }
    return parts.join(" · ");
  });

  const afterMeta = $derived.by(() => {
    const result = workspace.upscaleResult;
    if (!result) {
      return undefined;
    }
    const parts = [`${result.output_width}×${result.output_height} px`];
    if (result.output_size_bytes > 0) {
      parts.push(formatBytes(result.output_size_bytes));
    }
    return parts.join(" · ");
  });

  const footerMeta = $derived.by(() => {
    const result = workspace.upscaleResult;
    if (!result) {
      return undefined;
    }
    return `${getBasename(result.input_path)} · ${result.scale}`;
  });

  function handleWindowKeyDown(event: KeyboardEvent): void {
    if (
      (event.ctrlKey || event.metaKey) &&
      event.key === "Enter" &&
      workspace.step === "configure" &&
      workspace.canRun &&
      !workspace.sizeGuardModalOpen
    ) {
      event.preventDefault();
      workspace.requestUpscale();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeyDown} />

<svelte:head>
  <title>{m.tools_enhance_page_title()} — {m.common_head_title()}</title>
</svelte:head>

{#snippet configureSidebar()}
  <OptionsSidebar
    outputConfig={DEFAULT_APP_SETTINGS.output}
    onOutputConfigChange={() => {}}
    showOutputSettings={false}
    disabled={isControlsDisabled}
  >
    <EnhanceOptionsPanel
      options={workspace.options}
      models={workspace.featureModels}
      resolvedModelId={workspace.resolvedModelId}
      sizeGuard={workspace.sizeGuard}
      maxOutputDimension={workspace.maxOutputDimension}
      isOutputCapExceeded={workspace.isOutputCapExceeded}
      disabled={isControlsDisabled}
      onOptionsChange={(patch: Partial<UpscaleOptions>) =>
        workspace.updateOptions(patch)}
    />

    {#snippet footer()}
      <Button
        type="button"
        variant="default"
        disabled={!workspace.canRun}
        onclick={() => workspace.requestUpscale()}
        class="w-full justify-center gap-2"
      >
        <span>{m.tools_enhance_action_run()}</span>
        <ArrowRight class="size-4" strokeWidth={1.75} aria-hidden="true" />
      </Button>
    {/snippet}
  </OptionsSidebar>
{/snippet}

<ToolProcessLayout
  title={m.tools_enhance_page_title()}
  onBack={workspace.step === "result"
    ? () => workspace.backToConfigure()
    : undefined}
  sidebar={workspace.step === "configure" ? configureSidebar : undefined}
>
  {#snippet banner()}
    <div class="flex flex-col gap-2">
      <ModelRequiredBanner
        feature="upscale"
        requiredModelId={workspace.requiredModelId}
      />

      {#if workspace.activeError}
        <div
          role="alert"
          data-testid="enhance-error-banner"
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
              onclick={() => workspace.requestUpscale()}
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
      {:else if workspace.singleImageNotice}
        <div
          role="status"
          data-testid="enhance-single-image-notice"
          class="rounded-lg border border-info/30 bg-info-subtle px-3.5 py-2 text-xs font-medium text-info-subtle-foreground"
        >
          {m.tools_enhance_single_image_notice()}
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

      {#if workspace.step === "configure" && workspace.sizeGuard.tier !== "none" && !workspace.isOutputCapExceeded}
        <div
          role="status"
          data-testid="enhance-size-guard-banner"
          class="flex items-center gap-2 rounded-lg border border-warning/40 bg-warning-subtle px-3.5 py-2 text-xs font-medium text-warning-subtle-foreground"
        >
          <TriangleAlert
            class="size-4 shrink-0"
            strokeWidth={1.75}
            aria-hidden="true"
          />
          <span>
            {m.tools_enhance_size_guard_warn_banner({
              width: workspace.sizeGuard.sourceWidth,
              height: workspace.sizeGuard.sourceHeight,
              outWidth: workspace.sizeGuard.outputWidth,
              outHeight: workspace.sizeGuard.outputHeight,
              tiles: workspace.sizeGuard.estimatedTiles,
            })}
          </span>
        </div>
      {/if}
    </div>
  {/snippet}

  {#if workspace.step === "upload"}
    <ToolUploadStep
      accept={UPSCALE_SUPPORTED_EXTENSIONS}
      formatsLabel={UPSCALE_SUPPORTED_FORMAT_LABELS}
      multiple={false}
      allowFolder={false}
      onFilesSelected={(selected: WorkspaceSelectedFiles) =>
        void workspace.addFiles(selected)}
    />
  {:else if workspace.step === "loading" && workspace.activeJob}
    <ToolLoadingStep
      job={workspace.activeJob}
      tileCurrent={workspace.tileProgress?.current}
      tileTotal={workspace.tileProgress?.total}
      cancelling={workspace.cancelling}
      onCancel={() => void workspace.cancelUpscale()}
    />
  {:else if workspace.step === "result" && workspace.resultSummary && workspace.upscaleResult}
    <ToolResultStep
      summary={workspace.resultSummary}
      isWarning={workspace.hasWarning}
      onSave={() => void workspace.saveUpscaledImage()}
      saveLabel={saveActionLabel}
      isSaving={workspace.isSaving}
      canSave={workspace.canSave}
      onProcessAnother={() => workspace.clearAll()}
    >
      <div
        data-testid="enhance-result-content"
        class="flex h-full w-full flex-col gap-3 overflow-y-auto"
      >
        {#if saveFeedbackText}
          <div
            role="status"
            data-testid="enhance-save-feedback"
            class="flex items-center justify-between gap-3 rounded-lg border border-success/30 bg-success-subtle px-3.5 py-2.5 text-xs font-medium text-success-subtle-foreground"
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

        {#if workspace.beforeSrc && workspace.afterSrc}
          <div class="min-h-72 flex-1">
            <BeforeAfterSlider
              beforeSrc={workspace.beforeSrc}
              afterSrc={workspace.afterSrc}
              {beforeMeta}
              {afterMeta}
              {footerMeta}
              checkerboard={workspace.upscaleResult.has_alpha}
            />
          </div>
        {/if}
      </div>
    </ToolResultStep>
  {:else if workspace.source}
    <!-- Configure step -->
    <div class="flex h-full w-full flex-col gap-4 overflow-y-auto p-5">
      <div
        class="flex h-full w-full flex-col items-center justify-center gap-3 rounded-lg border border-border bg-card/40 p-4"
      >
        {#if workspace.beforeSrc}
          <img
            src={workspace.beforeSrc}
            alt={getBasename(workspace.source.inputPath)}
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
            {getBasename(workspace.source.inputPath)}
          </span>
          {#if workspace.source.width && workspace.source.height}
            <span
              data-testid="enhance-source-resolution-badge"
              class="rounded-full bg-muted px-2 py-0.5 text-foreground"
            >
              {workspace.source.width} × {workspace.source.height} px
            </span>
          {/if}
          {#if workspace.source.originalSizeBytes}
            <span>{formatBytes(workspace.source.originalSizeBytes)}</span>
          {/if}
          <Button
            type="button"
            variant="outline"
            size="sm"
            onclick={() => void workspace.pickReplacementImage()}
          >
            <RefreshCw class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
            <span>{m.tools_enhance_change_image_action()}</span>
          </Button>
        </div>
      </div>
    </div>
  {/if}
</ToolProcessLayout>

<UpscaleSizeGuardModal
  bind:open={workspace.sizeGuardModalOpen}
  sourceWidth={workspace.sizeGuard.sourceWidth}
  sourceHeight={workspace.sizeGuard.sourceHeight}
  scale={workspace.options.scale}
  onConfirm={() => workspace.confirmSizeGuard()}
  onCancel={() => workspace.cancelSizeGuard()}
  onSwitchTo2x={() => workspace.switchScaleTo2x()}
/>
