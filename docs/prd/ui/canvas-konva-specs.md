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
  2. `MaskLayer` (middle, `opacity: 0.5`): Offscreen/Konva vector `Konva.Line` strokes drawn in magenta/red (`globalCompositeOperation: 'source-over'` for Brush, `'destination-out'` for Eraser).
  3. `UiLayer` (top): Custom brush cursor ring reflecting current scaled radius (`brushSize * stageScale`).
- **Source-Resolution Mask Export**: To guarantee 1:1 pixel alignment regardless of viewport zoom or Windows DPI scaling (`devicePixelRatio`), `exportMask()` clones `MaskLayer` onto an offscreen canvas sized to `(sourceWidth, sourceHeight)` with `pixelRatio: 1` and exports a clean binary PNG mask (`0` = keep, `255` = erase) via IPC/temp file.
- **Undo / Redo Stack**: Stores immutable snapshots of stroke arrays AND completed inpaint pass image paths so `Ctrl+Z` / `Ctrl+Y` spans both drawing and multi-pass AI erasures.

---

## 2. `ThumbnailComposer` (`/thumbnail`)

- Fixed logical stage dimensions `1280×720` scaled visually to fit the viewport (`scaleX = scaleY`).
- Supports background frame layer, optional cutout subject layer (via Remove BG), text/pill layers with stroke + shadow, and exports at `pixelRatio = 1280 / stageDisplayWidth` so output is always exact `1280×720`.

[← Back to PRD Index](../README.md)
