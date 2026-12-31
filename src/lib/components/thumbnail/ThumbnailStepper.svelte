<script lang="ts">
  import StepAnalyzing from "$lib/components/thumbnail/StepAnalyzing.svelte";
  import StepCustomFace from "$lib/components/thumbnail/StepCustomFace.svelte";
  import StepInstructions from "$lib/components/thumbnail/StepInstructions.svelte";
  import StepUrlInput from "$lib/components/thumbnail/StepUrlInput.svelte";
  import ThumbnailStepperHeader from "$lib/components/thumbnail/ThumbnailStepperHeader.svelte";
  import type { IpcError, JobProgressEvent } from "$lib/types/ipc";
  import type {
    ThumbnailAnalyzeStage,
    ThumbnailFaceFile,
    ThumbnailWizardStep,
    YoutubeUrlValidationResult,
    YtMetadata,
    YtThumbnailQuality,
  } from "$lib/types/thumbnail";
  import type { WorkspaceSelectedFiles } from "$lib/types/workspace";
  import { cn } from "$lib/utils.js";

  interface Props {
    step: ThumbnailWizardStep;
    url: string;
    urlTouched: boolean;
    urlValidation: YoutubeUrlValidationResult;
    isFetchingMetadata: boolean;
    metadata: YtMetadata | null;
    metadataError: IpcError | null;
    downloadingQuality: YtThumbnailQuality | null;
    officialSavedPath: string | null;
    officialError: IpcError | null;
    faceFile: ThumbnailFaceFile | null;
    faceSkippedCount: number;
    hasRemoveBgModel: boolean;
    instructions: string;
    outputCount: number;
    hasVlmModel: boolean;
    activeJob: JobProgressEvent | undefined;
    analyzeStage: ThumbnailAnalyzeStage | null;
    cancelling: boolean;
    jobError: IpcError | null;
    emptyResultWarning: boolean;
    onSelectStep: (step: ThumbnailWizardStep) => void;
    onUrlChange: (value: string) => void;
    onUrlBlur: () => void;
    onFetchMetadata: () => void | Promise<unknown>;
    onContinueFromUrl: () => void | Promise<unknown>;
    onDownloadOfficial: (quality: YtThumbnailQuality) => void | Promise<unknown>;
    onRevealPath?: (path: string) => void | Promise<unknown>;
    onFaceFilesSelected: (result: WorkspaceSelectedFiles) => void;
    onClearFace: () => void;
    onInstructionsChange: (value: string) => void;
    onOutputCountChange: (count: number) => void;
    onGenerate: () => void | Promise<unknown>;
    onCancelJob: () => void | Promise<void>;
    class?: string;
  }

  let {
    step,
    url,
    urlTouched,
    urlValidation,
    isFetchingMetadata,
    metadata,
    metadataError,
    downloadingQuality,
    officialSavedPath,
    officialError,
    faceFile,
    faceSkippedCount,
    hasRemoveBgModel,
    instructions,
    outputCount,
    hasVlmModel,
    activeJob,
    analyzeStage,
    cancelling,
    jobError,
    emptyResultWarning,
    onSelectStep,
    onUrlChange,
    onUrlBlur,
    onFetchMetadata,
    onContinueFromUrl,
    onDownloadOfficial,
    onRevealPath,
    onFaceFilesSelected,
    onClearFace,
    onInstructionsChange,
    onOutputCountChange,
    onGenerate,
    onCancelJob,
    class: className,
  }: Props = $props();

  const isHeaderDisabled = $derived(
    step === "analyzing" && !jobError && !emptyResultWarning,
  );
</script>

<div
  class={cn(
    "mx-auto flex w-full max-w-4xl flex-col items-center gap-6 px-4 py-6 sm:px-6",
    className,
  )}
>
  <ThumbnailStepperHeader
    currentStep={step}
    disabled={isHeaderDisabled}
    {onSelectStep}
  />

  {#if step === "url"}
    <StepUrlInput
      {url}
      {urlTouched}
      {urlValidation}
      {isFetchingMetadata}
      {metadata}
      {metadataError}
      {downloadingQuality}
      {officialSavedPath}
      {officialError}
      {onUrlChange}
      {onUrlBlur}
      onFetch={onFetchMetadata}
      onContinue={onContinueFromUrl}
      {onDownloadOfficial}
      {onRevealPath}
    />
  {:else if step === "face"}
    <StepCustomFace
      {faceFile}
      skippedCount={faceSkippedCount}
      {hasRemoveBgModel}
      onFilesSelected={onFaceFilesSelected}
      {onClearFace}
      onBack={() => onSelectStep("url")}
      onContinue={() => onSelectStep("instructions")}
    />
  {:else if step === "instructions"}
    <StepInstructions
      {instructions}
      {outputCount}
      {hasVlmModel}
      {metadata}
      {faceFile}
      {onInstructionsChange}
      {onOutputCountChange}
      onBack={() => onSelectStep("face")}
      {onGenerate}
    />
  {:else}
    <StepAnalyzing
      job={activeJob}
      stage={analyzeStage}
      {cancelling}
      {jobError}
      {emptyResultWarning}
      onCancel={onCancelJob}
      onRetry={onGenerate}
      onBack={() => onSelectStep("instructions")}
    />
  {/if}
</div>
