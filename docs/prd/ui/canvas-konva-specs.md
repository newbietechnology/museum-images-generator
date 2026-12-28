# UI & Canvas: Konva Editor Specifications (`MaskEditor` & `ThumbnailComposer`)

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` & `frontend/` · [PRD Index](../README.md) |
| **Scope** | `konva` / `svelte-konva` layer stacks, DPI-normalized 1:1 export math, and undo/redo history for `/remove-object` and `/thumbnail` |

**Related docs**: [Erase Object Feature](../features/erase-object.md) · [YouTube Thumbnail Feature](../features/youtube-thumbnail.md) · [Interactions & Shortcuts](./interactions-a11y-i18n.md) · [Frontend Components](../frontend/components-inventory.md)

---

## 1. `MaskEditor` (`/remove-object` & `/remove-bg` P1 Brush)

- **Layer Stack**:
  1. `ImageLayer` (bottom): Active working image (original or latest inpaint pass), fitted cleanly into viewport.
  2. `MaskLayer` (middle, `opacity: 0.5`, `#ec4899` magenta): Offscreen/Konva vector `Konva.Line` strokes drawn in magenta (`globalCompositeOperation: 'source-over'` for Brush, `'destination-out'` for Eraser). Supports instant visibility toggle (`50%` / hidden) via the toolbar eye button without clearing strokes.
  3. `UiLayer` (top): Dual-stroke high-contrast brush cursor ring (`getCursorRingSpec` in `src/lib/utils/maskEditor.ts`):
     - Scaled screen diameter `Math.max(4, brushSize * stageScale)`.
     - High-contrast dual stroke: `1.5px` `#ffffff` inner stroke + `1px` `#09090b` outer stroke so the ring stays visible over both bright and dark images.
     - **Brush mode**: translucent magenta tint (`rgba(236, 72, 153, 0.18)`), solid ring.
     - **Eraser mode**: transparent fill (`transparent`), dashed ring (`[4, 3]`).
     - **Center dot**: rendered when scaled diameter `>= 24px` (`CURSOR_CENTER_DOT_MIN_PX`) for precise stroke alignment.
- **Floating Zone 2 Toolbar (`MaskEditorToolbar.svelte`)**:
  - Sits centered at the top of the Zone 2 viewport (`bg-card/95 backdrop-blur-xs rounded-xl border border-border shadow-sm`) above the canvas; Zone 2b bottom bar carries zoom (`25%–400%`, Fit `0`) and pan hints.
  - Controls: Brush (`B`) / Eraser (`E`) segmented toggle (`aria-pressed`), vertical separator, adaptive brush size stepper (`-` / `[`, `<input type="range" min="5" max="200">`, `+` / `]`, `tabular-nums` `{size} px` readout), optional Mask Visibility toggle (`Eye` / `EyeOff`), Undo (`Ctrl+Z`), Redo (`Ctrl+Y`), and Clear Mask.
  - **Adaptive `[` / `]` Brush Stepping (`stepBrushSize`)**: `5px` increments below `50px` (`5..50`) and `10px` increments from `50px..200px`, clamped strictly to `[5, 200]` (`default: 40px`).
- **Source-Resolution Mask Export**: To guarantee 1:1 pixel alignment regardless of viewport zoom or Windows DPI scaling (`devicePixelRatio`), `exportMask()` clones `MaskLayer` onto an offscreen canvas sized to `(sourceWidth, sourceHeight)` with `pixelRatio: 1` and exports a clean binary PNG mask (`0` = keep, `255` = erase) via IPC/temp file.
- **Undo / Redo Stack**: Stores immutable snapshots of stroke arrays AND completed inpaint pass image paths so `Ctrl+Z` / `Ctrl+Y` spans both drawing and multi-pass AI erasures.

---

## 2. `ThumbnailComposer` (`/thumbnail`)

- Fixed logical stage dimensions `1280×720` scaled visually to fit the viewport (`scaleX = scaleY`).
- Supports background frame layer, optional cutout subject layer (via Remove BG), text/pill layers with stroke + shadow, and exports at `pixelRatio = 1280 / stageDisplayWidth` so output is always exact `1280×720`.

---

## 3. Two-Tier High-Resolution Upscale Size Guard (`/enhance`)

Evaluated deterministically via `evaluateUpscaleSizeGuard(sourceWidth, sourceHeight, scale)` (`src/lib/utils/enhance.ts`) using `512px` tile estimation (`Math.max(1, Math.ceil(width / 512) * Math.ceil(height / 512))`):

- **Tier 0 (`<= 2048px` max source dimension)**: No warning (`tier: 'none'`).
- **Tier 1 (`2049px–4096px` max source dimension)**: Non-blocking inline warning banner (`tools_enhance_size_guard_warn_banner`) inside Zone 2 showing Source → Output `px` and `~N tiles`.
- **Scale Factor Slider**: Discrete slider with 5 stops (`2x · 4x · 6x · 8x · 10x`, `UPSCALE_SCALE_STEPS`).
- **Tier 2 (`> 4096px` max source dimension)**: Blocking `Dialog` (`UpscaleSizeGuardModal.svelte`) displaying a warning badge (`bg-warning-subtle`), `Source` and `Estimated Output` dimensions (`tabular-nums`), `~N tiles` estimate, **Cancel** (`Esc`), conditional **Switch to 2x** (rendered **only** when `scale > 2`), and **Continue Anyway** (`destructive`).

[← Back to PRD Index](../README.md)
