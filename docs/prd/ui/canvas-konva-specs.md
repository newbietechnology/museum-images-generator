# UI & Canvas: Konva Editor Specifications (`MaskEditor` & `ThumbnailComposer`)

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` & `frontend/` · [PRD Index](../README.md) |
| **Scope** | `konva` / `svelte-konva` layer stacks, DPI-normalized 1:1 export math, and undo/redo history for `/remove-object` and `/thumbnail` |

**Related docs**: [Erase Object Feature](../features/erase-object.md) · [YouTube Thumbnail Feature](../features/youtube-thumbnail.md) · [Interactions & Shortcuts](./interactions-a11y-i18n.md) · [Frontend Components](../frontend/components-inventory.md)

---

## 1. `MaskEditor` (`/remove-object` & `/remove-bg` P1 Brush)

- **Layer Stack**:
  1. `ImageLayer` (bottom): Active working image (original or latest inpaint pass), fitted cleanly into viewport and sized reactively to post-EXIF `(sourceWidth, sourceHeight)`.
  2. `MaskLayer` (middle, Konva `opacity: 1` with native `<canvas>` CSS `opacity: 0.5`, `#ec4899` magenta, clipped to `(0, 0, sourceWidth, sourceHeight)`): Konva vector `Konva.Line` / `Konva.Circle` strokes drawn at full `1.0` alpha (`globalCompositeOperation: 'source-over'` for Brush, `'destination-out'` for Eraser) so overlapping brush strokes never stack alpha and eraser strokes remove pixels cleanly at 100%, while the whole layer renders uniformly at 50% visual opacity over the image.
  3. `UiLayer` (top): Dual-stroke high-contrast brush cursor ring (`getCursorRingSpec` in `src/lib/utils/maskEditor.ts`):
     - Scaled screen diameter `Math.max(4, brushSize * stageScale)`.
     - High-contrast dual stroke: `1.5px` `#ffffff` inner stroke + `1px` `#09090b` outer stroke so the ring stays visible over both bright and dark images.
     - **Brush mode**: translucent magenta tint (`rgba(236, 72, 153, 0.18)`), solid ring.
     - **Eraser mode**: transparent fill (`transparent`), dashed ring (`[4, 3]`).
     - **Center dot**: rendered when scaled diameter `>= 24px` (`CURSOR_CENTER_DOT_MIN_PX`) for precise stroke alignment.
- **Stage Lifecycle & Stroke Stability (`MaskEditor.svelte`)**:
  - The Konva `Stage` mounts once per container element and resizes in place via `requestAnimationFrame`-throttled `ResizeObserver` (`stage.size(...)`) so layout shifts never destroy loaded image/mask layers or trigger `ResizeObserver` loops.
  - Active stroke `mode` and `brushSize` are captured at `pointerdown`, single clicks render an immediate round dot (`[x, y, x, y]`), and in-flight strokes finish cleanly before mode/disabled transitions.
- **Floating Zone 2 Toolbar (`MaskEditorToolbar.svelte`)**:
  - Sits centered at the top of the Zone 2 viewport (`bg-card/95 backdrop-blur-xs rounded-xl border border-border shadow-sm`) above the canvas; Zone 2b bottom bar carries zoom (`25%–400%`, Fit `0`) and pan hints.
  - Controls: Brush (`B`) / Eraser (`E`) segmented toggle (`aria-pressed`), vertical separator, adaptive brush size stepper (`-` / `[`, `<input type="range" min="5" max="200">`, `+` / `]`, `tabular-nums` `{size} px` readout), Undo (`Ctrl+Z`), Redo (`Ctrl+Y`), and Clear Mask. *(No mask visibility eye toggle.)*
  - **Adaptive `[` / `]` Brush Stepping (`stepBrushSize`)**: `5px` increments below `50px` (`5..50`) and `10px` increments from `50px..200px`, clamped strictly to `[5, 200]` (`default: 40px`).
