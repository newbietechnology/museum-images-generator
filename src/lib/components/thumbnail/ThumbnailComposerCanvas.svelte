<script lang="ts">
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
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
    ThumbnailComposerToolMode,
    ThumbnailExportArtifact,
    ThumbnailExportFormat,
    ThumbnailFaceLayerState,
    ThumbnailHeadlineLayer,
    ThumbnailSelectableObject,
    ThumbnailSubjectTransform,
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
    getThumbnailTemplateById,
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
    mode: ThumbnailComposerToolMode;
    selectedObject?: ThumbnailSelectableObject | null;
    brushSize: number;
    canUndo?: boolean;
    canRedo?: boolean;
    disabled?: boolean;
    aiBusy?: boolean;
    onModeChange: (mode: ThumbnailComposerToolMode) => void;
    onSelectObject?: (target: ThumbnailSelectableObject | null) => void;
    onBrushSizeChange: (size: number) => void;
    onStrokeCommit: (stroke: MaskStroke) => void;
    onUndo: () => void;
    onRedo: () => void;
    onMaskCoverageChange?: (ratio: number) => void;
    onHeadlineChange?: (patch: Partial<ThumbnailHeadlineLayer>) => void;
    onFaceLayerChange?: (patch: Partial<ThumbnailFaceLayerState>) => void;
    onSubjectTransformChange?: (
      patch: Partial<ThumbnailSubjectTransform>,
    ) => void;
    onDeleteSelectedObject?: () => void;
    onZoomChange?: (zoomPercent: number) => void;
    onSaveShortcut?: () => void;
    class?: string;
  }

  let {
    snapshot,
    mode,
    selectedObject = null,
    brushSize,
    canUndo = false,
    canRedo = false,
    disabled = false,
    aiBusy = false,
    onModeChange,
    onSelectObject,
    onBrushSizeChange,
    onStrokeCommit,
    onUndo,
    onRedo,
    onMaskCoverageChange,
    onHeadlineChange,
    onFaceLayerChange,
    onSubjectTransformChange,
    onDeleteSelectedObject,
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
  let marqueeDraft = $state<{
    startX: number;
    startY: number;
    endX: number;
    endY: number;
  } | null>(null);

  const isPanMode = $derived(mode === "hand" || isSpaceHeld);
  const templateFocus = $derived(
    getThumbnailTemplateById(snapshot.templateId).backgroundFocus ?? {
      x: 0.5,
      y: 0.5,
    },
  );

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
  let headlineGroupNode: Konva.Group | null = null;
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
      templateFocus.x,
      templateFocus.y,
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
    const cover = computeCoverCropRect(
      srcW,
      srcH,
      width,
      height,
      templateFocus.x,
      templateFocus.y,
    );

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
    const cover = computeCoverCropRect(
      srcW,
      srcH,
      width,
      height,
      templateFocus.x,
      templateFocus.y,
    );

    const canInteractSubject = !disabled && !isPanMode && mode === "select";
    subjectLayer.listening(canInteractSubject);

    const subjTx = snapshot.subjectTransform ?? { x: 0, y: 0, scale: 1 };
    const drawW = cover.width * subjTx.scale;
    const drawH = cover.height * subjTx.scale;

    subjectImageNode = new Konva.Image({
      image: subjectLoadedImg,
      x: cover.x + subjTx.x,
      y: cover.y + subjTx.y,
      width: drawW,
      height: drawH,
      draggable: canInteractSubject,
      listening: canInteractSubject,
    });
    subjectImageNode.on("dragend", () => {
      if (!subjectImageNode) {
        return;
      }
      onSubjectTransformChange?.({
        x: Math.round(subjectImageNode.x() - cover.x),
        y: Math.round(subjectImageNode.y() - cover.y),
      });
    });
    subjectImageNode.on("transformend", () => {
      if (!subjectImageNode) {
        return;
      }
      const nextScale = Number(
        (subjTx.scale * subjectImageNode.scaleX()).toFixed(3),
      );
      const nextX = Math.round(subjectImageNode.x() - cover.x);
      const nextY = Math.round(subjectImageNode.y() - cover.y);
      subjectImageNode.scaleX(1);
      subjectImageNode.scaleY(1);
      onSubjectTransformChange?.({ x: nextX, y: nextY, scale: nextScale });
    });
    subjectLayer.add(subjectImageNode);
    subjectLayer.batchDraw();
  }

  function renderHeadlineNode(): void {
    if (!textLayer) {
      return;
    }
    textLayer.destroyChildren();
    headlineGroupNode = null;

    const hl = snapshot.headline;
    const displayText = hl.uppercase ? hl.text.toUpperCase() : hl.text;
    if (!displayText.trim()) {
      textLayer.batchDraw();
      return;
    }

    const group = new Konva.Group({
      x: hl.x,
      y: hl.y,
      draggable: !disabled && !isPanMode,
      listening: !disabled && !isPanMode,
    });
    headlineGroupNode = group;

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
    group.on("transformend", () => {
      const sx = group.scaleX();
      const sy = group.scaleY();
      const nextWidth = Math.max(160, Math.round(hl.width * sx));
      const nextFontSize = Math.min(
        132,
        Math.max(36, Math.round(hl.fontSize * sy)),
      );
      const nextX = Math.round(group.x());
      const nextY = Math.round(group.y());
      group.scaleX(1);
      group.scaleY(1);
      onHeadlineChange?.({
        x: nextX,
        y: nextY,
        width: nextWidth,
        fontSize: nextFontSize,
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
      draggable: !disabled && !isPanMode,
      listening: !disabled && !isPanMode,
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
    faceImageNode.on("transformend", () => {
      if (!faceImageNode) {
        return;
      }
      const scaleFactor = Math.abs(faceImageNode.scaleX());
      const nextScale = Math.min(
        1.8,
        Math.max(0.5, Number((face.scale * scaleFactor).toFixed(2))),
      );
      const nextDrawW = face.width * nextScale;
      const nextX = face.flipX
        ? Math.round(faceImageNode.x() - nextDrawW)
        : Math.round(faceImageNode.x());
      const nextY = Math.round(faceImageNode.y());
      faceImageNode.scaleX(face.flipX ? -1 : 1);
      faceImageNode.scaleY(1);
      onFaceLayerChange?.({ x: nextX, y: nextY, scale: nextScale });
    });

    faceLayer.add(faceImageNode);
    faceLayer.batchDraw();
  }

  function createStrokeNode(stroke: MaskStroke): Konva.Shape {
    const composite: GlobalCompositeOperation =
      stroke.mode === "eraser" ? "destination-out" : "source-over";
    if (stroke.shape === "rect" && stroke.points.length >= 4) {
      return new Konva.Rect({
        x: stroke.points[0],
        y: stroke.points[1],
        width: stroke.points[2],
        height: stroke.points[3],
        fill: MASK_OVERLAY_COLOR,
        globalCompositeOperation: composite,
        listening: false,
      });
    }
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

  function getSelectedKonvaNode(): Konva.Node | null {
    if (selectedObject === "headline") {
      return headlineGroupNode;
    }
    if (selectedObject === "face") {
      return faceImageNode;
    }
    if (selectedObject === "subject") {
      return subjectImageNode;
    }
    return null;
  }

  function renderCursorRing(): void {
    if (!uiLayer) {
      return;
    }
    uiLayer.destroyChildren();
    if (disabled || aiBusy || isPanMode || isPanning) {
      uiLayer.listening?.(false);
      uiLayer.batchDraw();
      return;
    }

    if (mode === "select") {
      const targetNode = getSelectedKonvaNode();
      uiLayer.listening?.(Boolean(targetNode));
      if (targetNode && typeof Konva.Transformer === "function") {
        try {
          uiLayer.add(
            new Konva.Transformer({
              nodes: [targetNode],
              rotateEnabled: false,
              keepRatio: selectedObject !== "headline",
              enabledAnchors:
                selectedObject === "headline"
                  ? [
                      "middle-left",
                      "middle-right",
                      "top-left",
                      "top-right",
                      "bottom-left",
                      "bottom-right",
                    ]
                  : ["top-left", "top-right", "bottom-left", "bottom-right"],
              borderStroke: "#3b82f6",
              borderStrokeWidth: 2,
              anchorStroke: "#3b82f6",
              anchorFill: "#ffffff",
              anchorSize: 9,
              anchorCornerRadius: 2,
            }),
          );
        } catch {
          // Safe fallback in headless test environments with mocked Konva stages.
        }
      }
      uiLayer.batchDraw();
      return;
    }

    uiLayer.listening?.(false);

    if (mode === "marquee") {
      if (marqueeDraft) {
        const x = Math.min(marqueeDraft.startX, marqueeDraft.endX);
        const y = Math.min(marqueeDraft.startY, marqueeDraft.endY);
        const width = Math.abs(marqueeDraft.endX - marqueeDraft.startX);
        const height = Math.abs(marqueeDraft.endY - marqueeDraft.startY);
        if (width > 1 && height > 1) {
          uiLayer.add(
            new Konva.Rect({
              x,
              y,
              width,
              height,
              fill: "rgba(236, 72, 153, 0.16)",
              stroke: "#09090b",
              strokeWidth: 2,
              dash: [6, 4],
              listening: false,
            }),
          );
          uiLayer.add(
            new Konva.Rect({
              x,
              y,
              width,
              height,
              stroke: "#ffffff",
              strokeWidth: 1.5,
              dash: [6, 4],
              listening: false,
            }),
          );
        }
      }
      uiLayer.batchDraw();
      return;
    }

    if (!pointerPos) {
      uiLayer.batchDraw();
      return;
    }

    const maskMode: MaskToolMode = mode === "eraser" ? "eraser" : "brush";
    const spec = getCursorRingSpec(brushSize, stageTransform.scale, maskMode);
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
    if (disabled || isPanMode || mode === "marquee" || mode === "select") {
      return;
    }
    const imgPt = screenToImagePoint(screenPt, stageTransform);
    isDrawing = true;
    activeStrokeMode = mode === "eraser" ? "eraser" : "brush";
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

  function finishMarqueeSelection(): void {
    if (!marqueeDraft) {
      return;
    }
    const draft = marqueeDraft;
    marqueeDraft = null;
    const p1 = screenToImagePoint(
      { x: draft.startX, y: draft.startY },
      stageTransform,
    );
    const p2 = screenToImagePoint(
      { x: draft.endX, y: draft.endY },
      stageTransform,
    );
    const x = Math.max(0, Math.min(p1.x, p2.x));
    const y = Math.max(0, Math.min(p1.y, p2.y));
    const right = Math.min(logicalDims.width, Math.max(p1.x, p2.x));
    const bottom = Math.min(logicalDims.height, Math.max(p1.y, p2.y));
    const width = right - x;
    const height = bottom - y;
    if (width >= 4 && height >= 4) {
      strokeSeq += 1;
      onStrokeCommit({
        id: `yt-rect-${strokeSeq}`,
        mode: "brush",
        size: 1,
        shape: "rect",
        points: [x, y, width, height],
      });
    }
    renderCursorRing();
  }

  function handleStagePointerDown(event: PointerEvent): void {
    if (disabled) {
      return;
    }
    const pos = getLocalPointer(event);
    pointerPos = pos;
    if (isPanMode || event.button === 1) {
      isPanning = true;
      panStart = { x: pos.x, y: pos.y, originX: panX, originY: panY };
      safeSetPointerCapture(event.pointerId);
      renderCursorRing();
      return;
    }
    if (event.button === 0) {
      const hitLayer = stage?.getIntersection?.(pos)?.getLayer?.() ?? null;
      if (mode === "select") {
        if (hitLayer === uiLayer) {
          return;
        }
        if (hitLayer === faceLayer && snapshot.faceLayer?.visible) {
          onSelectObject?.("face");
        } else if (hitLayer === textLayer && snapshot.headline.text.trim()) {
          onSelectObject?.("headline");
        } else if (hitLayer === subjectLayer && snapshot.subjectVisible) {
          onSelectObject?.("subject");
        } else {
          onSelectObject?.(null);
        }
        return;
      }
      // Let Konva handle dragging headline/face layers without painting a mask stroke.
      if (hitLayer && (hitLayer === textLayer || hitLayer === faceLayer)) {
        return;
      }
      safeSetPointerCapture(event.pointerId);
      if (mode === "marquee") {
        marqueeDraft = {
          startX: pos.x,
          startY: pos.y,
          endX: pos.x,
          endY: pos.y,
        };
        renderCursorRing();
        return;
      }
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
    if (marqueeDraft) {
      marqueeDraft = { ...marqueeDraft, endX: pos.x, endY: pos.y };
      renderCursorRing();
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
    if (marqueeDraft) {
      finishMarqueeSelection();
    }
    finishStroke();
  }

  function handleStagePointerLeave(): void {
    pointerPos = null;
    if (marqueeDraft) {
      finishMarqueeSelection();
    }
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

    if (key === "v") {
      event.preventDefault();
      onModeChange("select");
    } else if (key === "b") {
      event.preventDefault();
      onModeChange("brush");
    } else if (key === "m") {
      event.preventDefault();
      onModeChange("marquee");
    } else if (key === "e") {
      event.preventDefault();
      onModeChange("eraser");
    } else if (key === "h") {
      event.preventDefault();
      onModeChange("hand");
    } else if (
      (event.key === "Delete" || event.key === "Backspace") &&
      mode === "select" &&
      selectedObject
    ) {
      event.preventDefault();
      onDeleteSelectedObject?.();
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
      headlineGroupNode = null;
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
    void templateFocus;
    void snapshot.headline;
    void snapshot.faceLayer;
    void snapshot.subjectVisible;
    void snapshot.subjectTransform;
    void snapshot.colorAdjustments;
    void disabled;
    void isPanMode;
    void mode;
    void selectedObject;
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
      if (marqueeDraft) {
        marqueeDraft = null;
      }
    });
  });

  $effect(() => {
    void brushSize;
    void mode;
    void selectedObject;
    void disabled;
    void aiBusy;
    void isPanMode;
    renderCursorRing();
  });

  const canZoomOut = $derived(zoomPercent > VIEWER_MIN_ZOOM);
  const canZoomIn = $derived(zoomPercent < VIEWER_MAX_ZOOM);
  export function getZoomBounds() {
    return { canZoomIn, canZoomOut };
  }
</script>

<svelte:window onkeydown={handleWindowKeyDown} onkeyup={handleWindowKeyUp} />

<div class={cn("relative h-full w-full overflow-hidden", className)}>
  <div
    bind:this={stageHost}
    role="application"
    aria-label={m.tools_thumbnail_editor_title()}
    aria-busy={aiBusy}
    data-testid="thumbnail-composer-stage"
    data-aspect-ratio={snapshot.aspectRatio}
    data-tool-mode={mode}
    data-selected-object={selectedObject ?? ""}
    data-ai-busy={aiBusy ? "true" : "false"}
    onpointerdown={handleStagePointerDown}
    onpointermove={handleStagePointerMove}
    onpointerup={handleStagePointerUp}
    onpointercancel={handleStagePointerUp}
    onpointerleave={handleStagePointerLeave}
    onwheel={handleStageWheel}
    class={cn(
      "h-full w-full touch-none select-none",
      aiBusy
        ? "cursor-wait"
        : isPanning
          ? "cursor-grabbing"
          : isPanMode
            ? "cursor-grab"
            : disabled || mode === "select"
              ? "cursor-default"
              : mode === "marquee"
                ? "cursor-crosshair"
                : "cursor-none",
    )}
  ></div>

  {#if aiBusy && pointerPos}
    <div
      data-testid="thumbnail-ai-cursor-spinner"
      aria-hidden="true"
      class="pointer-events-none absolute z-30 flex -translate-x-1/2 -translate-y-1/2 items-center gap-1.5 rounded-full border border-border bg-card/95 px-2 py-1 text-[11px] font-medium text-foreground shadow-md backdrop-blur-xs"
      style={`left:${pointerPos.x}px;top:${pointerPos.y}px;`}
    >
      <LoaderCircleIcon class="size-3.5 shrink-0 animate-spin text-primary" />
      <span>{m.tools_thumbnail_ai_rendering_cursor_status()}</span>
    </div>
  {/if}
</div>
