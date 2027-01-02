<script lang="ts">
  import StepAnalyzing from "$lib/components/thumbnail/StepAnalyzing.svelte";
  import StepCustomFace from "$lib/components/thumbnail/StepCustomFace.svelte";
  import StepInstructions from "$lib/components/thumbnail/StepInstructions.svelte";
  import StepVideoEdit from "$lib/components/thumbnail/StepVideoEdit.svelte";
  import ThumbnailStepperHeader from "$lib/components/thumbnail/ThumbnailStepperHeader.svelte";
  import type { IpcError, JobProgressEvent } from "$lib/types/ipc";
  import type {
    LocalVideoSession,
    ThumbnailAnalyzeStage,
    ThumbnailFaceFile,
    ThumbnailVideoSourceMode,
    ThumbnailWizardStep,
    TimelineTake,
    YoutubeUrlValidationResult,
    YtMetadata,
    YtThumbnailQuality,
  } from "$lib/types/thumbnail";
  import type { WorkspaceSelectedFiles } from "$lib/types/workspace";
  import { cn } from "$lib/utils.js";

  interface Props {
    step: ThumbnailWizardStep;
    sourceMode: ThumbnailVideoSourceMode;
    url: string;
    urlTouched: boolean;
    urlValidation: YoutubeUrlValidationResult;
    isFetchingMetadata: boolean;
    metadata: YtMetadata | null;
    metadataError: IpcError | null;
    downloadingQuality: YtThumbnailQuality | null;
    officialSavedPath: string | null;
    officialError: IpcError | null;
    localVideo: LocalVideoSession | null;
    localVideoPreviewSrc: string | null;
    isStagingLocalVideo: boolean;
    localVideoError: string | null;
    youtubeVideo: LocalVideoSession | null;
    youtubeVideoPreviewSrc: string | null;
    isDownloadingYoutubePreview: boolean;
    youtubePreviewProgress: number;
    youtubePreviewError: IpcError | null;
    timelineTakes: readonly TimelineTake[];
    isCapturingTake: boolean;
    continueGateWarning: string | null;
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
    onSourceModeChange: (mode: ThumbnailVideoSourceMode) => void;
    onUrlChange: (value: string) => void;
    onUrlBlur: () => void;
    onFetchMetadata: () => void | Promise<unknown>;
    onCancelYoutubePreview: () => void | Promise<unknown>;
    onRetryYoutubePreview: () => void | Promise<unknown>;
    onLocalVideoSelected: (result: WorkspaceSelectedFiles) => void | Promise<unknown>;
    onClearLocalVideo: () => void | Promise<unknown>;
    onCaptureTake: (timestampSec: number) => void | Promise<unknown>;
    onRemoveTake: (takeId: string) => void | Promise<unknown>;
    onContinueFromUrl: () => boolean | void | Promise<unknown>;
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
    sourceMode,
    url,
    urlTouched,
    urlValidation,
    isFetchingMetadata,
    metadata,
    metadataError,
    downloadingQuality,
    officialSavedPath,
    officialError,
    localVideo,
    localVideoPreviewSrc,
    isStagingLocalVideo,
    localVideoError,
    youtubeVideo,
    youtubeVideoPreviewSrc,
    isDownloadingYoutubePreview,
    youtubePreviewProgress,
    youtubePreviewError,
    timelineTakes,
    isCapturingTake,
    continueGateWarning,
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
    onSourceModeChange,
    onUrlChange,
    onUrlBlur,
    onFetchMetadata,
    onCancelYoutubePreview,
    onRetryYoutubePreview,
    onLocalVideoSelected,
    onClearLocalVideo,
    onCaptureTake,
    onRemoveTake,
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
    <StepVideoEdit
      {sourceMode}
      {url}
      {urlTouched}
      {urlValidation}
      {isFetchingMetadata}
      {metadata}
      {metadataError}
      {downloadingQuality}
      {officialSavedPath}
      {officialError}
      {localVideo}
      {localVideoPreviewSrc}
      {isStagingLocalVideo}
      {localVideoError}
      {youtubeVideo}
      {youtubeVideoPreviewSrc}
      {isDownloadingYoutubePreview}
      {youtubePreviewProgress}
      {youtubePreviewError}
      {timelineTakes}
      {isCapturingTake}
      {continueGateWarning}
      {onSourceModeChange}
      {onUrlChange}
      {onUrlBlur}
      onFetch={onFetchMetadata}
      {onCancelYoutubePreview}
      {onRetryYoutubePreview}
      {onLocalVideoSelected}
      {onClearLocalVideo}
      {onCaptureTake}
      {onRemoveTake}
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
      {localVideo}
      timelineTakeCount={timelineTakes.length}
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
