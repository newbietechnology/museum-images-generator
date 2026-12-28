<script lang="ts">
  import {
    Grid2x2,
    Minus,
    MoveHorizontal,
    Plus,
  } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";
  import {
    VIEWER_DEFAULT_ZOOM,
    VIEWER_MAX_ZOOM,
    VIEWER_MIN_ZOOM,
    clampSplitPercent,
    clampZoom,
    stepZoom,
  } from "$lib/utils/viewer";
  import { cn } from "$lib/utils.js";

  interface Props {
    beforeSrc: string;
    afterSrc: string;
    beforeAlt?: string;
    afterAlt?: string;
    beforeMeta?: string;
    afterMeta?: string;
    footerMeta?: string;
    checkerboard?: boolean;
    zoom?: number;
    initialSplit?: number;
    showToolbar?: boolean;
    onZoomChange?: (zoom: number) => void;
    class?: string;
  }

  let {
    beforeSrc,
    afterSrc,
    beforeAlt,
    afterAlt,
    beforeMeta,
    afterMeta,
    footerMeta,
    checkerboard = false,
    zoom = $bindable(VIEWER_DEFAULT_ZOOM),
    initialSplit = 50,
    showToolbar = true,
    onZoomChange,
    class: className,
  }: Props = $props();

  let splitPercent = $derived(clampSplitPercent(initialSplit));
  let showCheckerboard = $derived(checkerboard);
  let panX = $state(0);
  let panY = $state(0);
  let isDraggingDivider = $state(false);
  let isPanning = $state(false);

  let stageEl: HTMLDivElement | null = $state(null);
  let panStartX = 0;
  let panStartY = 0;
  let panOriginX = 0;
  let panOriginY = 0;

  const normalizedZoom = $derived(clampZoom(zoom));
  const isZoomed = $derived(normalizedZoom > VIEWER_DEFAULT_ZOOM);
  const canZoomOut = $derived(normalizedZoom > VIEWER_MIN_ZOOM);
  const canZoomIn = $derived(normalizedZoom < VIEWER_MAX_ZOOM);
  const roundedSplit = $derived(Math.round(splitPercent));
  const resolvedBeforeAlt = $derived(beforeAlt ?? m.common_viewer_before());
  const resolvedAfterAlt = $derived(afterAlt ?? m.common_viewer_after());

  const mediaTransform = $derived(
    `translate3d(${panX}px, ${panY}px, 0px) scale(${normalizedZoom / 100})`,
  );

  function setZoom(nextZoom: number): void {
    const clamped = clampZoom(nextZoom);
    zoom = clamped;
    if (clamped <= VIEWER_DEFAULT_ZOOM) {
      panX = 0;
      panY = 0;
    }
    onZoomChange?.(clamped);
  }

  function handleZoomIn(): void {
    setZoom(stepZoom(normalizedZoom, "in"));
  }

  function handleZoomOut(): void {
    setZoom(stepZoom(normalizedZoom, "out"));
  }

  function handleFit(): void {
    setZoom(VIEWER_DEFAULT_ZOOM);
    panX = 0;
    panY = 0;
  }

  function toggleCheckerboard(): void {
    showCheckerboard = !showCheckerboard;
  }

  function updateSplitFromClientX(clientX: number): void {
    if (!stageEl) {
      return;
    }
    const rect = stageEl.getBoundingClientRect();
    if (rect.width <= 0) {
      return;
    }
    const ratio = ((clientX - rect.left) / rect.width) * 100;
    splitPercent = clampSplitPercent(ratio);
  }

  function handleDividerPointerDown(event: PointerEvent): void {
    event.stopPropagation();
    isDraggingDivider = true;
    const target = event.currentTarget as HTMLElement | null;
    if (target && typeof target.setPointerCapture === "function") {
      try {
        target.setPointerCapture(event.pointerId);
      } catch {
        // Ignore capture errors in synthetic test environments.
      }
    }
    updateSplitFromClientX(event.clientX);
  }

  function handleDividerPointerMove(event: PointerEvent): void {
    if (!isDraggingDivider) {
      return;
    }
    updateSplitFromClientX(event.clientX);
  }

  function handleDividerPointerUp(event: PointerEvent): void {
    if (!isDraggingDivider) {
      return;
    }
    isDraggingDivider = false;
    const target = event.currentTarget as HTMLElement | null;
    if (target && typeof target.releasePointerCapture === "function") {
      try {
        target.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore release errors when capture was not held.
      }
    }
  }

  function handleDividerKeyDown(event: KeyboardEvent): void {
    const step = event.shiftKey ? 10 : 2;
    if (event.key === "ArrowLeft") {
      event.preventDefault();
      splitPercent = clampSplitPercent(splitPercent - step);
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      splitPercent = clampSplitPercent(splitPercent + step);
    } else if (event.key === "Home") {
      event.preventDefault();
      splitPercent = 0;
    } else if (event.key === "End") {
      event.preventDefault();
      splitPercent = 100;
    }
  }

  function handleStagePointerDown(event: PointerEvent): void {
    if (!isZoomed || isDraggingDivider || event.button !== 0) {
      return;
    }
    isPanning = true;
    panStartX = event.clientX;
    panStartY = event.clientY;
    panOriginX = panX;
    panOriginY = panY;
    const target = event.currentTarget as HTMLElement | null;
    if (target && typeof target.setPointerCapture === "function") {
      try {
        target.setPointerCapture(event.pointerId);
      } catch {
        // Ignore capture errors in synthetic test environments.
      }
    }
  }

  function handleStagePointerMove(event: PointerEvent): void {
    if (!isPanning) {
      return;
    }
    panX = panOriginX + (event.clientX - panStartX);
    panY = panOriginY + (event.clientY - panStartY);
  }

  function handleStagePointerUp(event: PointerEvent): void {
    if (!isPanning) {
      return;
    }
    isPanning = false;
    const target = event.currentTarget as HTMLElement | null;
    if (target && typeof target.releasePointerCapture === "function") {
      try {
        target.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore release errors when capture was not held.
      }
    }
  }

  function handleStageWheel(event: WheelEvent): void {
    if (event.deltaY === 0) {
      return;
    }
    event.preventDefault();
    setZoom(stepZoom(normalizedZoom, event.deltaY < 0 ? "in" : "out"));
  }
