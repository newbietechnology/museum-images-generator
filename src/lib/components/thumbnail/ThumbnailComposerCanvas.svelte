<script lang="ts">
  import Konva from "konva";
  import { untrack } from "svelte";
  import * as m from "$lib/paraglide/messages";
  import type {
    MaskExportResult,
    MaskStroke,
    MaskToolMode,
    StageTransform,
  } from "$lib/types/erase";
  import type {
    ThumbnailComposerSnapshot,
    ThumbnailExportArtifact,
    ThumbnailExportFormat,
    ThumbnailFaceLayerState,
    ThumbnailHeadlineLayer,
  } from "$lib/types/thumbnail";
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
    getThumbnailDimensions,
    getThumbnailExportPixelRatio,
  } from "$lib/utils/thumbnail";
  import {
    computeCoverCropRect,
    estimateDataUrlBytes,
    mapLogicalStrokesToSourceImage,
  } from "$lib/utils/thumbnailComposer";
  import {
    VIEWER_DEFAULT_ZOOM,
    VIEWER_MAX_ZOOM,
    VIEWER_MIN_ZOOM,
    clampZoom,
    stepZoom,
  } from "$lib/utils/viewer";

  interface Props {
    snapshot: ThumbnailComposerSnapshot;
    mode: MaskToolMode;
    brushSize: number;
    canUndo?: boolean;
    canRedo?: boolean;
    disabled?: boolean;
    onModeChange: (mode: MaskToolMode) => void;
    onBrushSizeChange: (size: number) => void;
    onStrokeCommit: (stroke: MaskStroke) => void;
    onUndo: () => void;
    onRedo: () => void;
    onMaskCoverageChange?: (ratio: number) => void;
    onHeadlineChange?: (patch: Partial<ThumbnailHeadlineLayer>) => void;
    onFaceLayerChange?: (patch: Partial<ThumbnailFaceLayerState>) => void;
    onZoomChange?: (zoomPercent: number) => void;
    onSaveShortcut?: () => void;
    class?: string;
  }

  let {
    snapshot,
    mode,
    brushSize,
    canUndo = false,
    canRedo = false,
    disabled = false,
    onModeChange,
    onBrushSizeChange,
    onStrokeCommit,
    onUndo,
    onRedo,
    onMaskCoverageChange,
    onHeadlineChange,
    onFaceLayerChange,
    onZoomChange,
    onSaveShortcut,
    class: className,
  }: Props = $props();

  let stageHost = $state<HTMLDivElement | null>(null);
  let stageReady = $state(0);
  let stageWidth = $state(900);
  let stageHeight = $state(600);
  let zoomPercent = $state(VIEWER_DEFAULT_ZOOM);
  let panX = $state(0);
  let panY = $state(0);
  let isSpaceHeld = $state(false);
  let isPanning = $state(false);
  let isDrawing = $state(false);
  let pointerPos = $state<{ x: number; y: number } | null>(null);

  let stage: Konva.Stage | null = null;
  let backgroundLayer: Konva.Layer | null = null;
  let subjectLayer: Konva.Layer | null = null;
  let textLayer: Konva.Layer | null = null;
  let faceLayer: Konva.Layer | null = null;
  let selectionMaskLayer: Konva.Layer | null = null;
  let uiLayer: Konva.Layer | null = null;

  let bgImageNode: Konva.Image | null = null;
  let bgLoadedImg: HTMLImageElement | null = null;
  let subjectImageNode: Konva.Image | null = null;
  let subjectLoadedImg: HTMLImageElement | null = null;
  let faceImageNode: Konva.Image | null = null;
  let faceLoadedImg: HTMLImageElement | null = null;

  let activeStrokeLine: Konva.Line | null = null;
  let activeStrokePoints: number[] = [];
  let activeStrokeMode: MaskToolMode = "brush";
  let activeStrokeSize = 40;
  let panStart: { x: number; y: number; originX: number; originY: number } | null = null;
  let strokeSeq = 0;

  const logicalDims = $derived(getThumbnailDimensions(snapshot.aspectRatio));

  const fitTransform = $derived(
    computeFitTransform(
      stageWidth,
      stageHeight,
      logicalDims.width,
      logicalDims.height,
      36,
    ),
  );

  const stageTransform = $derived<StageTransform>({
    scale: fitTransform.scale * (zoomPercent / 100),
    x:
      stageWidth / 2 -
      (logicalDims.width * fitTransform.scale * (zoomPercent / 100)) / 2 +
      panX,
    y:
      stageHeight / 2 -
      (logicalDims.height * fitTransform.scale * (zoomPercent / 100)) / 2 +
      panY,
  });

  export function zoomByStep(direction: "in" | "out"): void {
    zoomPercent = stepZoom(zoomPercent, direction);
    onZoomChange?.(zoomPercent);
  }

  export function resetZoomAndPan(): void {
    zoomPercent = VIEWER_DEFAULT_ZOOM;
    panX = 0;
    panY = 0;
    onZoomChange?.(zoomPercent);
  }

  export function getZoomPercent(): number {
    return zoomPercent;
  }

  /** Export 1:1 logical canvas binary mask (`1280×720` or `720×1280`, `pixelRatio: 1`). */
  export function exportLogicalMask(): MaskExportResult {
    return exportBinaryMaskFromStrokes(
      snapshot.strokes,
      logicalDims.width,
      logicalDims.height,
    );
  }

  /**
   * Export 1:1 source-aligned binary mask (`backgroundWidth × backgroundHeight`, `pixelRatio: 1`)
   * so `JobKind::Inpaint` matches exact image dimensions even in `9:16` Shorts cover-crop mode.
   */
  export function exportInpaintMask(): MaskExportResult {
    const srcW = Math.max(1, snapshot.backgroundWidth);
    const srcH = Math.max(1, snapshot.backgroundHeight);
    const mappedStrokes = mapLogicalStrokesToSourceImage(
      snapshot.strokes,
      srcW,
      srcH,
      logicalDims.width,
      logicalDims.height,
    );
    return exportBinaryMaskFromStrokes(mappedStrokes, srcW, srcH);
  }

  /**
   * Export composed thumbnail strictly at `1280×720` (`16:9`) or `720×1280` (`9:16`),
   * normalized against viewport zoom and Windows `125%`/`150%` `devicePixelRatio`.
   */
  export function exportThumbnail(
    format: ThumbnailExportFormat,
  ): ThumbnailExportArtifact {
    const { width, height } = logicalDims;
    const mimeType = format === "png" ? "image/png" : "image/jpeg";
    const quality = format === "png" ? 1 : 0.92;

    if (!stage) {
      return {
        dataUrl: "",
        format,
        width,
        height,
        estimatedBytes: 0,
      };
    }

    const prevMaskVisible = selectionMaskLayer?.visible() ?? true;
    const prevUiVisible = uiLayer?.visible() ?? true;
    selectionMaskLayer?.visible(false);
    uiLayer?.visible(false);

    let dataUrl: string;
    try {
      const displayWidth = Math.max(1, width * stageTransform.scale);
      const displayHeight = Math.max(1, height * stageTransform.scale);
      const pixelRatio = getThumbnailExportPixelRatio(
        snapshot.aspectRatio,
        displayWidth,
      );
      dataUrl = stage.toDataURL({
        x: stageTransform.x,
        y: stageTransform.y,
        width: displayWidth,
        height: displayHeight,
        pixelRatio,
        mimeType,
        quality,
      });
    } finally {
      selectionMaskLayer?.visible(prevMaskVisible);
      uiLayer?.visible(prevUiVisible);
      stage.batchDraw();
    }

    return {
      dataUrl,
      format,
      width,
      height,
      estimatedBytes: estimateDataUrlBytes(dataUrl),
    };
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

  function syncLayerOrderAndTransforms(): void {
    const contentLayers = [
      backgroundLayer,
      subjectLayer,
      textLayer,
      faceLayer,
      selectionMaskLayer,
    ].filter((layer): layer is Konva.Layer => layer !== null);

    if (contentLayers.length === 0) {
      return;
    }

    const { scale, x, y } = stageTransform;
    const { width, height } = logicalDims;

    for (const layer of contentLayers) {
      layer.position({ x, y });
      layer.scale({ x: scale, y: scale });
      layer.clip({ x: 0, y: 0, width, height });
    }

    // Sandwich TextLayer cleanly behind SubjectLayer when requested & subject exists.
    if (backgroundLayer && subjectLayer && textLayer && faceLayer && selectionMaskLayer && uiLayer) {
      backgroundLayer.zIndex(0);
      if (snapshot.subjectVisible && snapshot.subjectSrc && snapshot.headline.behindSubject) {
        textLayer.zIndex(1);
        subjectLayer.zIndex(2);
      } else {
        subjectLayer.zIndex(1);
        textLayer.zIndex(2);
      }
      faceLayer.zIndex(3);
      selectionMaskLayer.zIndex(4);
      uiLayer.zIndex(5);
    }

    renderBackgroundNode();
    renderSubjectNode();
    renderFaceNode();
    renderHeadlineNode();
    renderCursorRing();
    stage?.batchDraw();
  }

  function renderBackgroundNode(): void {
    if (!backgroundLayer) {
      return;
    }
    backgroundLayer.destroyChildren();
    bgImageNode = null;

    const { width, height } = logicalDims;
    backgroundLayer.add(
      new Konva.Rect({
        x: 0,
        y: 0,
        width,
        height,
        fill: "#111827",
        listening: false,
      }),
    );

    if (!bgLoadedImg) {
      backgroundLayer.batchDraw();
      return;
    }

    const srcW = bgLoadedImg.naturalWidth || snapshot.backgroundWidth || width;
    const srcH = bgLoadedImg.naturalHeight || snapshot.backgroundHeight || height;
    const cover = computeCoverCropRect(srcW, srcH, width, height);

    bgImageNode = new Konva.Image({
      image: bgLoadedImg,
      x: cover.x,
      y: cover.y,
      width: cover.width,
      height: cover.height,
      listening: false,
    });

    const { brightness, contrast } = snapshot.colorAdjustments;
    if (brightness !== 0 || contrast !== 0) {
      try {
        bgImageNode.filters([Konva.Filters.Brighten, Konva.Filters.Contrast]);
        bgImageNode.brightness(brightness);
        bgImageNode.contrast(contrast);
        bgImageNode.cache();
      } catch {
        // Fallback cleanly without filter cache if canvas is tainted or mocked.
        bgImageNode.filters([]);
      }
    }

    backgroundLayer.add(bgImageNode);
    backgroundLayer.batchDraw();
  }

  function renderSubjectNode(): void {
    if (!subjectLayer) {
      return;
    }
    subjectLayer.destroyChildren();
    subjectImageNode = null;

    if (!snapshot.subjectVisible || !subjectLoadedImg) {
      subjectLayer.batchDraw();
      return;
    }

    const { width, height } = logicalDims;
    const srcW = subjectLoadedImg.naturalWidth || snapshot.backgroundWidth || width;
    const srcH = subjectLoadedImg.naturalHeight || snapshot.backgroundHeight || height;
    const cover = computeCoverCropRect(srcW, srcH, width, height);

    subjectImageNode = new Konva.Image({
      image: subjectLoadedImg,
      x: cover.x,
      y: cover.y,
      width: cover.width,
      height: cover.height,
      listening: false,
    });
    subjectLayer.add(subjectImageNode);
    subjectLayer.batchDraw();
  }

  function renderHeadlineNode(): void {
    if (!textLayer) {
      return;
    }
    textLayer.destroyChildren();

    const hl = snapshot.headline;
    const displayText = hl.uppercase ? hl.text.toUpperCase() : hl.text;
    if (!displayText.trim()) {
      textLayer.batchDraw();
      return;
    }

    const group = new Konva.Group({
      x: hl.x,
      y: hl.y,
      draggable: !disabled,
      listening: !disabled,
    });

    const textNode = new Konva.Text({
      x: hl.pillBg ? 18 : 0,
      y: hl.pillBg ? 12 : 0,
      width: hl.width,
      text: displayText,
      fontFamily: hl.fontFamily,
      fontSize: hl.fontSize,
      fontStyle: "bold",
      fill: hl.fill,
      stroke: hl.strokeWidth > 0 ? hl.stroke : undefined,
      strokeWidth: hl.strokeWidth,
      fillAfterStrokeEnabled: true,
      align: hl.align,
      lineHeight: 1.08,
      shadowColor: "#000000",
      shadowBlur: hl.shadowBlur,
      shadowOffset: { x: 0, y: 4 },
      shadowOpacity: 0.55,
    });

    if (hl.pillBg) {
      group.add(
        new Konva.Rect({
          x: 0,
          y: 0,
          width: hl.width + 36,
          height: textNode.height() + 24,
          fill: hl.pillBg,
          cornerRadius: 14,
          opacity: 0.92,
        }),
      );
    }

    group.add(textNode);
    group.on("dragend", () => {
      onHeadlineChange?.({
        x: Math.round(group.x()),
        y: Math.round(group.y()),
      });
    });

    textLayer.add(group);
    textLayer.batchDraw();
  }

  function renderFaceNode(): void {
    if (!faceLayer) {
      return;
    }
    faceLayer.destroyChildren();
    faceImageNode = null;

    const face = snapshot.faceLayer;
    if (!face || !face.visible || !faceLoadedImg) {
      faceLayer.batchDraw();
      return;
    }

    const drawW = face.width * face.scale;
    const drawH = face.height * face.scale;

    faceImageNode = new Konva.Image({
      image: faceLoadedImg,
      x: face.x + (face.flipX ? drawW : 0),
      y: face.y,
      width: drawW,
      height: drawH,
      scaleX: face.flipX ? -1 : 1,
      draggable: !disabled,
      listening: !disabled,
      shadowColor: "#ffffff",
      shadowBlur: Math.round(face.rimLightStrength * 28),
      shadowOpacity: Math.min(0.85, face.rimLightStrength),
      shadowOffset: { x: face.flipX ? -4 : 4, y: -2 },
    });

    faceImageNode.on("dragend", () => {
      if (!faceImageNode) {
        return;
      }
      const nextX = face.flipX
        ? Math.round(faceImageNode.x() - drawW)
        : Math.round(faceImageNode.x());
      onFaceLayerChange?.({
        x: nextX,
        y: Math.round(faceImageNode.y()),
      });
    });

    faceLayer.add(faceImageNode);
    faceLayer.batchDraw();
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
    if (!selectionMaskLayer) {
      return;
    }
    const liveLine = activeStrokeLine;
    if (liveLine) {
      liveLine.remove();
    }
    selectionMaskLayer.destroyChildren();
    selectionMaskLayer.opacity(1);
    for (const stroke of snapshot.strokes) {
      selectionMaskLayer.add(createStrokeNode(stroke));
    }
    if (liveLine) {
      selectionMaskLayer.add(liveLine);
    }
    selectionMaskLayer.batchDraw();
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

  function safeSetPointerCapture(pointerId: number): void {
    try {
      stageHost?.setPointerCapture?.(pointerId);
    } catch {
      // Synthetic pointer events in tests have no OS pointer ID.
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

  function beginStroke(screenPt: { x: number; y: number }): void {
    if (disabled) {
      return;
    }
    const imgPt = screenToImagePoint(screenPt, stageTransform);
    isDrawing = true;
    activeStrokeMode = mode;
    activeStrokeSize = brushSize;
    activeStrokePoints = [imgPt.x, imgPt.y];
    if (selectionMaskLayer) {
      activeStrokeLine?.destroy();
      activeStrokeLine = new Konva.Line({
        points: [imgPt.x, imgPt.y, imgPt.x, imgPt.y],
        stroke: MASK_OVERLAY_COLOR,
        strokeWidth: activeStrokeSize,
        lineCap: "round",
        lineJoin: "round",
        globalCompositeOperation:
          activeStrokeMode === "eraser" ? "destination-out" : "source-over",
        listening: false,
      });
      selectionMaskLayer.add(activeStrokeLine);
      selectionMaskLayer.batchDraw();
    }
  }

  function extendStroke(screenPt: { x: number; y: number }): void {
    if (!isDrawing) {
      return;
    }
    const imgPt = screenToImagePoint(screenPt, stageTransform);
    activeStrokePoints.push(imgPt.x, imgPt.y);
    if (activeStrokeLine && selectionMaskLayer) {
      activeStrokeLine.points([...activeStrokePoints]);
      selectionMaskLayer.batchDraw();
    }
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
        id: `yt-stroke-${strokeSeq}`,
        mode: activeStrokeMode,
        size: activeStrokeSize,
        points: [...activeStrokePoints],
      });
    }
    activeStrokePoints = [];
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
      // Let Konva handle dragging headline/face layers without painting a mask stroke.
      const hitLayer = stage?.getIntersection(pos)?.getLayer();
      if (hitLayer && (hitLayer === textLayer || hitLayer === faceLayer)) {
        return;
      }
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
    const beforePt = screenToImagePoint(pos, stageTransform);
    const nextScale = fitTransform.scale * (nextZoom / 100);
    const centeredX = stageWidth / 2 - (logicalDims.width * nextScale) / 2;
    const centeredY = stageHeight / 2 - (logicalDims.height * nextScale) / 2;
    panX = pos.x - beforePt.x * nextScale - centeredX;
    panY = pos.y - beforePt.y * nextScale - centeredY;
    zoomPercent = nextZoom;
    onZoomChange?.(zoomPercent);
  }

  function handleWindowKeyDown(event: KeyboardEvent): void {
    if (disabled || isEditableTarget(event.target)) {
      return;
    }

    if (
      event.code === "Space" &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey
    ) {
      event.preventDefault();
      isSpaceHeld = true;
      renderCursorRing();
      return;
    }

    const key = event.key.toLowerCase();
    if ((event.ctrlKey || event.metaKey) && key === "s") {
      event.preventDefault();
      onSaveShortcut?.();
      return;
    }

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

  // Mount single 6-layer Konva Stage per container; resize in place via rAF-throttled ResizeObserver.
  $effect(() => {
    const container = stageHost;
    if (!container) {
      return;
    }

    const rect = container.getBoundingClientRect();
    let currentWidth = rect.width > 0 ? Math.round(rect.width) : 900;
    let currentHeight = rect.height > 0 ? Math.round(rect.height) : 600;
    stageWidth = currentWidth;
    stageHeight = currentHeight;

    let rafId: number | null = null;
    const applyResize = () => {
      rafId = null;
      const nextRect = container.getBoundingClientRect();
      if (nextRect.width <= 0 || nextRect.height <= 0) {
        return;
      }
      const nextWidth = Math.round(nextRect.width);
      const nextHeight = Math.round(nextRect.height);
      if (nextWidth === currentWidth && nextHeight === currentHeight) {
        return;
      }
      currentWidth = nextWidth;
      currentHeight = nextHeight;
      stageWidth = nextWidth;
      stageHeight = nextHeight;
      stage?.size({ width: nextWidth, height: nextHeight });
    };

    let resizeObserver: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      resizeObserver = new ResizeObserver(() => {
        if (typeof requestAnimationFrame === "function") {
          if (rafId !== null) {
            cancelAnimationFrame(rafId);
          }
          rafId = requestAnimationFrame(applyResize);
        } else {
          applyResize();
        }
      });
      resizeObserver.observe(container);
    }

    if (!supportsCanvas2D()) {
      return () => {
        if (rafId !== null && typeof cancelAnimationFrame === "function") {
          cancelAnimationFrame(rafId);
        }
        resizeObserver?.disconnect();
      };
    }

    stage = new Konva.Stage({
      container,
      width: currentWidth,
      height: currentHeight,
    });
    backgroundLayer = new Konva.Layer({ listening: false });
    subjectLayer = new Konva.Layer({ listening: false });
    textLayer = new Konva.Layer({ listening: true });
    faceLayer = new Konva.Layer({ listening: true });
    selectionMaskLayer = new Konva.Layer({ opacity: 1, listening: false });
    selectionMaskLayer.getNativeCanvasElement().style.opacity =
      String(MASK_OVERLAY_OPACITY);
    uiLayer = new Konva.Layer({ listening: false });

    stage.add(
      backgroundLayer,
      subjectLayer,
      textLayer,
      faceLayer,
      selectionMaskLayer,
      uiLayer,
    );
    stageReady = untrack(() => stageReady) + 1;

    return () => {
      if (rafId !== null && typeof cancelAnimationFrame === "function") {
        cancelAnimationFrame(rafId);
      }
      resizeObserver?.disconnect();
      stage?.destroy();
      stage = null;
      backgroundLayer = null;
      subjectLayer = null;
      textLayer = null;
      faceLayer = null;
      selectionMaskLayer = null;
      uiLayer = null;
      bgImageNode = null;
      subjectImageNode = null;
      faceImageNode = null;
      activeStrokeLine = null;
    };
  });

  // Load BackgroundLayer image
  $effect(() => {
    void stageReady;
    const src = snapshot.backgroundSrc;
    if (!src || !backgroundLayer || typeof Image === "undefined") {
      bgLoadedImg = null;
      renderBackgroundNode();
      return;
    }
    let cancelled = false;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (cancelled) {
        return;
      }
      bgLoadedImg = img;
      syncLayerOrderAndTransforms();
    };
    img.src = src;
    return () => {
      cancelled = true;
    };
  });

  // Load SubjectLayer image (from 1-click Remove BG)
  $effect(() => {
    void stageReady;
    const src = snapshot.subjectSrc;
    if (!src || !subjectLayer || typeof Image === "undefined") {
      subjectLoadedImg = null;
      renderSubjectNode();
      return;
    }
    let cancelled = false;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (cancelled) {
        return;
      }
      subjectLoadedImg = img;
      syncLayerOrderAndTransforms();
    };
    img.src = src;
    return () => {
      cancelled = true;
    };
  });

  // Load FaceLayer harmonized image
  $effect(() => {
    void stageReady;
    const src = snapshot.faceLayer?.src ?? null;
    if (!src || !faceLayer || typeof Image === "undefined") {
      faceLoadedImg = null;
      renderFaceNode();
      return;
    }
    let cancelled = false;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (cancelled) {
        return;
      }
      faceLoadedImg = img;
      syncLayerOrderAndTransforms();
    };
    img.src = src;
    return () => {
      cancelled = true;
    };
  });

  // Sync transforms, layer ordering, headline, face, and color adjustments reactively
  $effect(() => {
    void stageReady;
    void stageTransform;
    void logicalDims;
    void snapshot.headline;
    void snapshot.faceLayer;
    void snapshot.subjectVisible;
    void snapshot.colorAdjustments;
    void disabled;
    syncLayerOrderAndTransforms();
  });

  // Sync selection mask strokes & coverage ratio
  $effect(() => {
    void stageReady;
    const strokes = snapshot.strokes;
    syncStrokesToKonva();
    if (onMaskCoverageChange) {
      if (strokes.length === 0) {
        onMaskCoverageChange(0);
      } else if (supportsCanvas2D()) {
        const res = exportBinaryMaskFromStrokes(
          strokes,
          logicalDims.width,
          logicalDims.height,
        );
        onMaskCoverageChange(res.coverageRatio);
      }
    }
  });

  $effect(() => {
    void mode;
    void disabled;
    untrack(() => {
      if (isDrawing) {
        finishStroke();
      }
    });
  });

  $effect(() => {
    void brushSize;
    void mode;
    void disabled;
    renderCursorRing();
  });

  const canZoomOut = $derived(zoomPercent > VIEWER_MIN_ZOOM);
  const canZoomIn = $derived(zoomPercent < VIEWER_MAX_ZOOM);
  export function getZoomBounds() {
    return { canZoomIn, canZoomOut };
  }
</script>

<svelte:window onkeydown={handleWindowKeyDown} onkeyup={handleWindowKeyUp} />

<div
  bind:this={stageHost}
  role="application"
  aria-label={m.tools_thumbnail_editor_title()}
  data-testid="thumbnail-composer-stage"
  data-aspect-ratio={snapshot.aspectRatio}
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
    className,
  )}
></div>
