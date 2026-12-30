<script lang="ts">
  import CheckIcon from "@lucide/svelte/icons/check";
  import * as m from "$lib/paraglide/messages";
  import {
    THUMBNAIL_WIZARD_STEPS,
    type ThumbnailWizardStep,
  } from "$lib/types/thumbnail";
  import { cn } from "$lib/utils.js";
  import { getThumbnailWizardStepIndex } from "$lib/utils/thumbnail";

  interface Props {
    currentStep: ThumbnailWizardStep;
    disabled?: boolean;
    onSelectStep?: (step: ThumbnailWizardStep) => void;
    class?: string;
  }

  let {
    currentStep,
    disabled = false,
    onSelectStep,
    class: className,
  }: Props = $props();

  const currentIndex = $derived(getThumbnailWizardStepIndex(currentStep));

  function getStepLabel(step: ThumbnailWizardStep): string {
    switch (step) {
      case "url":
        return m.tools_thumbnail_step_url_label();
      case "face":
        return m.tools_thumbnail_step_face_label();
      case "instructions":
        return m.tools_thumbnail_step_instructions_label();
      case "analyzing":
        return m.tools_thumbnail_step_analyzing_label();
    }
  }
</script>

<nav
  aria-label={m.tools_thumbnail_stepper_aria()}
  class={cn("w-full max-w-2xl", className)}
>
  <ol class="flex items-center justify-between gap-2">
    {#each THUMBNAIL_WIZARD_STEPS as step, index (step)}
      {@const isCurrent = index === currentIndex}
      {@const isCompleted = index < currentIndex}
      {@const isInteractive =
        !disabled && isCompleted && typeof onSelectStep === "function"}

      <li class="flex min-w-0 flex-1 items-center gap-2 last:flex-none">
        <button
          type="button"
          aria-current={isCurrent ? "step" : undefined}
          disabled={!isInteractive}
          onclick={() => {
            if (isInteractive) {
              onSelectStep?.(step);
            }
          }}
          class={cn(
            "group flex shrink-0 items-center gap-2 rounded-lg px-2 py-1 text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
            isInteractive
              ? "cursor-pointer hover:bg-muted"
              : "cursor-default",
          )}
        >
          <span
            aria-hidden="true"
            class={cn(
              "flex size-7 shrink-0 items-center justify-center rounded-full border text-xs font-semibold tabular-nums transition-colors",
              isCurrent
                ? "border-primary bg-primary text-primary-foreground shadow-xs"
                : isCompleted
                  ? "border-primary/40 bg-primary/10 text-primary"
                  : "border-border bg-muted text-muted-foreground",
            )}
          >
            {#if isCompleted}
              <CheckIcon class="size-3.5" />
            {:else}
              {index + 1}
            {/if}
          </span>
          <span
            class={cn(
              "text-xs font-medium whitespace-nowrap",
              isCurrent
                ? "text-foreground font-semibold"
                : isCompleted
                  ? "text-foreground/85"
                  : "text-muted-foreground",
            )}
          >
            {getStepLabel(step)}
          </span>
        </button>

        {#if index < THUMBNAIL_WIZARD_STEPS.length - 1}
          <span
            aria-hidden="true"
            class={cn(
              "h-px min-w-4 flex-1 transition-colors",
              isCompleted ? "bg-primary/50" : "bg-border",
            )}
          ></span>
        {/if}
      </li>
    {/each}
  </ol>
</nav>