</script>

<div
  class={cn(
    "flex h-full w-full flex-col overflow-hidden rounded-lg border border-border bg-card",
    className,
  )}
>
  <div
    bind:this={stageEl}
    role="application"
    aria-label={m.common_viewer_slider_aria()}
    data-testid="before-after-stage"
    onpointerdown={handleStagePointerDown}
    onpointermove={handleStagePointerMove}
    onpointerup={handleStagePointerUp}
    onpointercancel={handleStagePointerUp}
    onwheel={handleStageWheel}
    ondblclick={handleFit}
    class={cn(
      "relative flex min-h-56 flex-1 select-none items-center justify-center overflow-hidden",
      showCheckerboard ? "bg-checkerboard" : "bg-viewport",
      isZoomed && (isPanning ? "cursor-grabbing" : "cursor-grab"),
    )}
  >
    <!-- After layer (clipped to right side of split divider in stage coordinates) -->
    <div
      data-testid="before-after-after-clip"
      class="pointer-events-none absolute inset-0 overflow-hidden"
      style:clip-path={`inset(0 0 0 ${splitPercent}%)`}
    >
      <div
        data-testid="before-after-after-layer"
        class="flex h-full w-full items-center justify-center will-change-transform"
        style:transform={mediaTransform}
      >
        <img
          src={afterSrc}
          alt={resolvedAfterAlt}
          draggable="false"
          class="max-h-full max-w-full object-contain"
        />
      </div>
    </div>

    <!-- Before layer (clipped to left side of split divider in stage coordinates) -->
    <div
      data-testid="before-after-before-clip"
      class="pointer-events-none absolute inset-0 overflow-hidden"
      style:clip-path={`inset(0 ${100 - splitPercent}% 0 0)`}
    >
      <div
        data-testid="before-after-before-layer"
        class="flex h-full w-full items-center justify-center will-change-transform"
        style:transform={mediaTransform}
      >
        <img
          src={beforeSrc}
          alt={resolvedBeforeAlt}
          draggable="false"
          class="max-h-full max-w-full object-contain"
        />
      </div>
    </div>

    <!-- Top-left Before badge -->
    <span
      class="pointer-events-none absolute top-3 left-3 z-10 rounded-md bg-foreground/75 px-2 py-0.5 text-[11px] font-semibold text-background shadow-xs backdrop-blur-xs"
    >
      {m.common_viewer_before()}
    </span>

    <!-- Top-right After badge -->
    <span
      class="pointer-events-none absolute top-3 right-3 z-10 rounded-md border border-success/25 bg-success-subtle px-2 py-0.5 text-[11px] font-semibold text-success-subtle-foreground shadow-xs"
    >
      {m.common_viewer_after()}
    </span>

    {#if beforeMeta}
      <span
        class="pointer-events-none absolute bottom-3 left-3 z-10 rounded-sm bg-card/85 px-1.5 py-0.5 text-[11px] font-medium text-card-foreground tabular-nums backdrop-blur-xs"
      >
        {beforeMeta}
      </span>
    {/if}

    {#if afterMeta}
      <span
        class="pointer-events-none absolute right-3 bottom-3 z-10 rounded-sm bg-card/85 px-1.5 py-0.5 text-[11px] font-semibold text-card-foreground tabular-nums backdrop-blur-xs"
      >
        {afterMeta}
      </span>
    {/if}

    <!-- Draggable & keyboard-accessible split divider -->
    <div
      role="slider"
      tabindex="0"
      aria-label={m.common_viewer_slider_aria()}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={roundedSplit}
      aria-valuetext={`${roundedSplit}%`}
      onpointerdown={handleDividerPointerDown}
      onpointermove={handleDividerPointerMove}
      onpointerup={handleDividerPointerUp}
      onpointercancel={handleDividerPointerUp}
      onkeydown={handleDividerKeyDown}
      style:left={`${splitPercent}%`}
      class="group absolute inset-y-0 z-20 flex w-6 -translate-x-1/2 cursor-ew-resize items-center justify-center focus-visible:outline-none"
    >
      <div class="h-full w-0.5 bg-white shadow-sm"></div>
      <div
        class="absolute flex size-8 items-center justify-center rounded-full border border-border bg-card text-card-foreground shadow-md transition-transform group-hover:scale-105 group-focus-visible:ring-2 group-focus-visible:ring-ring"
      >
        <MoveHorizontal
          class="size-4"
          strokeWidth={1.75}
          aria-hidden="true"
        />
      </div>
    </div>
  </div>

  {#if showToolbar}
    <div
      class="flex h-workspace-toolbar shrink-0 flex-wrap items-center justify-between gap-2 border-t border-border bg-card px-4 text-card-foreground"
    >
      <div class="flex items-center gap-1.5">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          disabled={!canZoomOut}
          aria-label={m.common_viewer_zoom_out_aria()}
          onclick={handleZoomOut}
        >
          <Minus class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
        </Button>

        <span
          data-testid="before-after-zoom-value"
          class="min-w-11 text-center text-xs font-semibold tabular-nums"
        >
          {normalizedZoom}%
        </span>

        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          disabled={!canZoomIn}
          aria-label={m.common_viewer_zoom_in_aria()}
          onclick={handleZoomIn}
        >
          <Plus class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
        </Button>

        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={handleFit}
        >
          {m.common_viewer_zoom_fit()}
        </Button>

        <Button
          type="button"
          variant={showCheckerboard ? "secondary" : "ghost"}
          size="icon-sm"
          aria-label={m.common_viewer_checkerboard_aria()}
          aria-pressed={showCheckerboard}
          onclick={toggleCheckerboard}
        >
          <Grid2x2 class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
        </Button>
      </div>

      {#if footerMeta}
        <span class="text-xs text-muted-foreground tabular-nums">
          {footerMeta}
        </span>
      {/if}
    </div>
  {/if}
</div>
