# UI: Per-Screen Specifications

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` · [PRD Index](../README.md) |
| **Scope** | Route-by-route component mapping, primary actions, and screen-specific states for Home, all 6 tools, and Settings |

**Related docs**: [Navigation & Layouts](./navigation-and-layouts.md) · [Paper MCP Workflow](./paper-mcp-workflow.md) · [Canvas & Konva Specs](./canvas-konva-specs.md) · [Frontend Components](../frontend/components-inventory.md) · [Core Workspace](../features/core-workspace.md) · [Settings](../features/settings.md)

---

## Screen Matrix

> Every route below must reference its mapped Paper artboard/frames via Paper MCP (`export_jsx`, `get_computed_styles`) during implementation and link reusable components via `set_component_link`. See [Paper MCP Workflow](./paper-mcp-workflow.md).

| Screen | Route | Paper Artboard & Frames | Key Components | Primary Actions | Screen-Specific States |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Home Catalog** | `/` | `Home` | `Navbar`, `HomeHero`, `ToolCategoryTabs`, `ToolCard` grid, `ToolPagination` | Filter by category (`All`, `Edit`, `Convert`, `Create`, `AI`); launch a tool card; open Settings. | Filtered empty state (if search/filter added); hardware/model readiness indicator (optional subtle badge). |
| **Compress** | `/compress` | `Kompress Img` (`Home`, `Process`, `Result`) | `ToolLayout`, `Dropzone`, `BeforeAfterSlider`, `BatchQueueList`, `OptionsSidebar` (`showOutputSettings={false}`) | Choose preset (`Balanced`, `Max`, `Lossless`), output format, quality slider, lossless/EXIF-strip/keep-original toggles, compress *(delegates output folder/suffix/conflict to global Settings; no per-screen Max Dimension or Output Settings section)*. | Circular donut byte-size & `%` savings readout (`4.2 MB → 380 KB, -91%`); warning if compressed size exceeds original. |
| **Remove Background** | `/remove-bg` | `Remove BG` (`Home`, `Process`, `Result`) | `ToolLayout`, `Dropzone`, `BeforeAfterSlider` (checkerboard), `ModelRequiredBanner`, `BatchQueueList` | Pick model (`BiRefNet-lite` / `IS-Net`), output BG (`Transparent`, `Solid`, `Image`), refine edge / brush (`P1`), export. | Model missing banner; checkerboard transparency toggle; batch per-item status badges. |
| **Convert** | `/convert` | `Konversi Format` (`Home`, `Process`, `Result`) | `ToolLayout`, `Dropzone`, `BatchQueueList`, `OptionsSidebar` (`showOutputSettings={false}`), `ToolResultStep` (`onSave`) | Select target format (`PNG`, `JPEG`, `WebP`, `AVIF`, `BMP`, `TIFF`, `ICO`, `GIF`), conditional quality/lossless/EXIF-strip/ICO sizes, convert, save image(s) via native Save/Folder dialog (`save_images`, `Ctrl+S`) *(auto-flattens transparency to white on JPEG/BMP; delegates output folder/suffix/conflict to global Settings; no per-screen Alpha Fill, Keep Folder Structure, Output Settings, Reveal in Explorer, or sidebar Opsi button)*. | Multi-size `.ico` size checkboxes; animated GIF / multi-page TIFF first-frame warnings; inline post-save feedback banner. |
| **Upscale** | `/enhance` | `Echanced Img` (`Home`, `Process`, `Result`) | `ToolLayout`, `Dropzone`, `BeforeAfterSlider`, `ModelRequiredBanner`, `JobProgress` | Pick scale (`2x`/`4x`/`6x`/`8x`/`10x`), pick model (`realesr-general-x4v3` / `RealESRGAN_x4plus`), upscale, zoom compare, export. | Tile progress (`Tile 4/16`); size-guard confirmation modal above `4096px`; hard backend cap at `16,384px` (`16,383px` WebP). |
| **Erase Object** | `/remove-object` | `Hapus Object` (`Home`, `Process`, `Result`) | `ToolLayout`, `Dropzone`, `MaskEditor` (`konva`), `OptionsSidebar` | Paint mask, switch brush/eraser, adjust brush size, undo/redo, run Erase (`MI-GAN` / `LaMa`), multi-pass, export. | Unsaved pass guard when opening a new image; large-mask recommendation tip for `LaMa`. |
| **YouTube Thumbnail** | `/thumbnail` | `Generate Thumbnail` (`process 1`–`process 4`, `result`, `Edit`) | URL bar + disclaimer, official thumb quick cards, ranked frame strip, `ThumbnailComposer` (`konva` 1280×720) | Paste URL, download official thumbs OR run local video analysis, pick frame + AI headline, style text/cutout, export `< 2 MB`. | Network offline error; VLM-missing fallback notice; live `< 2 MB` export size indicator. |
| **Settings** | `/settings` | `Setting` (`Setting General`, `Setting Hardware`, `Setting Runtime`, `Setting Model`, `Setting About`) | 5-tab panel (`General`, `Hardware`, `Runtime`, `Model`, `About`), `SettingsHardwareTab`, `SettingsRuntimeTab`, `RuntimeCard`, `ModelStorageSelector`, `ModelCard` list, `ThemeSwitcher`, `LanguageSwitcher` | Inspect CPU SIMD/RAM/VRAM/GPU hardware cards; select active runtime, toggle auto-update, switch `Stable`/`Beta` channel, search/filter & download/update third-party `llama.cpp` runtime packs; pick canonical `model_storage_dir` folder and browse/download/delete/default local AI models; change theme/locale/font size/output path, update `yt-dlp`, clear cache. | Active model & runtime download progress bars with Pause/Cancel; SHA-256 verification status; `✓ Compatible` / `Latest version` / `Non Compatible` hardware & engine badges; disk usage meter. |
| **Shared Loading** | Shared Step 3 | `Loading` | `ToolLoadingStep`, `JobProgress` | Monitor `%` / batch item / tile progress; **Cancel** (`Esc`). | Non-blocking circular/bar progress with elapsed timer and immediate cancel confirmation. |
| **Maintenance** | `/maintenance` | `Maintanance Page` | `LayoutBackground`, maintenance status card | Return to Home catalog (`/`). | Centered single-column fallback view for upcoming or disabled tools. |

[← Back to PRD Index](../README.md)
