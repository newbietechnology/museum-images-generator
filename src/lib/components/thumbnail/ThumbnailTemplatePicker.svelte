<script lang="ts">
  import MonitorIcon from "@lucide/svelte/icons/monitor";
  import SmartphoneIcon from "@lucide/svelte/icons/smartphone";
  import * as m from "$lib/paraglide/messages";
  import {
    THUMBNAIL_DIMENSIONS,
    type ThumbnailAspectRatio,
    type ThumbnailTemplateId,
  } from "$lib/types/thumbnail";
  import { cn } from "$lib/utils.js";
  import { getThumbnailTemplates } from "$lib/utils/thumbnail";

  interface Props {
    aspectRatio: ThumbnailAspectRatio;
    selectedTemplateId: ThumbnailTemplateId;
    disabled?: boolean;
    onAspectRatioChange: (ratio: ThumbnailAspectRatio) => void;
    onTemplateChange: (id: ThumbnailTemplateId) => void;
    class?: string;
  }

  let {
    aspectRatio,
    selectedTemplateId,
    disabled = false,
    onAspectRatioChange,
    onTemplateChange,
    class: className,
  }: Props = $props();

  const templates = $derived(getThumbnailTemplates(aspectRatio));

  function getTemplateLabel(id: ThumbnailTemplateId): string {
    switch (id) {
      case "classic_hook":
        return m.tools_thumbnail_template_classic_hook();
      case "face_reaction":
        return m.tools_thumbnail_template_face_reaction();
      case "minimal_bold":
        return m.tools_thumbnail_template_minimal_bold();
      case "split_comparison":
        return m.tools_thumbnail_template_split_comparison();
      case "reaction_focus":
        return m.tools_thumbnail_template_reaction_focus();
      case "shorts_spotlight":
        return m.tools_thumbnail_template_shorts_spotlight();
    }
  }
</script>

<div class={cn("flex flex-col gap-4", className)}>
  <div class="flex flex-col gap-2">
    <span class="text-foreground text-xs font-medium">
      {m.tools_thumbnail_aspect_ratio_label()}
    </span>

    <div
      role="group"
      aria-label={m.tools_thumbnail_aspect_ratio_label()}
      class="grid grid-cols-2 gap-2"
    >
      <button
        type="button"
        aria-pressed={aspectRatio === "16:9"}
        {disabled}
        onclick={() => onAspectRatioChange("16:9")}
        class={cn(
          "flex flex-col items-start gap-1 rounded-lg border px-3 py-2 text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
          aspectRatio === "16:9"
            ? "border-primary bg-primary/10 text-foreground"
            : "border-border bg-card text-muted-foreground hover:text-foreground hover:bg-muted/50",
        )}
      >
        <span class="flex items-center gap-1.5 text-xs font-semibold">
          <MonitorIcon class="size-3.5 shrink-0" aria-hidden="true" />
          <span>{m.tools_thumbnail_ratio_landscape_label()}</span>
        </span>
        <span class="text-muted-foreground text-[11px] tabular-nums">
          {THUMBNAIL_DIMENSIONS["16:9"].width}×{THUMBNAIL_DIMENSIONS["16:9"].height}
        </span>
      </button>

      <button
        type="button"
        aria-pressed={aspectRatio === "9:16"}
        {disabled}
        onclick={() => onAspectRatioChange("9:16")}
        class={cn(
          "flex flex-col items-start gap-1 rounded-lg border px-3 py-2 text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
          aspectRatio === "9:16"
            ? "border-primary bg-primary/10 text-foreground"
            : "border-border bg-card text-muted-foreground hover:text-foreground hover:bg-muted/50",
        )}
      >
        <span class="flex items-center gap-1.5 text-xs font-semibold">
          <SmartphoneIcon class="size-3.5 shrink-0" aria-hidden="true" />
          <span>{m.tools_thumbnail_ratio_shorts_label()}</span>
        </span>
        <span class="text-muted-foreground text-[11px] tabular-nums">
          {THUMBNAIL_DIMENSIONS["9:16"].width}×{THUMBNAIL_DIMENSIONS["9:16"].height}
        </span>
      </button>
    </div>
  </div>

  <div class="flex flex-col gap-2">
    <span class="text-foreground text-xs font-medium">
      {m.tools_thumbnail_template_label()}
    </span>

    <div
      role="group"
      aria-label={m.tools_thumbnail_template_label()}
      class="grid grid-cols-2 gap-2"
    >
      {#each templates as template (template.id)}
        {@const isSelected = template.id === selectedTemplateId}
        <button
          type="button"
          aria-pressed={isSelected}
          {disabled}
          onclick={() => onTemplateChange(template.id)}
          class={cn(
            "flex flex-col gap-2 rounded-lg border p-2 text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
            isSelected
              ? "border-primary bg-primary/10 text-foreground"
              : "border-border bg-card text-muted-foreground hover:text-foreground hover:bg-muted/50",
          )}
        >
          <div
            aria-hidden="true"
            class={cn(
              "border-border/80 bg-viewport relative w-full overflow-hidden rounded-sm border",
              template.aspectRatio === "16:9" ? "aspect-video" : "aspect-[9/16] max-h-24",
            )}
          >
            {#if template.splitDivider}
              <div
                class="bg-border/90 absolute top-0 bottom-0 left-1/2 w-px -translate-x-1/2"
              ></div>
            {/if}
            {#if template.focusRect}
              <div
                class="border-warning/70 bg-warning/10 absolute rounded-[2px] border border-dashed"
                style={`left:${template.focusRect.x * 100}%;top:${template.focusRect.y * 100}%;width:${template.focusRect.width * 100}%;height:${template.focusRect.height * 100}%;`}
              ></div>
            {/if}
            <div
              class="bg-primary/25 border-primary/50 absolute rounded-[2px] border"
              style={`left:${template.headlineRect.x * 100}%;top:${template.headlineRect.y * 100}%;width:${template.headlineRect.width * 100}%;height:${template.headlineRect.height * 100}%;`}
            ></div>
            <div
              class="bg-tool-icon-accent/30 border-tool-icon-accent/60 absolute rounded-full border"
              style={`left:${template.faceRect.x * 100}%;top:${template.faceRect.y * 100}%;width:${template.faceRect.width * 100}%;height:${template.faceRect.height * 100}%;`}
            ></div>
            {#if template.aspectRatio === "16:9"}
              <div
                class="bg-foreground/35 absolute right-1 bottom-1 h-1.5 w-3.5 rounded-[1px]"
              ></div>
            {/if}
          </div>

          <span class="truncate text-xs font-medium">
            {getTemplateLabel(template.id)}
          </span>
        </button>
      {/each}
    </div>
  </div>
</div>
