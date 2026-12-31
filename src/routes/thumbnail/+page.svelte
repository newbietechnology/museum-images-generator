<script lang="ts">
  import ArrowLeftIcon from "@lucide/svelte/icons/arrow-left";
  import DownloadIcon from "@lucide/svelte/icons/download";
  import ThumbnailResultGrid from "$lib/components/thumbnail/ThumbnailResultGrid.svelte";
  import ThumbnailStepper from "$lib/components/thumbnail/ThumbnailStepper.svelte";
  import ThumbnailTemplatePicker from "$lib/components/thumbnail/ThumbnailTemplatePicker.svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import ToolProcessLayout from "$lib/components/workspace/ToolProcessLayout.svelte";
  import { useThumbnailWorkspace } from "$lib/hooks/useThumbnailWorkspace.svelte";
  import * as m from "$lib/paraglide/messages";
  import type {
    ThumbnailAspectRatio,
    ThumbnailTemplateId,
  } from "$lib/types/thumbnail";
  import { getDefaultTemplateForRatio } from "$lib/utils/thumbnail";

  const workspace = useThumbnailWorkspace();

  let previewAspectRatio = $state<ThumbnailAspectRatio>("16:9");
  let previewTemplateId = $state<ThumbnailTemplateId>("classic_hook");

  function handleAspectRatioChange(ratio: ThumbnailAspectRatio): void {
    previewAspectRatio = ratio;
    previewTemplateId = getDefaultTemplateForRatio(ratio).id;
  }

  function handleOpenEdit(itemId: string): void {
    const target = workspace.results.find((item) => item.id === itemId);
    if (target) {
      previewAspectRatio = target.aspect_ratio;
      previewTemplateId =
        target.template_id ?? getDefaultTemplateForRatio(target.aspect_ratio).id;
    }
    workspace.openEditor(itemId);
  }
</script>

<svelte:head>
  <title>{m.tools_thumbnail_page_title()} — {m.common_head_title()}</title>
</svelte:head>

<ToolProcessLayout title={m.tools_thumbnail_page_title()}>
  <div class="h-full w-full overflow-y-auto bg-background text-foreground">
    {#if workspace.flowStep === "result"}
      <ThumbnailResultGrid
        results={workspace.results}
        usedVlmFallback={workspace.usedVlmFallback}
        savingItemId={workspace.savingItemId}
        isSavingAll={workspace.isSavingAll}
        lastSaveResult={workspace.lastSaveResult}
        saveError={workspace.saveError}
        onSave={workspace.saveResultItem}
        onSaveAll={workspace.saveAllResults}
        onEdit={handleOpenEdit}
        onStartOver={workspace.startOver}
        onRevealPath={workspace.revealSavedPath}
      />
    {:else if workspace.flowStep === "edit" && workspace.editingItem}
      {@const item = workspace.editingItem}
      <div
        data-testid="thumbnail-edit-handoff"
        class="mx-auto flex w-full max-w-5xl flex-col gap-5 px-4 py-6 sm:px-6"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            onclick={workspace.closeEditor}
          >
            <ArrowLeftIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.tools_thumbnail_edit_back_results()}</span>
          </Button>

          <Button
            type="button"
            variant="default"
            size="sm"
            disabled={workspace.savingItemId !== null}
            onclick={() => workspace.saveResultItem(item)}
          >
            <DownloadIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.tools_thumbnail_save_action()}</span>
          </Button>
        </div>

        <div class="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,1fr)_21rem]">
          <Card.Root class="overflow-hidden pt-0">
            <div class="aspect-video w-full overflow-hidden bg-viewport">
              <img
                src={item.preview_src}
                alt={item.title}
                class="size-full object-contain"
              />
            </div>
            <Card.Header>
              <Card.Title class="text-base font-semibold">
                {item.title}
              </Card.Title>
              <Card.Description>
                {m.tools_thumbnail_edit_preview_hint()}
              </Card.Description>
            </Card.Header>
          </Card.Root>

          <Card.Root>
            <Card.Content class="pt-4">
              <ThumbnailTemplatePicker
                aspectRatio={previewAspectRatio}
                selectedTemplateId={previewTemplateId}
                onAspectRatioChange={handleAspectRatioChange}
                onTemplateChange={(id: ThumbnailTemplateId) => {
                  previewTemplateId = id;
                }}
              />
            </Card.Content>
          </Card.Root>
        </div>
      </div>
    {:else}
      <ThumbnailStepper
        step={workspace.wizardStep}
        url={workspace.urlInput}
        urlTouched={workspace.urlTouched}
        urlValidation={workspace.urlValidation}
        isFetchingMetadata={workspace.isFetchingMetadata}
        metadata={workspace.metadata}
        metadataError={workspace.metadataError}
        downloadingQuality={workspace.downloadingQuality}
        officialSavedPath={workspace.officialSavedPath}
        officialError={workspace.officialError}
        faceFile={workspace.faceFile}
        faceSkippedCount={workspace.faceSkippedCount}
        hasRemoveBgModel={workspace.hasRemoveBgModel}
        instructions={workspace.instructions}
        outputCount={workspace.outputCount}
        hasVlmModel={workspace.hasVlmModel}
        activeJob={workspace.activeJob}
        analyzeStage={workspace.analyzeStage}
        cancelling={workspace.cancelling}
        jobError={workspace.jobError}
        emptyResultWarning={workspace.emptyResultWarning}
        onSelectStep={workspace.goToStep}
        onUrlChange={workspace.setUrl}
        onUrlBlur={workspace.markUrlTouched}
        onFetchMetadata={workspace.fetchVideoMetadata}
        onContinueFromUrl={workspace.continueFromUrl}
        onDownloadOfficial={workspace.downloadOfficialThumbnail}
        onRevealPath={workspace.revealSavedPath}
        onFaceFilesSelected={workspace.selectFaceFiles}
        onClearFace={workspace.clearFaceFile}
        onInstructionsChange={workspace.setInstructions}
        onOutputCountChange={workspace.setOutputCount}
        onGenerate={workspace.startGeneration}
        onCancelJob={workspace.cancelGeneration}
      />
    {/if}
  </div>
</ToolProcessLayout>