- **Source-Resolution Mask Export**: To guarantee 1:1 pixel alignment regardless of viewport zoom or Windows DPI scaling (`devicePixelRatio`), `exportMask()` clones `MaskLayer` onto an offscreen canvas sized to `(sourceWidth, sourceHeight)` with `pixelRatio: 1` and exports a clean binary PNG mask (`0` = keep, `255` = erase) via IPC/temp file.
- **Undo / Redo Stack**: Stores immutable snapshots of stroke arrays AND completed inpaint pass image paths so `Ctrl+Z` / `Ctrl+Y` spans both drawing and multi-pass AI erasures.

---

## 2. `ThumbnailComposer` (`/thumbnail` — Paper `Edit` Frame)

- **Dual Aspect-Ratio Logical Stage & Composer Templates (`src/lib/utils/thumbnail.ts`, `ThumbnailTemplatePicker.svelte`)**: Toggles cleanly via the `Edit` sidebar (`Aspect Ratio`):
  - **`16:9` (Desktop / Standard YouTube, default)**: Fixed logical stage `1280×720`, exported at `pixelRatio = getThumbnailExportPixelRatio("16:9", stageDisplayWidth)` (`1280 / stageDisplayWidth`) so output is always exact `1280×720` (`< 2 MB`) regardless of viewport zoom or Windows `125%`/`150%` DPI. Built-in YouTube-standard presets (all keeping headlines clear of the bottom-right YouTube timestamp badge `x >= 80%, y >= 82%` and framing background cover-crop around each preset's focal point): **`Classic Hook`** (Subject Right + Bold Hook Left, subject-behind-text), **`Face Reaction`** (Subject Left + Bold Hook Right), **`Minimal Bold`** (Centered Big Face + Bottom Banner stopping at `x = 78%`), **`Split Comparison`** (Before/After split layout with top banner + divider wireframe), and **`Reaction & Focus`** (left reaction face + highlighted focus zone).
  - **`9:16` (Mobile / YouTube Shorts)**: Fixed logical stage `720×1280`, exported at `pixelRatio = getThumbnailExportPixelRatio("9:16", stageDisplayWidth)` (`720 / stageDisplayWidth`) so output is always exact `720×1280` (`< 2 MB`), auto-reflowing background cover-crop, harmonized face layer, and headline safe margins. Built-in preset: **`Shorts Spotlight`** (Shorts 9:16 Vertical Hook — top headline + center face, `bottom: 20%` and `right: 14%` safe-margin clearance for YouTube Shorts overlay controls).
  - **`< 2 MB` Export Size Guard (`evaluateExportSizeStatus`)**: Evaluates bytes against `2 MiB` (`2,097,152 B`) — `< 90%` (`ok`), `90%..<100%` (`near_limit`), and `>= 100%` (`over_limit`, `requiresJpegOptimization: true`).
- **Floating `Edit` Selection Bar (`ThumbnailEditSelectionBar.svelte`)**: Pairs `Selection tools` (`Select` `V`, `Brush` `B`, `Select Area` `M`, `Eraser` `E`, `Hand` `H` `role="group"`, `aria-pressed`) directly beside `Selection actions` (`Remove Selected` when an object is selected in `Select` mode, plus `Delete Object` / `Remove BG` `role="group"`), followed by adaptive `5px`/`10px` brush sizing (`5–200px` via `maskEditor.ts`, disabled while `Select`, `Hand`, or `Select Area` is active), Undo/Redo, and Clear Mask *(no mask visibility eye toggle)*. Uses `evaluateEditSelectionActions()` to disable `Delete Object` (`aria-describedby`) on `0` mask coverage or missing `LaMa / MI-GAN`, and `Remove BG` on missing `BiRefNet-lite`, with an inline `Open Model Settings` link (`/settings#models`).
- **Layer Stack**:
  1. `BackgroundLayer`: Selected/rendered video frame (or optional `P1` `FLUX.2-klein-4B` generated background) with cover-crop framing and color-grade/contrast filter controls.
  2. `SubjectLayer` (optional): Active subject cutout (`Remove BG` via `JobKind::RemoveBg` / `BiRefNet-lite`) aligned 1:1 over `BackgroundLayer` for text-behind-subject layouts.
  3. `FaceLayer` (optional): Harmonized user face cutout (`BiRefNet-lite` + `RealPLKSR` upscale + Rust CIELAB color/lighting match) with drag/scale/flip/rim-light controls.
  4. `TextLayer` (top or between background & subject): Editable headline text/pill layers with font, stroke/outline, and drop shadow.
  5. `SelectionMaskLayer` (optional, active when `Brush`/`Select Area`/`Eraser` selection mode is enabled): Reuses Section 1 `MaskEditor` invariants — Konva `opacity: 1` with native `<canvas>` CSS `opacity: 0.5` (`#ec4899` magenta), clipped to logical stage bounds (`1280×720` or `720×1280`), drawing freehand strokes (`Konva.Line`/`Konva.Circle`) and rectangular area selections (`shape: "rect"`, `Konva.Rect`) at `1.0` alpha (`'source-over'` for `Brush`/`Select Area`, `'destination-out'` for `Eraser`) so overlapping strokes never stack and `Eraser` clears pixels cleanly without half-fading. *(No mask visibility eye toggle.)*
  6. `UiLayer` (top, active in selection/object mode): Dual-stroke high-contrast brush/eraser cursor ring (`getCursorRingSpec` in `src/lib/utils/maskEditor.ts`) synced to active brush radius and zoom level, live high-contrast dashed marquee preview box during `Select Area` (`M`) drags, and a `Konva.Transformer` bounding-box / resize overlay attached to the currently selected object (`headline`, `face`, or `subject`) in `Select` (`V`) mode.
- **Cursor States, Object Selection (`Select`), Hand/Pan Mode & AI Rendering Loading Cursor**:
  - **Select Object (`V`)**: Shows `cursor-default`, locks mask drawing, and lets users click canvas layers (`headline`, `face`, `subject`) one by one to attach `Konva.Transformer` bounds/handles, drag/resize cleanly in 1:1 logical coordinates, deselect on empty background click, or remove via `Remove Selected` / `Delete` / `Backspace` (undoable via `Ctrl+Z`).
  - **Hand Tool (`H`) & Temporary Pan (`Space` / Middle Mouse)**: Shows `cursor-grab` on hover and `cursor-grabbing` while dragging, locks mask drawing, and locks `TextLayer`/`FaceLayer` Konva dragging so zoomed canvases pan smoothly without accidental edits.
  - **Select Area (`M`)**: Shows `cursor-crosshair` with a live dashed preview rectangle on `UiLayer` that commits directly into the 1:1 logical `SelectionMaskLayer`.
  - **AI Busy Loading Cursor (`aiBusy`)**: While `Edit With AI`, `Delete Object`, or `Remove BG` runs, sets `aria-busy="true"`, `data-ai-busy="true"`, and `cursor-wait` on the stage container, renders a `pointer-events-none` animated SVG spinner cursor pill tracking pointer position over the canvas, guards canvas mutations, keeps the sidebar **Cancel** button / `Esc` responsive, and resets cleanly on completion, error, or cancellation.
- **Selection Tools (`Select`, `Brush`, `Select Area`, `Eraser`, `Hand`) & Adjacent Selection Actions (`Delete Object` & `Remove BG`)**:
  - **Stage & Stroke Invariants**: Shares Section 1 lifecycle rules — single Konva `Stage` resized in place via `requestAnimationFrame`-throttled `ResizeObserver` (`stage.size(...)`, never tearing down layers on resize), `pointerdown`-captured mode/brush size (`5–200px`, adaptive `[`/`]` stepping, `V`/`B`/`M`/`E`/`H` mode switching), and single-click dot support.
  - **1:1 Logical Mask Export**: `exportLogicalMask()` and `exportInpaintMask()` render `SelectionMaskLayer` strokes and rectangular area selections onto an offscreen canvas (`pixelRatio: 1`) with bounding-box calculation (`bounds`), aligned 1:1 with the logical stage (`1280×720` / `720×1280`) for `Edit With AI` or inverse-mapped to source image dimensions for `JobKind::Inpaint`.
  - **Selection Actions Group (Directly Beside `Select` / `Brush` / `Select Area` / `Eraser` / `Hand`)**:
    - **`Delete Object`**: Disabled when mask coverage is `0` (nothing selected). Dispatches the existing **`JobKind::Inpaint`** job (`features/erase_object/`) from the frontend via `enqueue_job` using the exported source-aligned PNG mask and active image layer (zero cross-feature Rust imports), then replaces the target layer, clears the mask, and pushes an immutable snapshot onto Undo/Redo.
    - **`Remove BG`**: Dispatches the existing **`JobKind::RemoveBg`** job (`features/remove_bg/`) from the frontend via `enqueue_job` on the active image/subject layer (zero cross-feature Rust imports), populating/updating `SubjectLayer` and pushing an immutable snapshot onto Undo/Redo.
    - **Missing-Model Fallback**: If required local ONNX models (`lama-onnx` / `migan` for `Delete Object`, or `birefnet-lite` for `Remove BG`) are not installed, the affected action is disabled with a clear install prompt/link without blocking core `Edit` controls.
- **Re-Edit & Title Actions (`Edit` Frame)**:
  - **`Edit With AI` + `Generate AI`**: Sends the active blueprint + current preview + refinement prompt — plus the 1:1 logical `mask_png_base64` / `mask_bounds` and `generative_mode: true` whenever a selection mask is active and both `yt_generative` (`FLUX.2-klein-4B` + companions) and an installed compatible `stable_diffusion` runtime (`stable-diffusion.cpp`) are ready — to `JobKind::YtAnalyze` (`mode: "ai_edit"`). Backend composites generative pixel edits strictly inside the feathered brush/marquee mask over the base frame (preserving unselected pixels), updates `BackgroundLayer` (hiding stale `SubjectLayer` cutouts), applies blueprint template/accent/grade changes, and pushes a new immutable snapshot onto the Undo/Redo stack (`Ctrl+Z`/`Ctrl+Y`). When a mask is active without `FLUX.2-klein-4B` + `stable-diffusion.cpp`, updates headline/styling via local VLM, preserves the selection, and surfaces an actionable notice with `Delete Object`, `Remove BG`, and `Open Model Settings` (`/settings#models`). Any job failure surfaces both the localized message/recovery and the backend `error_message` detail in `ThumbnailComposerSidebar`.
  - **Bottom Bar**: **`Save File`** (atomic `save_images` / `AutoRename`, `< 2 MB` JPG auto-optimization guard) and **`Generate Video Title`** (3–5 AI-suggested video titles matching the edited thumbnail + video context).

---

## 3. Two-Tier High-Resolution Upscale Size Guard (`/enhance`)

Evaluated deterministically via `evaluateUpscaleSizeGuard(sourceWidth, sourceHeight, scale)` (`src/lib/utils/enhance.ts`) using `512px` tile estimation (`Math.max(1, Math.ceil(width / 512) * Math.ceil(height / 512))`):

- **Tier 0 (`<= 2048px` max source dimension)**: No warning (`tier: 'none'`).
- **Tier 1 (`2049px–4096px` max source dimension)**: Non-blocking inline warning banner (`tools_enhance_size_guard_warn_banner`) inside Zone 2 showing Source → Output `px` and `~N tiles`.
- **Scale Factor Slider**: Discrete slider with 5 stops (`2x · 4x · 6x · 8x · 10x`, `UPSCALE_SCALE_STEPS`).
- **Tier 2 (`> 4096px` max source dimension)**: Blocking `Dialog` (`UpscaleSizeGuardModal.svelte`) displaying a warning badge (`bg-warning-subtle`), `Source` and `Estimated Output` dimensions (`tabular-nums`), `~N tiles` estimate, **Cancel** (`Esc`), conditional **Switch to 2x** (rendered **only** when `scale > 2`), and **Continue Anyway** (`destructive`).

[← Back to PRD Index](../README.md)
