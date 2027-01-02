<script lang="ts">
  import { resolve } from "$app/paths";
  import ArrowLeftIcon from "@lucide/svelte/icons/arrow-left";
  import CameraIcon from "@lucide/svelte/icons/camera";
  import InfoIcon from "@lucide/svelte/icons/info";
  import MinusIcon from "@lucide/svelte/icons/minus";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import SettingsIcon from "@lucide/svelte/icons/settings";
  import SparklesIcon from "@lucide/svelte/icons/sparkles";
  import UserCheckIcon from "@lucide/svelte/icons/user-check";
  import VideoIcon from "@lucide/svelte/icons/video";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import * as m from "$lib/paraglide/messages";
  import {
    THUMBNAIL_MAX_COUNT,
    THUMBNAIL_MIN_COUNT,
    type LocalVideoSession,
    type ThumbnailFaceFile,
    type YtMetadata,
  } from "$lib/types/thumbnail";
  import { cn } from "$lib/utils.js";

  interface Props {
    instructions: string;
    outputCount: number;
    hasVlmModel: boolean;
    metadata: YtMetadata | null;
    localVideo?: LocalVideoSession | null;
    timelineTakeCount?: number;
    faceFile: ThumbnailFaceFile | null;
    disabled?: boolean;
    onInstructionsChange: (value: string) => void;
    onOutputCountChange: (count: number) => void;
    onBack: () => void;
    onGenerate: () => void | Promise<unknown>;
    class?: string;
  }

  let {
    instructions,
    outputCount,
    hasVlmModel,
    metadata,
    localVideo = null,
    timelineTakeCount = 0,
    faceFile,
    disabled = false,
    onInstructionsChange,
    onOutputCountChange,
    onBack,
    onGenerate,
    class: className,
  }: Props = $props();

  const canDecrease = $derived(!disabled && outputCount > THUMBNAIL_MIN_COUNT);
  const canIncrease = $derived(!disabled && outputCount < THUMBNAIL_MAX_COUNT);

  function handleSubmit(event: SubmitEvent): void {
    event.preventDefault();
    if (!disabled) {
      void onGenerate();
    }
  }
</script>

