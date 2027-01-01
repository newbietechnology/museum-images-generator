<script lang="ts">
  import ThumbnailComposer from "$lib/components/thumbnail/ThumbnailComposer.svelte";
  import ThumbnailResultGrid from "$lib/components/thumbnail/ThumbnailResultGrid.svelte";
  import ThumbnailStepper from "$lib/components/thumbnail/ThumbnailStepper.svelte";
  import ToolProcessLayout from "$lib/components/workspace/ToolProcessLayout.svelte";
  import { useThumbnailWorkspace } from "$lib/hooks/useThumbnailWorkspace.svelte";
  import * as m from "$lib/paraglide/messages";

  const workspace = useThumbnailWorkspace();
</script>

<svelte:head>
  <title>{m.tools_thumbnail_page_title()} — {m.common_head_title()}</title>
</svelte:head>

{#if workspace.flowStep === "edit" && workspace.editingItem}
  <ThumbnailComposer
    item={workspace.editingItem}
    sessionId={workspace.sessionId}
    uploadedFace={workspace.faceFile}
    onBack={workspace.closeEditor}
    onResultUpdated={workspace.updateEditedResultItem}
  />
{:else}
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
          onEdit={workspace.openEditor}
          onStartOver={workspace.startOver}
          onRevealPath={workspace.revealSavedPath}
        />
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
{/if}
