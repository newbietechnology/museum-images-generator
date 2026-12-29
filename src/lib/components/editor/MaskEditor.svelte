<script lang="ts">
  import Konva from "konva";
  import MinusIcon from "@lucide/svelte/icons/minus";
  import PlusIcon from "@lucide/svelte/icons/plus";
  import MaskEditorToolbar from "$lib/components/editor/MaskEditorToolbar.svelte";
  import { Button } from "$lib/components/ui/button/index.js";
  import * as m from "$lib/paraglide/messages";
  import type {
    MaskExportResult,
    MaskStroke,
    MaskToolMode,
    StageTransform,
  } from "$lib/types/erase";
  import { cn } from "$lib/utils.js";
  import {
    MASK_OVERLAY_COLOR,
    MASK_OVERLAY_OPACITY,
    computeFitTransform,
    exportBinaryMaskFromStrokes,
    getCursorRingSpec,
    screenToImagePoint,
    stepBrushSize,
  } from "$lib/utils/maskEditor";
  import {
    VIEWER_DEFAULT_ZOOM,
    VIEWER_MAX_ZOOM,
    VIEWER_MIN_ZOOM,
    clampZoom,
    stepZoom,
  } from "$lib/utils/viewer";

  interface Props {
    imageSrc: string;
    sourceWidth: number;
    sourceHeight: number;
    strokes: readonly MaskStroke[];
    mode: MaskToolMode;
    brushSize: number;
    maskVisible?: boolean;
    canUndo?: boolean;
    canRedo?: boolean;
    disabled?: boolean;
    onModeChange: (mode: MaskToolMode) => void;
    onBrushSizeChange: (size: number) => void;
    onToggleMaskVisibility?: () => void;
    onStrokeCommit: (stroke: MaskStroke) => void;
    onUndo: () => void;
    onRedo: () => void;
    onClearMask: () => void;
    onMaskCoverageChange?: (ratio: number) => void;
    class?: string;
  }

  let {
    imageSrc,
    sourceWidth,
    sourceHeight,
    strokes,
    mode,
    brushSize,
    maskVisible = true,
    canUndo = false,
    canRedo = false,
    disabled = false,
    onModeChange,
    onBrushSizeChange,
    onToggleMaskVisibility,
    onStrokeCommit,
    onUndo,
    onRedo,
    onClearMask,
    onMaskCoverageChange,
    class: className,
  }: Props = $props();

  let stageHost = $state<HTMLDivElement | null>(null);
  let stageWidth = $state(800);
  let stageHeight = $state(600);
  let zoomPercent = $state(VIEWER_DEFAULT_ZOOM);
  let panX = $state(0);
  let panY = $state(0);
  let isSpaceHeld = $state(false);
  let isPanning = $state(false);
  let isDrawing = $state(false);
  let pointerPos = $state<{ x: number; y: number } | null>(null);

  let stage: Konva.Stage | null = null;
  let imageLayer: Konva.Layer | null = null;
  let maskLayer: Konva.Layer | null = null;
  let uiLayer: Konva.Layer | null = null;
  let konvaImageNode: Konva.Image | null = null;
  let activeStrokeLine: Konva.Line | null = null;
  let activeStrokePoints: number[] = [];
  let panStart: { x: number; y: number; originX: number; originY: number } | null = null;
  let strokeSeq = 0;

  const fitTransform = $derived(
    computeFitTransform(stageWidth, stageHeight, sourceWidth, sourceHeight, 24),
  );

  const stageTransform = $derived<StageTransform>({
    scale: fitTransform.scale * (zoomPercent / 100),
    x:
      stageWidth / 2 -
      ((sourceWidth * fitTransform.scale * (zoomPercent / 100)) / 2) +
      panX,
    y:
      stageHeight / 2 -
      ((sourceHeight * fitTransform.scale * (zoomPercent / 100)) / 2) +
      panY,
  });

  const hasMask = $derived(strokes.length > 0);
  const canZoomOut = $derived(zoomPercent > VIEWER_MIN_ZOOM);
  const canZoomIn = $derived(zoomPercent < VIEWER_MAX_ZOOM);

  export function exportMask(): MaskExportResult {
    return exportBinaryMaskFromStrokes(strokes, sourceWidth, sourceHeight);
  }

  function supportsCanvas2D(): boolean {
    if (typeof document === "undefined") {
      return false;
    }
    try {
      const probe = document.createElement("canvas");
      const ctx = probe.getContext?.("2d");
      return Boolean(
        ctx &&
          typeof ctx.scale === "function" &&
          typeof ctx.save === "function" &&
          typeof ctx.restore === "function",
      );
    } catch {
      return false;
    }
  }

  function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) {
      return false;
    }
    const tag = target.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
      return true;
    }
    if (target.isContentEditable) {
      return true;
    }
    return Boolean(target.closest('[role="dialog"]'));
  }

  function resetZoomAndPan(): void {
    zoomPercent = VIEWER_DEFAULT_ZOOM;
    panX = 0;
    panY = 0;
  }

  function zoomByStep(direction: "in" | "out"): void {
    zoomPercent = stepZoom(zoomPercent, direction);
  }

  function syncTransformToKonva(): void {
    if (!imageLayer || !maskLayer) {
      return;
    }
    const { scale, x, y } = stageTransform;
    for (const layer of [imageLayer, maskLayer]) {
      layer.position({ x, y });
      layer.scale({ x: scale, y: scale });
    }
    imageLayer.batchDraw();
    maskLayer.batchDraw();
    renderCursorRing();
  }

  function createStrokeNode(stroke: MaskStroke): Konva.Shape {
    const composite: GlobalCompositeOperation =
      stroke.mode === "eraser" ? "destination-out" : "source-over";
    if (stroke.points.length === 2) {
      return new Konva.Circle({
        x: stroke.points[0],
        y: stroke.points[1],
        radius: stroke.size / 2,
        fill: MASK_OVERLAY_COLOR,
        globalCompositeOperation: composite,
        listening: false,
      });
    }
    return new Konva.Line({
      points: [...stroke.points],
      stroke: MASK_OVERLAY_COLOR,
      strokeWidth: stroke.size,
      lineCap: "round",
      lineJoin: "round",
      globalCompositeOperation: composite,
      listening: false,
    });
  }

  function syncStrokesToKonva(): void {
    if (!maskLayer) {
      return;
    }
    maskLayer.destroyChildren();
    maskLayer.opacity(maskVisible ? MASK_OVERLAY_OPACITY : 0);
    for (const stroke of strokes) {
      maskLayer.add(createStrokeNode(stroke));
    }
    maskLayer.batchDraw();
  }

  function renderCursorRing(): void {
    if (!uiLayer) {
      return;
    }
    uiLayer.destroyChildren();
    if (!pointerPos || disabled || isSpaceHeld || isPanning) {
      uiLayer.batchDraw();
      return;
    }

    const spec = getCursorRingSpec(brushSize, stageTransform.scale, mode);
    const radius = spec.diameterPx / 2;

    uiLayer.add(
      new Konva.Circle({
        x: pointerPos.x,
        y: pointerPos.y,
        radius: radius + spec.outerStrokeWidth,
        stroke: spec.outerStroke,
        strokeWidth: spec.outerStrokeWidth,
        dash: [...spec.dash],
        listening: false,
      }),
    );

    uiLayer.add(
      new Konva.Circle({
        x: pointerPos.x,
        y: pointerPos.y,
        radius,
        fill: spec.fill,
        stroke: spec.innerStroke,
        strokeWidth: spec.innerStrokeWidth,
        dash: [...spec.dash],
        listening: false,
      }),
    );

    if (spec.showCenterDot) {
      uiLayer.add(
        new Konva.Circle({
          x: pointerPos.x,
          y: pointerPos.y,
          radius: 1.5,
          fill: spec.innerStroke,
          stroke: spec.outerStroke,
          strokeWidth: 0.75,
          listening: false,
        }),
      );
    }

    uiLayer.batchDraw();
  }

  function getLocalPointer(event: PointerEvent | WheelEvent): {
    x: number;
    y: number;
  } {
    const rect = stageHost?.getBoundingClientRect();
    return {
      x: event.clientX - (rect?.left ?? 0),
      y: event.clientY - (rect?.top ?? 0),
    };
  }

  function beginStroke(screenPt: { x: number; y: number }): void {
    if (disabled) {
      return;
    }
    const imgPt = screenToImagePoint(screenPt, stageTransform);
    isDrawing = true;
    activeStrokePoints = [imgPt.x, imgPt.y];
    if (maskLayer) {
      activeStrokeLine = new Konva.Line({
        points: [...activeStrokePoints],
        stroke: MASK_OVERLAY_COLOR,
        strokeWidth: brushSize,
        lineCap: "round",
        lineJoin: "round",
        globalCompositeOperation:
          mode === "eraser" ? "destination-out" : "source-over",
        listening: false,
      });
      maskLayer.add(activeStrokeLine);
      maskLayer.batchDraw();
    }
  }

  function extendStroke(screenPt: { x: number; y: number }): void {
    if (!isDrawing) {
      return;
    }
    const imgPt = screenToImagePoint(screenPt, stageTransform);
    activeStrokePoints.push(imgPt.x, imgPt.y);
    if (activeStrokeLine && maskLayer) {
      activeStrokeLine.points(activeStrokePoints);
      maskLayer.batchDraw();
    }
  }

  function safeSetPointerCapture(pointerId: number): void {
    try {
      stageHost?.setPointerCapture?.(pointerId);
    } catch {
      // Synthetic pointer events (e.g. automated tests) have no OS pointer ID to capture.
    }
  }

  function safeReleasePointerCapture(pointerId: number): void {
    try {
      if (stageHost?.hasPointerCapture?.(pointerId)) {
        stageHost.releasePointerCapture(pointerId);
      }
    } catch {
      // Ignore release errors when pointer was not captured.
    }
  }

  function handleStagePointerDown(event: PointerEvent): void {
    if (disabled) {
      return;
    }
    const pos = getLocalPointer(event);
    pointerPos = pos;
    if (isSpaceHeld || event.button === 1) {
      isPanning = true;
      panStart = { x: pos.x, y: pos.y, originX: panX, originY: panY };
      safeSetPointerCapture(event.pointerId);
      renderCursorRing();
      return;
    }
    if (event.button === 0) {
      safeSetPointerCapture(event.pointerId);
      beginStroke(pos);
    }
  }

  function handleStagePointerMove(event: PointerEvent): void {
    const pos = getLocalPointer(event);
    pointerPos = pos;
    if (isPanning && panStart) {
      panX = panStart.originX + (pos.x - panStart.x);
      panY = panStart.originY + (pos.y - panStart.y);
      return;
    }
    if (isDrawing) {
      extendStroke(pos);
    }
    renderCursorRing();
  }

  function handleStagePointerUp(event: PointerEvent): void {
    safeReleasePointerCapture(event.pointerId);
    if (isPanning) {
      isPanning = false;
      panStart = null;
      renderCursorRing();
    }
    finishStroke();
  }

  function handleStagePointerLeave(): void {
    pointerPos = null;
    if (isDrawing) {
      finishStroke();
    }
    renderCursorRing();
  }

  function handleStageWheel(event: WheelEvent): void {
    event.preventDefault();
    if (disabled) {
      return;
    }
    const nextZoom = clampZoom(zoomPercent + (event.deltaY < 0 ? 15 : -15));
    if (nextZoom === zoomPercent) {
      return;
    }
    const pos = getLocalPointer(event);
    const beforeImg = screenToImagePoint(pos, stageTransform);
    const nextScale = fitTransform.scale * (nextZoom / 100);
    const centeredX = stageWidth / 2 - (sourceWidth * nextScale) / 2;
    const centeredY = stageHeight / 2 - (sourceHeight * nextScale) / 2;
    panX = pos.x - beforeImg.x * nextScale - centeredX;
    panY = pos.y - beforeImg.y * nextScale - centeredY;
    zoomPercent = nextZoom;
  }

  function finishStroke(): void {
    if (!isDrawing) {
      return;
    }
    isDrawing = false;
    activeStrokeLine?.destroy();
    activeStrokeLine = null;
    if (activeStrokePoints.length >= 2) {
      strokeSeq += 1;
      onStrokeCommit({
        id: `stroke-${strokeSeq}`,
        mode,
        size: brushSize,
        points: [...activeStrokePoints],
      });
    }
    activeStrokePoints = [];
  }

  function handleWindowKeyDown(event: KeyboardEvent): void {
    if (disabled || isEditableTarget(event.target)) {
      return;
    }

    if (event.code === "Space" && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      isSpaceHeld = true;
      renderCursorRing();
      return;
    }

    const key = event.key.toLowerCase();
    if ((event.ctrlKey || event.metaKey) && key === "z") {
      event.preventDefault();
      if (event.shiftKey) {
        if (canRedo) {
          onRedo();
        }
      } else if (canUndo) {
        onUndo();
      }
      return;
    }

    if ((event.ctrlKey || event.metaKey) && key === "y") {
      event.preventDefault();
      if (canRedo) {
        onRedo();
      }
      return;
    }

    if (event.ctrlKey || event.metaKey || event.altKey) {
      return;
    }

    if (key === "b") {
      event.preventDefault();
      onModeChange("brush");
    } else if (key === "e") {
      event.preventDefault();
      onModeChange("eraser");
    } else if (event.key === "[") {
      event.preventDefault();
      onBrushSizeChange(stepBrushSize(brushSize, "decrease"));
    } else if (event.key === "]") {
      event.preventDefault();
      onBrushSizeChange(stepBrushSize(brushSize, "increase"));
    } else if (event.key === "0") {
      event.preventDefault();
      resetZoomAndPan();
    }
  }

  function handleWindowKeyUp(event: KeyboardEvent): void {
    if (event.code === "Space") {
      isSpaceHeld = false;
      isPanning = false;
      panStart = null;
      renderCursorRing();
    }
  }

  // Mount & tear down Konva Stage + ResizeObserver
  $effect(() => {
    const container = stageHost;
    if (!container) {
      return;
    }

    const updateDimensions = () => {
      const rect = container.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        stageWidth = Math.round(rect.width);
        stageHeight = Math.round(rect.height);
        stage?.size({ width: stageWidth, height: stageHeight });
      }
    };

    let resizeObserver: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      resizeObserver = new ResizeObserver(updateDimensions);
      resizeObserver.observe(container);
    }
    updateDimensions();

    if (!supportsCanvas2D()) {
      return () => {
        resizeObserver?.disconnect();
      };
    }

    stage = new Konva.Stage({
      container,
      width: stageWidth,
      height: stageHeight,
    });
    imageLayer = new Konva.Layer({ listening: false });
    maskLayer = new Konva.Layer({
      opacity: maskVisible ? MASK_OVERLAY_OPACITY : 0,
      listening: false,
    });
    uiLayer = new Konva.Layer({ listening: false });
    stage.add(imageLayer, maskLayer, uiLayer);

    return () => {
      resizeObserver?.disconnect();
      stage?.destroy();
      stage = null;
      imageLayer = null;
      maskLayer = null;
      uiLayer = null;
      konvaImageNode = null;
      activeStrokeLine = null;
    };
  });

  // Load working image into ImageLayer whenever `imageSrc` changes
  $effect(() => {
    const src = imageSrc;
    if (!src || !imageLayer || typeof Image === "undefined") {
      return;
    }
    let cancelled = false;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (cancelled || !imageLayer) {
        return;
      }
      konvaImageNode?.destroy();
      konvaImageNode = new Konva.Image({
        image: img,
        x: 0,
        y: 0,
        width: sourceWidth || img.naturalWidth,
        height: sourceHeight || img.naturalHeight,
        listening: false,
      });
      imageLayer.add(konvaImageNode);
      syncTransformToKonva();
    };
    img.src = src;
    return () => {
      cancelled = true;
    };
  });

  // Sync stage transform, strokes, mask visibility, and cursor ring reactively
  $effect(() => {
    void stageTransform;
    syncTransformToKonva();
  });

  $effect(() => {
    void strokes;
    void maskVisible;
    syncStrokesToKonva();
    if (onMaskCoverageChange) {
      if (strokes.length === 0) {
        onMaskCoverageChange(0);
      } else if (supportsCanvas2D()) {
        const result = exportBinaryMaskFromStrokes(
          strokes,
          sourceWidth,
          sourceHeight,
        );
        onMaskCoverageChange(result.coverageRatio);
      }
    }
  });

  $effect(() => {
    void brushSize;
    void mode;
    void disabled;
    renderCursorRing();
  });