<Card.Root class={cn("w-full max-w-2xl", className)}>
  <Card.Header>
    <Card.Title class="text-base font-semibold">
      {m.tools_thumbnail_instructions_title()}
    </Card.Title>
  </Card.Header>

  <form onsubmit={handleSubmit} class="flex flex-col gap-4">
    <Card.Content class="flex flex-col gap-4">
      {#if metadata || localVideo || timelineTakeCount > 0 || faceFile}
        <div class="flex flex-wrap items-center gap-2 text-xs">
          {#if localVideo || metadata}
            <span
              class="inline-flex max-w-full items-center gap-1.5 rounded-full border border-border bg-muted px-2.5 py-1 font-medium text-foreground"
            >
              <VideoIcon class="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
              <span class="truncate">{localVideo ? localVideo.file_name : metadata?.title}</span>
            </span>
          {/if}
          {#if timelineTakeCount > 0}
            <span
              class="inline-flex max-w-full items-center gap-1.5 rounded-full border border-border bg-muted px-2.5 py-1 font-medium text-foreground tabular-nums"
            >
              <CameraIcon class="size-3.5 shrink-0 text-primary" aria-hidden="true" />
              <span>{m.tools_thumbnail_timeline_takes_badge({ count: timelineTakeCount })}</span>
            </span>
          {/if}
          {#if faceFile}
            <span
              class="inline-flex max-w-full items-center gap-1.5 rounded-full border border-border bg-muted px-2.5 py-1 font-medium text-foreground"
            >
              <UserCheckIcon class="size-3.5 shrink-0 text-primary" aria-hidden="true" />
              <span class="truncate">{faceFile.name}</span>
            </span>
          {/if}
        </div>
      {/if}

      {#if !hasVlmModel}
        <div
          role="note"
          data-testid="thumbnail-vlm-fallback-banner"
          class="flex flex-wrap items-center justify-between gap-2.5 rounded-lg border border-info/30 bg-info-subtle px-3 py-2.5 text-xs text-info-subtle-foreground"
        >
          <span class="flex min-w-0 flex-1 items-start gap-2">
            <InfoIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
            <span>{m.tools_thumbnail_vlm_fallback_hint()}</span>
          </span>
          <Button
            href={`${resolve("/settings")}#models`}
            variant="outline"
            size="xs"
            class="border-info/30 bg-card/80 text-info-subtle-foreground hover:bg-card"
          >
            <SettingsIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.common_state_model_settings_action()}</span>
          </Button>
        </div>
      {/if}

      <div class="flex flex-col gap-1.5">
        <label
          for="thumbnail-custom-instructions"
          class="text-xs font-medium text-foreground"
        >
          {m.tools_thumbnail_instructions_title()}
        </label>
        <textarea
          id="thumbnail-custom-instructions"
          rows={4}
          value={instructions}
          {disabled}
          placeholder={m.tools_thumbnail_instructions_placeholder()}
          oninput={(event) => onInstructionsChange(event.currentTarget.value)}
          class="w-full resize-y rounded-xl border border-input bg-background px-3 py-2.5 text-sm text-foreground transition-colors outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50"
        ></textarea>
      </div>

      <div class="flex flex-col gap-2 rounded-xl border border-border bg-muted/30 p-3.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-col gap-0.5">
            <label
              for="thumbnail-output-count-range"
              class="text-xs font-semibold text-foreground"
            >
              {m.tools_thumbnail_count_label()}
            </label>
            <span class="text-xs text-muted-foreground">
              {m.tools_thumbnail_count_hint()}
            </span>
          </div>

          <div class="flex items-center gap-1.5">
            <Button
              type="button"
              variant="outline"
              size="icon-sm"
              disabled={!canDecrease}
              aria-label={m.tools_thumbnail_count_decrease_aria()}
              onclick={() => onOutputCountChange(outputCount - 1)}
            >
              <MinusIcon aria-hidden="true" />
            </Button>
            <span
              data-testid="thumbnail-output-count-value"
              class="min-w-8 text-center text-sm font-semibold text-foreground tabular-nums"
            >
              {outputCount}
            </span>
            <Button
              type="button"
              variant="outline"
              size="icon-sm"
              disabled={!canIncrease}
              aria-label={m.tools_thumbnail_count_increase_aria()}
              onclick={() => onOutputCountChange(outputCount + 1)}
            >
              <PlusIcon aria-hidden="true" />
            </Button>
          </div>
        </div>

        <input
          id="thumbnail-output-count-range"
          type="range"
          min={THUMBNAIL_MIN_COUNT}
          max={THUMBNAIL_MAX_COUNT}
          step={1}
          value={outputCount}
          {disabled}
          oninput={(event) =>
            onOutputCountChange(Number(event.currentTarget.value))}
          class="h-2 w-full cursor-pointer accent-primary disabled:cursor-not-allowed disabled:opacity-50"
        />

        <div class="flex items-center justify-between text-[11px] text-muted-foreground tabular-nums">
          <span>{THUMBNAIL_MIN_COUNT}</span>
          <span>{THUMBNAIL_MAX_COUNT}</span>
        </div>
      </div>
    </Card.Content>

    <Card.Footer class="flex items-center justify-between gap-2">
      <Button
        type="button"
        variant="outline"
        size="lg"
        {disabled}
        onclick={onBack}
      >
        <ArrowLeftIcon data-icon="inline-start" aria-hidden="true" />
        <span>{m.tools_thumbnail_back_action()}</span>
      </Button>

      <Button type="submit" variant="default" size="lg" {disabled}>
        <SparklesIcon data-icon="inline-start" aria-hidden="true" />
        <span>{m.tools_thumbnail_generate_action()}</span>
      </Button>
    </Card.Footer>
  </form>
</Card.Root>
