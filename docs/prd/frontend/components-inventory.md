# Frontend: Shared Component Inventory

| Field | Value |
| :--- | :--- |
| **Domain** | `frontend/` · [PRD Index](../README.md) |
| **Scope** | Shared workspace, editor, thumbnail, and settings Svelte 5 components, prop contracts, and route consumers |

**Related docs**: [Frontend Architecture & Folders](./architecture-and-folders.md) · [UI Screen Specs](../ui/screen-specs.md) · [Canvas & Konva Specs](../ui/canvas-konva-specs.md)

---

## Component Inventory

| Component | Purpose | Key Props | Used By |
| :--- | :--- | :--- | :--- |
| `ToolLayout` | Shared 3-zone workspace shell (header bar, viewport slot, options sidebar slot) | `title`, `toolRoute`, `batchCount?`, `onBack?` | All 6 tool pages |
| `Dropzone` | OS drag-and-drop & file/folder picker with extension filtering | `accept`, `multiple`, `allowFolder`, `onFilesSelected` | All 6 tool pages |
| `BeforeAfterSlider` | Split-view comparison canvas with zoom/pan & checkerboard alpha option | `beforeSrc`, `afterSrc`, `checkerboard?`, `zoom?` | Compress, Remove BG, Upscale |
| `OptionsSidebar` | Scrollable right control panel + standardized Output Folder/Suffix/Conflict & Export CTA | `outputConfig`, `disabled`, `onProcess`, `children` | All 6 tool pages |
| `JobProgress` | Non-blocking progress bar, tile/item counter, and Cancel button | `job`, `onCancel` | All 6 tool pages |
| `BatchQueueList` | Scrollable file list with per-item status badges, byte-savings diff, & Explorer reveal | `items`, `onRemoveItem`, `onReveal` | Compress, Convert, Remove BG |
| `ModelRequiredBanner` | Prompts user when a required `.onnx`/`.gguf` model is missing; 1-click download/deep link | `feature`, `requiredModelId`, `onDownloadComplete` | Remove BG, Upscale, Erase, Thumbnail |
| `MaskEditor` | Konva canvas for painting erase masks, zoom/pan, and undo/redo | `imageSrc`, `brushSize`, `mode`, `onMaskExport` | Erase Object (`/remove-object`), Remove BG (`P1`) |
| `ThumbnailComposer` | Konva `1280×720` editor for frames, templates, headlines, and subject cutout | `frameSrc`, `suggestions`, `onExport` | YouTube Thumbnail (`/thumbnail`) |
| `ModelCard` | Displays model name, size, license badge, status, Download/Delete/Set Default controls | `model`, `isDownloading`, `progress`, `onAction` | Settings (`/settings`) |
| `ThemeSwitcher` | Segmented control for `Light`, `Dark`, and `System` theme | `value`, `onChange` | Settings, Navbar quick toggle |
| `LanguageSwitcher` | Switcher for Bahasa Indonesia (`id`) and English (`en`) | `value`, `onChange` | Settings |

[← Back to PRD Index](../README.md)