</script>

<svelte:window onkeydown={handleWindowKeyDown} onkeyup={handleWindowKeyUp} />

<div class={cn("flex h-full w-full flex-col overflow-hidden", className)}>
  <div class="relative min-h-0 flex-1 overflow-hidden">
    <div
      class="pointer-events-none absolute top-4 right-4 left-4 z-20 flex justify-center"
    >
      <MaskEditorToolbar
        class="pointer-events-auto"
        {mode}
        {brushSize}
        {maskVisible}
        {canUndo}
        {canRedo}
        {hasMask}
        {disabled}
        {onModeChange}
        {onBrushSizeChange}
        {onToggleMaskVisibility}
        {onUndo}
        {onRedo}
        {onClearMask}
      />
    </div>

    <div
      bind:this={stageHost}
      role="application"
      aria-label={m.tools_erase_page_title()}
      data-testid="mask-editor-stage"
      onpointerdown={handleStagePointerDown}
      onpointermove={handleStagePointerMove}
      onpointerup={handleStagePointerUp}
      onpointercancel={handleStagePointerUp}
      onpointerleave={handleStagePointerLeave}
      onwheel={handleStageWheel}
      class={cn(
        "h-full w-full touch-none select-none",
        isPanning
          ? "cursor-grabbing"
          : isSpaceHeld
            ? "cursor-grab"
            : disabled
              ? "cursor-default"
              : "cursor-none",
      )}
    ></div>
  </div>

  <div
    class="flex h-workspace-toolbar shrink-0 items-center justify-between gap-3 border-t border-border bg-card px-4 text-xs text-card-foreground"
  >
    <span class="truncate text-muted-foreground">
      {m.tools_erase_pan_zoom_hint()}
    </span>

    <div class="flex shrink-0 items-center gap-1.5">
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={m.tools_erase_zoom_out_aria()}
        disabled={disabled || !canZoomOut}
        onclick={() => zoomByStep("out")}
      >
        <MinusIcon class="size-3.5" aria-hidden="true" />
      </Button>

      <span
        data-testid="mask-editor-zoom-value"
        class="min-w-11 text-center font-medium text-foreground tabular-nums"
      >
        {zoomPercent}%
      </span>

      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={m.tools_erase_zoom_in_aria()}
        disabled={disabled || !canZoomIn}
        onclick={() => zoomByStep("in")}
      >
        <PlusIcon class="size-3.5" aria-hidden="true" />
      </Button>

      <Button
        type="button"
        variant="ghost"
        size="sm"
        {disabled}
        onclick={resetZoomAndPan}
      >
        {m.tools_erase_zoom_fit_action()}
      </Button>
    </div>
  </div>
</div>
