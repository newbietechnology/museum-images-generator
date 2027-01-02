<script lang="ts">
  import EraserIcon from "@lucide/svelte/icons/eraser";
  import HandIcon from "@lucide/svelte/icons/hand";
  import MinusIcon from "@lucide/svelte/icons/minus";
  import MousePointer2Icon from "@lucide/svelte/icons/mouse-pointer-2";
  import PaintbrushIcon from "@lucide/svelte/icons/paintbrush";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import Redo2Icon from "@lucide/svelte/icons/redo-2";
  import ScissorsIcon from "@lucide/svelte/icons/scissors";
  import SparklesIcon from "@lucide/svelte/icons/sparkles";
  import SquareDashedIcon from "@lucide/svelte/icons/square-dashed";
  import Trash2Icon from "@lucide/svelte/icons/trash-2";
  import Undo2Icon from "@lucide/svelte/icons/undo-2";
  import { Button } from "$lib/components/ui/button/index.js";
  import { Separator } from "$lib/components/ui/separator/index.js";
  import * as m from "$lib/paraglide/messages";
  import type {
    ThumbnailComposerToolMode,
    ThumbnailSelectableObject,
  } from "$lib/types/thumbnail";
  import { cn } from "$lib/utils.js";
  import {
    MASK_BRUSH_MAX_PX,
    MASK_BRUSH_MIN_PX,
    clampBrushSize,
    stepBrushSize,
  } from "$lib/utils/maskEditor";
  import { evaluateEditSelectionActions } from "$lib/utils/thumbnail";

  interface Props {
    mode: ThumbnailComposerToolMode;
    selectedObject?: ThumbnailSelectableObject | null;
    brushSize: number;
    maskCoverage: number;
    canUndo?: boolean;
    canRedo?: boolean;
    hasInpaintModel: boolean;
    hasRemoveBgModel: boolean;
    busy?: boolean;
    disabled?: boolean;
    onModeChange: (mode: ThumbnailComposerToolMode) => void;
    onBrushSizeChange: (size: number) => void;
    onUndo: () => void;
    onRedo: () => void;
    onClearMask: () => void;
    onDeleteSelectedObject?: () => void;
    onDeleteObject: () => void;
    onRemoveBg: () => void;
    onOpenModelSettings?: () => void;
    class?: string;
  }

  let {
    mode,
    selectedObject = null,
    brushSize,
    maskCoverage,
    canUndo = false,
    canRedo = false,
    hasInpaintModel,
    hasRemoveBgModel,
    busy = false,
    disabled = false,
    onModeChange,
    onBrushSizeChange,
    onUndo,
    onRedo,
    onClearMask,
    onDeleteSelectedObject,
    onDeleteObject,
    onRemoveBg,
    onOpenModelSettings,
    class: className,
  }: Props = $props();

  const clampedSize = $derived(clampBrushSize(brushSize));
  const isMinBrush = $derived(clampedSize <= MASK_BRUSH_MIN_PX);
  const isMaxBrush = $derived(clampedSize >= MASK_BRUSH_MAX_PX);
  const hasMask = $derived(Number.isFinite(maskCoverage) && maskCoverage > 0);
  const isControlsDisabled = $derived(disabled || busy);
  const isBrushSizingDisabled = $derived(
    isControlsDisabled ||
      mode === "select" ||
      mode === "hand" ||
      mode === "marquee",
  );

  const actionState = $derived(
    evaluateEditSelectionActions({
      maskCoverage,
      hasInpaintModel,
      hasRemoveBgModel,
      busy: disabled || busy,
    }),
  );

  const deleteHintText = $derived.by(() => {
    if (actionState.deleteDisabledReason === "model_missing") {
      return m.tools_thumbnail_model_missing_hint({ model: "LaMa / MI-GAN" });
    }
    if (actionState.deleteDisabledReason === "empty_mask") {
      return m.tools_thumbnail_delete_empty_hint();
    }
    return null;
  });

  const removeBgHintText = $derived(
    actionState.removeBgDisabledReason === "model_missing"
      ? m.tools_thumbnail_model_missing_hint({ model: "BiRefNet-lite" })
      : null,
  );

  const hasMissingModel = $derived(
    actionState.deleteDisabledReason === "model_missing" ||
      actionState.removeBgDisabledReason === "model_missing",
  );

  function handleRangeInput(
    event: Event & { currentTarget: HTMLInputElement },
  ): void {
    onBrushSizeChange(clampBrushSize(Number(event.currentTarget.value)));
  }
