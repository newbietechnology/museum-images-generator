<script lang="ts">
  import EraserIcon from "@lucide/svelte/icons/eraser";
  import EyeIcon from "@lucide/svelte/icons/eye";
  import EyeOffIcon from "@lucide/svelte/icons/eye-off";
  import MinusIcon from "@lucide/svelte/icons/minus";
  import PaintbrushIcon from "@lucide/svelte/icons/paintbrush";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import Redo2Icon from "@lucide/svelte/icons/redo-2";
  import Trash2Icon from "@lucide/svelte/icons/trash-2";
  import Undo2Icon from "@lucide/svelte/icons/undo-2";
  import { Button } from "$lib/components/ui/button/index.js";
  import { Separator } from "$lib/components/ui/separator/index.js";
  import * as m from "$lib/paraglide/messages";
  import type { MaskToolMode } from "$lib/types/erase";
  import { cn } from "$lib/utils.js";
  import {
    MASK_BRUSH_MAX_PX,
    MASK_BRUSH_MIN_PX,
    clampBrushSize,
    stepBrushSize,
  } from "$lib/utils/maskEditor";

  interface Props {
    mode: MaskToolMode;
    brushSize: number;
    maskVisible?: boolean;
    canUndo?: boolean;
    canRedo?: boolean;
    hasMask?: boolean;
    disabled?: boolean;
    onModeChange: (mode: MaskToolMode) => void;
    onBrushSizeChange: (size: number) => void;
    onToggleMaskVisibility?: () => void;
    onUndo: () => void;
    onRedo: () => void;
    onClearMask: () => void;
    class?: string;
  }

  let {
    mode,
    brushSize,
    maskVisible = true,
    canUndo = false,
    canRedo = false,
    hasMask = false,
    disabled = false,
    onModeChange,
    onBrushSizeChange,
    onToggleMaskVisibility,
    onUndo,
    onRedo,
    onClearMask,
    class: className,
  }: Props = $props();

  const clampedSize = $derived(clampBrushSize(brushSize));
  const isMinBrush = $derived(clampedSize <= MASK_BRUSH_MIN_PX);
  const isMaxBrush = $derived(clampedSize >= MASK_BRUSH_MAX_PX);

  function handleRangeInput(event: Event & { currentTarget: HTMLInputElement }): void {
    onBrushSizeChange(clampBrushSize(Number(event.currentTarget.value)));
  }
</script>

<div
  role="toolbar"
  aria-label={m.tools_erase_toolbar_aria()}
  class={cn(
    "border-border bg-card/95 flex flex-wrap items-center gap-2 rounded-xl border px-2.5 py-1.5 shadow-sm backdrop-blur-xs",
    className,
  )}
>
  <div class="bg-muted flex items-center gap-1 rounded-lg p-0.5">
    <button
      type="button"
      aria-pressed={mode === "brush"}
      {disabled}
      onclick={() => onModeChange("brush")}
      class={cn(
        "inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
        mode === "brush"
          ? "bg-background text-foreground shadow-xs"
          : "text-muted-foreground hover:text-foreground",
      )}
    >
      <PaintbrushIcon class="size-3.5 shrink-0" aria-hidden="true" />
      <span>{m.tools_erase_brush_label()}</span>
      <kbd
        aria-hidden="true"
        class="bg-muted text-muted-foreground rounded px-1 py-0.5 text-[10px] leading-none font-medium"
      >
        B
      </kbd>
    </button>

    <button
      type="button"
      aria-pressed={mode === "eraser"}
      {disabled}
      onclick={() => onModeChange("eraser")}
      class={cn(
        "inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
        mode === "eraser"
          ? "bg-background text-foreground shadow-xs"
          : "text-muted-foreground hover:text-foreground",
      )}
    >
      <EraserIcon class="size-3.5 shrink-0" aria-hidden="true" />
      <span>{m.tools_erase_eraser_label()}</span>
      <kbd
        aria-hidden="true"
        class="bg-muted text-muted-foreground rounded px-1 py-0.5 text-[10px] leading-none font-medium"
      >
        E
      </kbd>
    </button>
  </div>

  <Separator orientation="vertical" class="h-5" />

  <div class="flex items-center gap-1.5">
    <Button
      type="button"
      variant="ghost"
      size="icon-sm"
      aria-label={m.tools_erase_brush_decrease_aria()}
      disabled={disabled || isMinBrush}
      onclick={() => onBrushSizeChange(stepBrushSize(clampedSize, "decrease"))}
    >
      <MinusIcon class="size-3.5" aria-hidden="true" />
    </Button>

    <input
      type="range"
      min={MASK_BRUSH_MIN_PX}
      max={MASK_BRUSH_MAX_PX}
      value={clampedSize}
      aria-label={m.tools_erase_brush_size_label()}
      {disabled}
      oninput={handleRangeInput}
      class="accent-primary h-1.5 w-24 cursor-pointer disabled:cursor-not-allowed disabled:opacity-50"
    />

    <Button
      type="button"
      variant="ghost"
      size="icon-sm"
      aria-label={m.tools_erase_brush_increase_aria()}
      disabled={disabled || isMaxBrush}
      onclick={() => onBrushSizeChange(stepBrushSize(clampedSize, "increase"))}
    >
      <PlusIcon class="size-3.5" aria-hidden="true" />
    </Button>

    <span
      class="text-muted-foreground min-w-11 text-right text-xs font-medium tabular-nums"
    >
      {clampedSize} px
    </span>
  </div>

  <Separator orientation="vertical" class="h-5" />

  <div class="flex items-center gap-1">
    {#if onToggleMaskVisibility}
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={maskVisible
          ? m.tools_erase_mask_hide_aria()
          : m.tools_erase_mask_show_aria()}
        aria-pressed={maskVisible}
        {disabled}
        onclick={onToggleMaskVisibility}
      >
        {#if maskVisible}
          <EyeIcon class="size-4" aria-hidden="true" />
        {:else}
          <EyeOffIcon class="size-4" aria-hidden="true" />
        {/if}
      </Button>
    {/if}

    <Button
      type="button"
      variant="ghost"
      size="icon-sm"
      aria-label={m.tools_erase_undo_aria()}
      disabled={disabled || !canUndo}
      onclick={onUndo}
    >
      <Undo2Icon class="size-4" aria-hidden="true" />
    </Button>

    <Button
      type="button"
      variant="ghost"
      size="icon-sm"
      aria-label={m.tools_erase_redo_aria()}
      disabled={disabled || !canRedo}
      onclick={onRedo}
    >
      <Redo2Icon class="size-4" aria-hidden="true" />
    </Button>

    <Button
      type="button"
      variant="ghost"
      size="sm"
      disabled={disabled || !hasMask}
      onclick={onClearMask}
    >
      <Trash2Icon class="size-3.5" aria-hidden="true" />
      <span>{m.tools_erase_clear_mask_action()}</span>
    </Button>
  </div>
</div>
