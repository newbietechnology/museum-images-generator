# UI: Per-Screen Specifications

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` · [PRD Index](../README.md) |
| **Scope** | Route-by-route component mapping, primary actions, and screen-specific states for Home, all 6 tools, and Settings |

**Related docs**: [Navigation & Layouts](./navigation-and-layouts.md) · [Canvas & Konva Specs](./canvas-konva-specs.md) · [Frontend Components](../frontend/components-inventory.md) · [Core Workspace](../features/core-workspace.md) · [Settings](../features/settings.md)

---

## Screen Matrix

| Screen | Route | Key Components | Primary Actions | Screen-Specific States |
| :--- | :--- | :--- | :--- | :--- |
| **Home Catalog** | `/` | `Navbar`, `HomeHero`, `ToolCategoryTabs`, `ToolCard` grid, `ToolPagination` | Filter by category (`All`, `Edit`, `Convert`, `Create`, `AI`); launch a tool card; open Settings. | Filtered empty state (if search/filter added); hardware/model readiness indicator (optional subtle badge). |
| **Compress** | `/compress` | `ToolLayout`, `Dropzone`, `BeforeAfterSlider`, `BatchQueueList`, `OptionsSidebar` | Choose preset (`Balanced`, `Max`, `Lossless`), quality slider, EXIF strip, max dimension, export. | Live byte-size diff (`4.2 MB → 380 KB, -91%`); warning if compressed size exceeds original. |
| **Remove Background** | `/remove-bg` | `ToolLayout`, `Dropzone`, `BeforeAfterSlider` (checkerboard), `ModelRequiredBanner`, `BatchQueueList` | Pick model (`BiRefNet-lite` / `IS-Net`), output BG (`Transparent`, `Solid`, `Image`), refine edge / brush (`P1`), export. | Model missing banner; checkerboard transparency toggle; batch per-item status badges. |
| **Convert** | `/convert` | `ToolLayout`, `Dropzone`, `BatchQueueList`, `OptionsSidebar` | Select target format (`PNG`, `JPEG`, `WebP`, `AVIF`, `BMP`, `TIFF`, `ICO`, `GIF`), fill color / ICO sizes, keep folder tree, convert. | Multi-size `.ico` size checkboxes; alpha-to-non-alpha warning + fill color picker. |
| **Upscale** | `/enhance` | `ToolLayout`, `Dropzone`, `BeforeAfterSlider`, `ModelRequiredBanner`, `JobProgress` | Pick scale (`2x`/`4x`), pick model (`realesr-general-x4v3` / `RealESRGAN_x4plus`), upscale, zoom compare, export. | Tile progress (`Tile 4/16`); size-guard confirmation modal above `4096px`. |
| **Erase Object** | `/remove-object` | `ToolLayout`, `Dropzone`, `MaskEditor` (`konva`), `OptionsSidebar` | Paint mask, switch brush/eraser, adjust brush size, undo/redo, run Erase (`MI-GAN` / `LaMa`), multi-pass, export. | Unsaved pass guard when opening a new image; large-mask recommendation tip for `LaMa`. |
| **YouTube Thumbnail** | `/thumbnail` | URL bar + disclaimer, official thumb quick cards, ranked frame strip, `ThumbnailComposer` (`konva` 1280×720) | Paste URL, download official thumbs OR run local video analysis, pick frame + AI headline, style text/cutout, export `< 2 MB`. | Network offline error; VLM-missing fallback notice; live `< 2 MB` export size indicator. |
| **Settings** | `/settings` | Tabbed panel (`Models`, `Appearance`, `Language`, `General`, `About`), `ModelCard` list, `ThemeSwitcher`, `LanguageSwitcher` | Download/verify/delete/default models, switch EP (`Auto`/`DirectML`/`CPU`), change theme/locale/output path, update `yt-dlp`, clear cache. | Active download progress bar with Pause/Cancel; SHA-256 verification status; disk usage meter. |

[← Back to PRD Index](../README.md)