</script>

<div class={cn("flex flex-col items-center gap-1.5", className)}>
  <div
    role="toolbar"
    aria-label={m.tools_erase_toolbar_aria()}
    class="border-border bg-card/95 flex flex-wrap items-center gap-2 rounded-xl border px-2.5 py-1.5 shadow-sm backdrop-blur-xs"
  >
    <div
      role="group"
      aria-label={m.tools_thumbnail_selection_tools_aria()}
      class="bg-muted flex items-center gap-1 rounded-lg p-0.5"
    >
      <button
        type="button"
        aria-pressed={mode === "select"}
        disabled={isControlsDisabled}
        onclick={() => onModeChange("select")}
        class={cn(
          "inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
          mode === "select"
            ? "bg-background text-foreground shadow-xs"
            : "text-muted-foreground hover:text-foreground",
        )}
      >
        <MousePointer2Icon class="size-3.5 shrink-0" aria-hidden="true" />
        <span>{m.tools_thumbnail_select_object_label()}</span>
        <kbd
          aria-hidden="true"
          class="bg-muted text-muted-foreground rounded px-1 py-0.5 text-[10px] leading-none font-medium"
        >
          V
        </kbd>
      </button>

      <button
        type="button"
        aria-pressed={mode === "brush"}
        disabled={isControlsDisabled}
        onclick={() => onModeChange("brush")}
        class={cn(
          "inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
          mode === "brush"
            ? "bg-background text-foreground shadow-xs"
            : "text-muted-foreground hover:text-foreground",
        )}
      >
        <PaintbrushIcon class="size-3.5 shrink-0" aria-hidden="true" />
        <span>{m.tools_thumbnail_brush_label()}</span>
        <kbd
          aria-hidden="true"
          class="bg-muted text-muted-foreground rounded px-1 py-0.5 text-[10px] leading-none font-medium"
        >
          B
        </kbd>
      </button>

      <button
        type="button"
        aria-pressed={mode === "marquee"}
        disabled={isControlsDisabled}
        onclick={() => onModeChange("marquee")}
        class={cn(
          "inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
          mode === "marquee"
            ? "bg-background text-foreground shadow-xs"
            : "text-muted-foreground hover:text-foreground",
        )}
      >
        <SquareDashedIcon class="size-3.5 shrink-0" aria-hidden="true" />
        <span>{m.tools_thumbnail_select_area_label()}</span>
        <kbd
          aria-hidden="true"
          class="bg-muted text-muted-foreground rounded px-1 py-0.5 text-[10px] leading-none font-medium"
        >
          M
        </kbd>
      </button>

      <button
        type="button"
        aria-pressed={mode === "eraser"}
        disabled={isControlsDisabled}
        onclick={() => onModeChange("eraser")}
        class={cn(
          "inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
          mode === "eraser"
            ? "bg-background text-foreground shadow-xs"
            : "text-muted-foreground hover:text-foreground",
        )}
      >
        <EraserIcon class="size-3.5 shrink-0" aria-hidden="true" />
        <span>{m.tools_thumbnail_eraser_label()}</span>
        <kbd
          aria-hidden="true"
          class="bg-muted text-muted-foreground rounded px-1 py-0.5 text-[10px] leading-none font-medium"
        >
          E
        </kbd>
      </button>

      <button
        type="button"
        aria-pressed={mode === "hand"}
        disabled={isControlsDisabled}
        onclick={() => onModeChange("hand")}
        class={cn(
          "inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
          mode === "hand"
            ? "bg-background text-foreground shadow-xs"
            : "text-muted-foreground hover:text-foreground",
        )}
      >
        <HandIcon class="size-3.5 shrink-0" aria-hidden="true" />
        <span>{m.tools_thumbnail_hand_label()}</span>
        <kbd
          aria-hidden="true"
          class="bg-muted text-muted-foreground rounded px-1 py-0.5 text-[10px] leading-none font-medium"
        >
          H
        </kbd>
      </button>
    </div>

    <Separator orientation="vertical" class="h-5" />

    <div
      role="group"
      aria-label={m.tools_thumbnail_selection_actions_aria()}
      class="flex items-center gap-1.5"
    >
      {#if mode === "select" && selectedObject && onDeleteSelectedObject}
        <Button
          type="button"
          variant="destructive"
          size="sm"
          disabled={isControlsDisabled}
          onclick={onDeleteSelectedObject}
        >
          <Trash2Icon class="size-3.5" aria-hidden="true" />
          <span>{m.tools_thumbnail_delete_selected_action()}</span>
        </Button>
      {/if}

      <Button
        type="button"
        variant="secondary"
        size="sm"
        disabled={!actionState.canDeleteObject}
        aria-describedby={deleteHintText
          ? "thumbnail-delete-object-hint"
          : undefined}
        onclick={onDeleteObject}
      >
        <SparklesIcon class="size-3.5" aria-hidden="true" />
        <span>{m.tools_thumbnail_delete_object_action()}</span>
      </Button>

      <Button
        type="button"
        variant="secondary"
        size="sm"
        disabled={!actionState.canRemoveBg}
        aria-describedby={removeBgHintText
          ? "thumbnail-remove-bg-hint"
          : undefined}
        onclick={onRemoveBg}
      >
        <ScissorsIcon class="size-3.5" aria-hidden="true" />
        <span>{m.tools_thumbnail_remove_bg_action()}</span>
      </Button>
    </div>

    <Separator orientation="vertical" class="h-5" />

    <div class="flex items-center gap-1">
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={m.tools_erase_brush_decrease_aria()}
        disabled={isBrushSizingDisabled || isMinBrush}
        onclick={() =>
          onBrushSizeChange(stepBrushSize(clampedSize, "decrease"))}
      >
        <MinusIcon class="size-3.5" aria-hidden="true" />
      </Button>

      <input
        type="range"
        min={MASK_BRUSH_MIN_PX}
        max={MASK_BRUSH_MAX_PX}
        value={clampedSize}
        disabled={isBrushSizingDisabled}
        aria-label={m.tools_erase_brush_size_label()}
        oninput={handleRangeInput}
        class="accent-primary h-1.5 w-20 cursor-pointer disabled:cursor-not-allowed disabled:opacity-50"
      />

      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={m.tools_erase_brush_increase_aria()}
        disabled={isBrushSizingDisabled || isMaxBrush}
        onclick={() =>
          onBrushSizeChange(stepBrushSize(clampedSize, "increase"))}
      >
        <PlusIcon class="size-3.5" aria-hidden="true" />
      </Button>

      <span class="text-muted-foreground w-12 text-right text-xs tabular-nums">
        {clampedSize} px
      </span>
    </div>

    <Separator orientation="vertical" class="h-5" />

    <div class="flex items-center gap-0.5">
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={m.tools_erase_undo_aria()}
        disabled={isControlsDisabled || !canUndo}
        onclick={onUndo}
      >
        <Undo2Icon class="size-3.5" aria-hidden="true" />
      </Button>

      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={m.tools_erase_redo_aria()}
        disabled={isControlsDisabled || !canRedo}
        onclick={onRedo}
      >
        <Redo2Icon class="size-3.5" aria-hidden="true" />
      </Button>

      <Button
        type="button"
        variant="ghost"
        size="sm"
        disabled={isControlsDisabled || !hasMask}
        onclick={onClearMask}
      >
        <Trash2Icon class="size-3.5" aria-hidden="true" />
        <span>{m.tools_erase_clear_mask_action()}</span>
      </Button>
    </div>
  </div>

  {#if deleteHintText || removeBgHintText}
    <div
      class="text-muted-foreground flex flex-wrap items-center justify-center gap-x-3 gap-y-1 text-xs"
    >
      {#if deleteHintText}
        <span id="thumbnail-delete-object-hint">{deleteHintText}</span>
      {/if}
      {#if removeBgHintText}
        <span id="thumbnail-remove-bg-hint">{removeBgHintText}</span>
      {/if}
      {#if hasMissingModel && onOpenModelSettings}
        <Button
          type="button"
          variant="link"
          size="sm"
          class="h-auto p-0 text-xs"
          onclick={onOpenModelSettings}
        >
          {m.common_state_model_settings_action()}
        </Button>
      {/if}
    </div>
  {/if}
</div>
