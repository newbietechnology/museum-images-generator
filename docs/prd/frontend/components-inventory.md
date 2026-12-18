# Frontend: Shared Component Inventory

| Field | Value |
| :--- | :--- |
| **Domain** | `frontend/` · [PRD Index](../README.md) |
| **Scope** | Shared workspace, editor, thumbnail, and settings Svelte 5 components, prop contracts, and route consumers |

**Related docs**: [Frontend Architecture & Folders](./architecture-and-folders.md) · [UI Screen Specs](../ui/screen-specs.md) · [Paper MCP Workflow](../ui/paper-mcp-workflow.md) · [Canvas & Konva Specs](../ui/canvas-konva-specs.md)

---

## Component Inventory

> **Mandatory Paper Sync Policy**: Every new shared component below must reference its corresponding Paper (`paper.design`) artboard/frame during implementation and be linked to its Paper component via `set_component_link` (`importSource: "$lib/components/..."`) once verified. See [Paper MCP Workflow](../ui/paper-mcp-workflow.md).

| Component | Purpose | Key Props | Used By | Paper Sync Target (`set_component_link`) |
| :--- | :--- | :--- | :--- | :--- |
| `ToolLayout` *(composes `ToolUploadStep`, `ToolProcessLayout`, `ToolLoadingStep`, `ToolResultStep`)* | Shared 3-zone / 4-step workspace shell (header bar, viewport slot, options sidebar slot) | `title`, `toolRoute`, `batchCount?`, `onBack?` | All 6 tool pages | Full component link (mapped to tool `Home`/`Process`/`Result` & `Loading` frames) |
| `Dropzone` | OS drag-and-drop & file/folder picker with extension filtering | `accept`, `multiple`, `allowFolder`, `onFilesSelected` | All 6 tool pages | Full component link (tool `Home` upload frames) |
| `BeforeAfterSlider` | Split-view comparison canvas with zoom/pan & checkerboard alpha option | `beforeSrc`, `afterSrc`, `checkerboard?`, `zoom?` | Compress, Remove BG, Upscale | Full component link (tool `Process` / `Result` frames) |
| `OptionsSidebar` | Scrollable right control panel + standardized Output Folder/Suffix/Conflict & Export CTA | `outputConfig`, `disabled`, `onProcess`, `children` | All 6 tool pages | Full component link (`w-workspace-sidebar` `21rem`, tool `Process` frames) |
| `JobProgress` | Non-blocking progress bar, tile/item counter, and Cancel button | `job`, `onCancel` | All 6 tool pages | Full component link (`Loading` artboard) |
| `BatchQueueList` *(+ `BatchThumbnailGrid`)* | Scrollable file list / thumbnail strip with per-item status badges, byte-savings diff, & Explorer reveal | `items`, `onRemoveItem`, `onReveal` | Compress, Convert, Remove BG | Full component link (batch tool `Process` / `Result` frames) |
| `ModelRequiredBanner` | Prompts user when a required `.onnx`/`.gguf` model is missing; 1-click download/deep link | `feature`, `requiredModelId`, `onDownloadComplete` | Remove BG, Upscale, Erase, Thumbnail | Full component link (authored in `M0-UX-03`, linked once built) |
| `MaskEditor` | Konva canvas for painting erase masks, zoom/pan, and undo/redo | `imageSrc`, `brushSize`, `mode`, `onMaskExport` | Erase Object (`/remove-object`), Remove BG (`P1`) | Chrome & brush toolbar linked (`Hapus Object` `Process`); Konva layers governed by `canvas-konva-specs.md` |
| `ThumbnailComposer` | Konva `1280×720` editor for frames, templates, headlines, and subject cutout | `frameSrc`, `suggestions`, `onExport` | YouTube Thumbnail (`/thumbnail`) | Chrome & template presets linked (`Generate Thumbnail` `Edit`); Konva stage governed by `canvas-konva-specs.md` |
| `ModelCard` | Displays model name, size, license badge, status, Download/Delete/Set Default controls | `model`, `isDownloading`, `progress`, `onAction` | Settings (`/settings`) | Full component link (`Setting` → `Setting Model`) |
| `ThemeSwitcher` | Segmented control for `Light`, `Dark`, and `System` theme | `value`, `onChange` | Settings, Navbar quick toggle | Full component link (`Setting` → `Setting General`) |
| `LanguageSwitcher` | Switcher for Bahasa Indonesia (`id`) and English (`en`) | `value`, `onChange` | Settings | Full component link (`Setting` → `Setting General`) |

[← Back to PRD Index](../README.md)
