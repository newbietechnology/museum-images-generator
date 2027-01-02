<script lang="ts">
  import { goto } from "$app/navigation";
  import { resolve } from "$app/paths";
  import AlertCircleIcon from "@lucide/svelte/icons/alert-circle";
  import CheckCircle2Icon from "@lucide/svelte/icons/check-circle-2";
  import DownloadIcon from "@lucide/svelte/icons/download";
  import FolderOpenIcon from "@lucide/svelte/icons/folder-open";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import MinusIcon from "@lucide/svelte/icons/minus";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import TypeIcon from "@lucide/svelte/icons/type";
  import ThumbnailComposerCanvas from "$lib/components/thumbnail/ThumbnailComposerCanvas.svelte";
  import ThumbnailComposerSidebar from "$lib/components/thumbnail/ThumbnailComposerSidebar.svelte";
  import ThumbnailEditSelectionBar from "$lib/components/thumbnail/ThumbnailEditSelectionBar.svelte";
  import ThumbnailVideoTitleDialog from "$lib/components/thumbnail/ThumbnailVideoTitleDialog.svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Dialog from "$lib/components/ui/dialog";
  import ToolProcessLayout from "$lib/components/workspace/ToolProcessLayout.svelte";
  import { useThumbnailComposer } from "$lib/hooks/useThumbnailComposer.svelte";
  import * as m from "$lib/paraglide/messages";
  import type { MaskExportResult } from "$lib/types/erase";
  import type {
    ThumbnailExportArtifact,
    ThumbnailExportFormat,
    ThumbnailFaceFile,
    ThumbnailResultItem,
  } from "$lib/types/thumbnail";
  import { getThumbnailDimensions } from "$lib/utils/thumbnail";
  import {
    VIEWER_DEFAULT_ZOOM,
    VIEWER_MAX_ZOOM,
    VIEWER_MIN_ZOOM,
  } from "$lib/utils/viewer";

  interface Props {
    item: ThumbnailResultItem;
    sessionId: string | null;
    uploadedFace: ThumbnailFaceFile | null;
    onBack: () => void;
    onResultUpdated?: (
      itemId: string,
      patch: Partial<ThumbnailResultItem>,
    ) => void;
  }

  let { item, sessionId, uploadedFace, onBack, onResultUpdated }: Props =
    $props();

  const composer = useThumbnailComposer({
    getItem: () => item,
    getSessionId: () => sessionId,
    getUploadedFace: () => uploadedFace,
    onResultUpdated: (itemId, patch) => onResultUpdated?.(itemId, patch),
  });

  interface ComposerCanvasHandle {
    exportLogicalMask: () => MaskExportResult;
    exportInpaintMask: () => MaskExportResult;
    exportThumbnail: (format: ThumbnailExportFormat) => ThumbnailExportArtifact;
    zoomByStep: (direction: "in" | "out") => void;
    resetZoomAndPan: () => void;
  }

  let canvasRef = $state<ComposerCanvasHandle | null>(null);
  let zoomPercent = $state(VIEWER_DEFAULT_ZOOM);
  let confirmDiscardOpen = $state(false);

  const dims = $derived(getThumbnailDimensions(composer.snapshot.aspectRatio));
  const modeBadge = $derived(
    `${composer.snapshot.aspectRatio} · ${dims.width}×${dims.height}`,
  );
  const canZoomOut = $derived(zoomPercent > VIEWER_MIN_ZOOM);
  const canZoomIn = $derived(zoomPercent < VIEWER_MAX_ZOOM);

  const saveSuccessMessage = $derived.by<string | null>(() => {
    const res = composer.lastSaveResult;
    if (!res || res.saved_count <= 0) {
      return null;
    }
    return m.tools_thumbnail_save_success({ destination: res.destination });
  });

  const revealTarget = $derived(
    composer.lastSaveResult?.saved_paths[0] ??
      composer.lastSaveResult?.destination ??
      null,
  );

  function handleBackRequest(): void {
    if (composer.isBusy) {
      return;
    }
    if (composer.hasUnsavedChanges) {
      confirmDiscardOpen = true;
      return;
    }
    onBack();
  }

  function handleConfirmDiscard(): void {
    confirmDiscardOpen = false;
    onBack();
  }

  function handleOpenModelSettings(): void {
    void goto(resolve("/settings")).then(() => {
      if (typeof window !== "undefined") {
        window.location.hash = "models";
      }
    });
  }

  async function handleRunAiEdit(): Promise<void> {
    const mask =
      composer.snapshot.strokes.length > 0
        ? canvasRef?.exportLogicalMask()
        : undefined;
    await composer.runAiEdit(mask);
  }

  async function handleDeleteObject(): Promise<void> {
    if (!canvasRef) {
      return;
    }
    const mask = canvasRef.exportInpaintMask();
    await composer.runDeleteObject(mask);
  }

  async function handleSaveFile(forceAutoOptimizeJpeg = false): Promise<void> {
    if (!canvasRef) {
      return;
    }
    const targetFormat = forceAutoOptimizeJpeg ? "jpg" : composer.exportFormat;
    const artifact = canvasRef.exportThumbnail(targetFormat);
    composer.updateEstimatedExportBytes(artifact.estimatedBytes);
    if (!artifact.dataUrl) {
      return;
    }
    await composer.saveExport(artifact, forceAutoOptimizeJpeg);
  }

  function handleWindowKeyDown(event: KeyboardEvent): void {
    if (event.key === "Escape" && composer.isBusy) {
      event.preventDefault();
      void composer.cancelActiveOperation();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeyDown} />

<ToolProcessLayout
  title={m.tools_thumbnail_editor_title()}
  {modeBadge}
  backLabel={m.tools_thumbnail_edit_back_results()}
  onBack={handleBackRequest}
>
  {#snippet banner()}
    {#if saveSuccessMessage}
      <div
        role="status"
        data-testid="thumbnail-edit-save-success"
        class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-success/30 bg-success-subtle px-3.5 py-2 text-xs text-success-subtle-foreground"
      >
        <span class="flex min-w-0 items-center gap-2">
          <CheckCircle2Icon class="size-4 shrink-0" aria-hidden="true" />
          <span class="truncate">{saveSuccessMessage}</span>
        </span>
        {#if revealTarget}
          <Button
            type="button"
            variant="ghost"
            size="xs"
            onclick={() => composer.revealSavedPath(revealTarget)}
          >
            <FolderOpenIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.common_action_reveal_explorer()}</span>
          </Button>
        {/if}
      </div>
    {:else if composer.exportError}
      <div
        role="alert"
        data-testid="thumbnail-edit-save-error"
        class="flex items-start gap-2 rounded-lg border border-destructive/30 bg-destructive-subtle px-3.5 py-2 text-xs text-destructive-subtle-foreground"
      >
        <AlertCircleIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
        <div class="flex min-w-0 flex-1 flex-col gap-0.5">
          <span class="font-semibold">{composer.exportError.message}</span>
          <span class="opacity-90">{composer.exportError.recovery}</span>
        </div>
      </div>
    {/if}
  {/snippet}

  <div
    data-testid="thumbnail-composer"
    class="relative flex h-full w-full flex-col overflow-hidden"
  >
    <div
      class="pointer-events-none absolute top-4 right-4 left-4 z-20 flex justify-center"
    >
      <ThumbnailEditSelectionBar
        class="pointer-events-auto"
        mode={composer.toolMode}
        selectedObject={composer.selectedObject}
        brushSize={composer.brushSize}
        maskCoverage={composer.maskCoverage}
        canUndo={composer.canUndo}
        canRedo={composer.canRedo}
        hasInpaintModel={composer.hasInpaintModel}
        hasRemoveBgModel={composer.hasRemoveBgModel}
        busy={composer.isBusy}
        onModeChange={composer.setToolMode}
        onBrushSizeChange={composer.setBrushSize}
        onUndo={composer.undo}
        onRedo={composer.redo}
        onClearMask={composer.clearMask}
        onDeleteSelectedObject={composer.deleteSelectedObject}
        onDeleteObject={handleDeleteObject}
        onRemoveBg={() => void composer.runRemoveBg()}
        onOpenModelSettings={handleOpenModelSettings}
      />
    </div>

    <ThumbnailComposerCanvas
      bind:this={canvasRef}
      snapshot={composer.snapshot}
      mode={composer.toolMode}
      selectedObject={composer.selectedObject}
      brushSize={composer.brushSize}
      canUndo={composer.canUndo}
      canRedo={composer.canRedo}
      disabled={composer.isBusy}
      aiBusy={composer.activeOperation !== null}
      onModeChange={composer.setToolMode}
      onSelectObject={composer.selectObject}
      onBrushSizeChange={composer.setBrushSize}
      onStrokeCommit={composer.commitStroke}
      onUndo={composer.undo}
      onRedo={composer.redo}
      onMaskCoverageChange={composer.setMaskCoverage}
      onHeadlineChange={composer.updateHeadline}
      onFaceLayerChange={composer.updateFaceLayer}
      onSubjectTransformChange={composer.updateSubjectTransform}
      onDeleteSelectedObject={composer.deleteSelectedObject}
      onZoomChange={(next: number) => {
        zoomPercent = next;
      }}
      onSaveShortcut={() => void handleSaveFile(false)}
    />
  </div>

  {#snippet toolbar()}
    <div class="flex items-center gap-2">
      <Button
        type="button"
        variant="default"
        size="sm"
        disabled={composer.isBusy || composer.isExporting}
        onclick={() => void handleSaveFile(false)}
      >
        {#if composer.isExporting}
          <LoaderCircleIcon
            class="animate-spin"
            data-icon="inline-start"
            aria-hidden="true"
          />
          <span>{m.tools_thumbnail_saving_label()}</span>
        {:else}
          <DownloadIcon data-icon="inline-start" aria-hidden="true" />
          <span>{m.tools_thumbnail_save_action()}</span>
        {/if}
      </Button>

      <Button
        type="button"
        variant="outline"
        size="sm"
        disabled={composer.isBusy}
        onclick={() => void composer.generateTitles()}
      >
        <TypeIcon data-icon="inline-start" aria-hidden="true" />
        <span>{m.tools_thumbnail_generate_title_action()}</span>
      </Button>
    </div>

    <div class="flex shrink-0 items-center gap-1.5">
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={m.tools_erase_zoom_out_aria()}
        disabled={composer.isBusy || !canZoomOut}
        onclick={() => canvasRef?.zoomByStep("out")}
      >
        <MinusIcon aria-hidden="true" />
      </Button>

      <span
        data-testid="thumbnail-composer-zoom-value"
        class="min-w-11 text-center text-xs font-medium text-foreground tabular-nums"
      >
        {zoomPercent}%
      </span>

      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={m.tools_erase_zoom_in_aria()}
        disabled={composer.isBusy || !canZoomIn}
        onclick={() => canvasRef?.zoomByStep("in")}
      >
        <PlusIcon aria-hidden="true" />
      </Button>

      <Button
        type="button"
        variant="ghost"
        size="sm"
        disabled={composer.isBusy}
        onclick={() => canvasRef?.resetZoomAndPan()}
      >
        {m.tools_erase_zoom_fit_action()}
      </Button>
    </div>
  {/snippet}

  {#snippet sidebar()}
    <ThumbnailComposerSidebar
      snapshot={composer.snapshot}
      aiPrompt={composer.aiPrompt}
      hasVlmModel={composer.hasVlmModel}
      hasGenerativeModel={composer.hasGenerativeModel}
      hasInpaintModel={composer.hasInpaintModel}
      hasRemoveBgModel={composer.hasRemoveBgModel}
      maskCoverage={composer.maskCoverage}
      activeOperation={composer.activeOperation}
      isBusy={composer.isBusy}
      cancelling={composer.cancelling}
      operationError={composer.operationError}
      aiEditNotice={composer.aiEditNotice}
      exportFormat={composer.exportFormat}
      exportSizeEval={composer.exportSizeEval}
      isExporting={composer.isExporting}
      onAiPromptChange={(value: string) => {
        composer.aiPrompt = value;
      }}
      onRunAiEdit={() => void handleRunAiEdit()}
      onDeleteObject={() => void handleDeleteObject()}
      onCancelOperation={() => void composer.cancelActiveOperation()}
      onAspectRatioChange={composer.setAspectRatio}
      onTemplateChange={composer.setTemplate}
      onHeadlineChange={composer.updateHeadline}
      onFaceLayerChange={composer.updateFaceLayer}
      onToggleSubject={composer.toggleSubjectLayer}
      onRunRemoveBg={() => void composer.runRemoveBg("background")}
      onReplaceFace={() => void composer.replaceFaceFile()}
      onColorGradeChange={composer.setColorGrade}
      onColorAdjustmentsChange={composer.updateColorAdjustments}
      onExportFormatChange={composer.setExportFormat}
      onOptimizeAsJpeg={() => void handleSaveFile(true)}
      onOpenModelSettings={handleOpenModelSettings}
    />
  {/snippet}
</ToolProcessLayout>

<ThumbnailVideoTitleDialog
  bind:open={composer.titlesDialogOpen}
  titles={composer.titles}
  loading={composer.isGeneratingTitles}
  error={composer.titlesError}
  hasSession={Boolean(sessionId)}
  copiedIndex={composer.copiedTitleIndex}
  onRegenerate={() => void composer.generateTitles()}
  onCopy={(idx: number) => void composer.copyGeneratedTitle(idx)}
  onApplyHeadline={composer.applyGeneratedTitle}
/>

<Dialog.Root bind:open={confirmDiscardOpen}>
  <Dialog.Content class="max-w-md">
    <Dialog.Header>
      <Dialog.Title>{m.tools_thumbnail_unsaved_title()}</Dialog.Title>
      <Dialog.Description>
        {m.tools_thumbnail_unsaved_body()}
      </Dialog.Description>
    </Dialog.Header>
    <Dialog.Footer>
      <Dialog.Close>
        {#snippet child({ props })}
          <Button type="button" variant="outline" size="sm" {...props}>
            {m.tools_thumbnail_unsaved_stay_action()}
          </Button>
        {/snippet}
      </Dialog.Close>
      <Button
        type="button"
        variant="destructive"
        size="sm"
        onclick={handleConfirmDiscard}
      >
        {m.tools_thumbnail_unsaved_discard_action()}
      </Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
