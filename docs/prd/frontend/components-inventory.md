# Frontend: Shared Component Inventory

| Field | Value |
| :--- | :--- |
| **Domain** | `frontend/` · [PRD Index](../README.md) |
| **Scope** | Shared workspace, editor, thumbnail, and settings Svelte 5 components, prop contracts, and route consumers |

**Related docs**: [Frontend Architecture & Folders](./architecture-and-folders.md) · [UI Screen Specs](../ui/screen-specs.md) · [Paper MCP Workflow](../ui/paper-mcp-workflow.md) · [Canvas & Konva Specs](../ui/canvas-konva-specs.md)

---

## Baseline Linked Components (`M0-UX-04`)

Verified repository components currently authored and linked in Paper (`Musseum Image Generator`) via `set_component_link`:

| Component | `filePath` | `exportName` | `importSource` | Verified Call Site | Paper Link Status |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `Button` | `src/lib/components/ui/button/index.ts` | `Button` | `$lib/components/ui/button` | `src/lib/components/home/ToolCategoryTabs.svelte` | **Linked** (`M0-UX-04`) |
| `ToolCard` | `src/lib/components/home/ToolCard.svelte` | `default` | `$lib/components/home/ToolCard.svelte` | `src/lib/components/home/HomeToolCatalog.svelte` | **Linked** (`M0-UX-04`) |
| `Navbar` | `src/lib/components/Navbar.svelte` | `default` | `$lib/components/Navbar.svelte` | `src/lib/components/layout/LayoutBackground.svelte` | **Linked** (`M0-UX-04`) |

---

## Shared Component Inventory (Planned `M0`–`M4`)

> **Route Component-Blocking & Hooks Placement**: Keep `src/routes/**/+page.svelte` thin rather than holding monolithic UI blocks. Decompose distinct or growing route UI sections into focused, reusable `.svelte` components under `src/lib/components/<route-name>/<ComponentName>.svelte` (e.g., `home/`, `settings/`, `thumbnail/`), while cross-route shared building blocks live in `ui/`, `workspace/`, `editor/`, `layout/`, and `support/`. Extract any reusable route UI hook/composable logic into `src/lib/hooks/*.svelte.ts` (Svelte 5 Runes) instead of writing it inline in `src/routes/`.
>
> **Mandatory Paper Sync Policy**: Every new shared component below must reference its corresponding Paper (`paper.design`) artboard/frame during implementation and be linked to its Paper component via `set_component_link` (`importSource: "$lib/components/..."`) once verified. Never commit raw Paper node/component IDs. See [Paper MCP Workflow](../ui/paper-mcp-workflow.md).

| Component | Purpose | Key Props | Used By | Target `importSource` (`exportName`) | Paper Sync Target & Status |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `ToolLayout` *(composes `ToolUploadStep`, `ToolProcessLayout`, `ToolLoadingStep`, `ToolResultStep`)* | Shared 3-zone / 4-step workspace shell (header bar, viewport slot, options sidebar slot) | `title`, `modeBadge?`, `batchCount?`, `onBack?`, `banner?`, `batchStrip?`, `toolbar?`, `sidebar?` | All 6 tool pages | `$lib/components/workspace/ToolProcessLayout.svelte` (`default`) | **Linked** (`M0-FE-03`) — `ToolProcessLayout` & `ToolResultStep` linked; mapped to tool `Home`/`Process`/`Result` & `Standard States` |
| `Dropzone` | OS drag-and-drop & file/folder picker with extension filtering | `accept`, `multiple`, `allowFolder`, `onFilesSelected`, `onFolderSelected?` | All 6 tool pages | `$lib/components/workspace/Dropzone.svelte` (`default`) | **Linked** (`M0-FE-03`) — tool `Home` upload & `Standard States` Empty |
| `BeforeAfterSlider` | Split-view comparison canvas with zoom/pan & checkerboard alpha option | `beforeSrc`, `afterSrc`, `checkerboard?`, `zoom?` | Compress, Remove BG, Upscale | `$lib/components/workspace/BeforeAfterSlider.svelte` (`default`) | **Linked** (`M0-FE-04`) — tool `Process`/`Result` & `Standard States` Result |
| `OptionsSidebar` | Scrollable right control panel + optional standardized Output Folder/Suffix/Conflict (`showOutputSettings`, hidden on `/compress` & `/convert`) & Export CTA | `outputConfig`, `onOutputConfigChange`, `showOutputSettings?`, `disabled`, `onProcess`, `children`, `footer?` | All 6 tool pages | `$lib/components/workspace/OptionsSidebar.svelte` (`default`) | **Linked** (`M0-FE-03`) — `w-workspace-sidebar` (`21rem`), tool `Process` frames |
| `JobProgress` | Non-blocking progress bar, tile/item counter, and Cancel button | `job`, `onCancel` | All 6 tool pages | `$lib/components/workspace/JobProgress.svelte` (`default`) | **Linked** (`M0-FE-04`) — `Standard States` Loading |
| `BatchQueueList` *(+ `BatchThumbnailGrid`)* | Scrollable file list / thumbnail strip with per-item status badges, byte-savings diff, & Explorer reveal | `items`, `selectedId?`, `disabled?`, `onSelectItem?`, `onRemoveItem?`, `onReveal?` | Compress, Convert, Remove BG | `$lib/components/workspace/BatchQueueList.svelte` (`default`) | **Implemented** (`M1-FE-01`) — batch tool `Process`/`Result` frames *(Paper authoring/linking deferred)* |
| `ModelRequiredBanner` | Prompts user when a required `.onnx`/`.gguf` model is missing; 1-click download/deep link | `feature`, `requiredModelId?`, `onDownloadComplete?` | Remove BG, Upscale, Erase, Thumbnail | `$lib/components/workspace/ModelRequiredBanner.svelte` (`default`) | **Implemented** (`M2-FE-02`) — `Standard States` Model-Required *(Paper linking pending)* |
| `MaskEditorToolbar` | Floating Zone 2 brush/eraser toolbar with adaptive `[`/`]` sizing (`5–200px`), mask visibility toggle, Undo/Redo, and Clear Mask | `mode`, `brushSize`, `maskVisible?`, `canUndo?`, `canRedo?`, `hasMask?`, `disabled?`, `onModeChange`, `onBrushSizeChange`, `onToggleMaskVisibility?`, `onUndo`, `onRedo`, `onClearMask`, `class?` | `MaskEditor` (`/remove-object`, `/remove-bg` `P1`) | `$lib/components/editor/MaskEditorToolbar.svelte` (`default`) | **Linked** (`M3-UX-01`) — `Hapus Object` `Process — Light/Dark (M3-UX-01)` |
| `UpscaleSizeGuardModal` | Blocking Tier 2 (`> 4096px`) high-res upscale confirmation `Dialog` with Source → Output dimensions, `~N tiles` estimate, conditional `Switch to 2x`, `Cancel`, and `Continue Anyway` | `open` (`$bindable`), `sourceWidth`, `sourceHeight`, `scale`, `onConfirm`, `onCancel`, `onSwitchTo2x?` | Upscale (`/enhance`) | `$lib/components/enhance/UpscaleSizeGuardModal.svelte` (`default`) | **Linked** (`M3-UX-01`) — `Echanced Img` `Process + Size Guard — Light/Dark (M3-UX-01)` |
| `MaskEditor` | Konva canvas for painting erase masks, zoom/pan, and undo/redo | `imageSrc`, `brushSize`, `mode`, `onMaskExport` | Erase Object (`/remove-object`), Remove BG (`P1`) | `$lib/components/editor/MaskEditor.svelte` (`default`) | Planned (`M3-FE-02`) — chrome & toolbar (`Hapus Object` `Process`); Konva per `canvas-konva-specs.md` |
| `ThumbnailComposer` | Konva `1280×720` editor for frames, templates, headlines, and subject cutout | `frameSrc`, `suggestions`, `onExport` | YouTube Thumbnail (`/thumbnail`) | `$lib/components/thumbnail/ThumbnailComposer.svelte` (`default`) | Planned (`M4-FE-02`) — chrome & presets (`Generate Thumbnail` `Edit`); Konva per `canvas-konva-specs.md` |
| `ModelCard` | Displays model name, size, license badge, status, Download/Pause/Cancel/Reveal Location/Delete/Set Default controls | `model`, `progress?`, `isPaused?`, `isBusy?`, `errorMessage?`, action callbacks | Settings (`/settings`) | `$lib/components/settings/ModelCard.svelte` (`default`) | **Implemented** (`M2-FE-01`) — `Setting` → `Setting Model` *(Paper linking pending)* |
| `ModelStorageSelector` | Displays active canonical `model_storage_dir` path, disk usage, **Import Local Model** (`.onnx`/`.gguf`), and **Change Folder** native picker synced to `settings.json` | `storageDir`, `totalBytes`, `onChangeFolder`, `onImportModel` | Settings (`/settings` `Model` tab) | `$lib/components/settings/ModelStorageSelector.svelte` (`default`) | **Implemented** (`M2-FE-01`) — `Setting` → `Setting Model` *(Paper linking pending)* |
| `SettingsHardwareTab` | Renders CPU compatibility/SIMD (`x86_64`, `AVX`, `AVX2`) card, Memory Capacity (`RAM`/`VRAM`) card, and GPU acceleration card | `hardwareInfo`, `loading`, `onRefresh` | Settings (`/settings` `Hardware` tab) | `$lib/components/settings/SettingsHardwareTab.svelte` (`default`) | Planned (`M2-FE-03`) — `Setting` → `Setting Hardware` |
| `SettingsRuntimeTab` | Renders `Max Concurrent Jobs` (`1–4`) & `Temporary Cache` cleanup (`M2-FE-01`), plus Runtime Selections (active runtime dropdown, auto-update toggle, `Stable`/`Beta` channel + Check for updates) and searchable/filterable `Engines & Frameworks` list (`M2-FE-03`) | `maxConcurrentJobs`, `onMaxConcurrentJobsChange`, `onClearCache`, *(runtime packs in `M2-FE-03`)* | Settings (`/settings` `Runtime` tab) | `$lib/components/settings/SettingsRuntimeTab.svelte` (`default`) | **Implemented (base)** (`M2-FE-01`) / Runtime packs planned (`M2-FE-03`) — `Setting` → `Setting Runtime` |
| `RuntimeCard` | Displays third-party runtime engine (`CPU`/`ROCm`/`Vulkan`/`CUDA` `llama.cpp`) version (`old → new`), release notes, `Latest version` / `Non Compatible` status, size, and Download/Update progress | `runtime`, `progress`, `onInstall`, `onSelect` | `SettingsRuntimeTab` | `$lib/components/settings/RuntimeCard.svelte` (`default`) | Planned (`M2-FE-03`) — `Setting` → `Setting Runtime` |
| `ThemeSwitcher` | Segmented control for `Light`, `Dark`, and `System` theme | `value`, `onChange` | Settings, Navbar quick toggle | `$lib/components/settings/ThemeSwitcher.svelte` (`default`) | **Implemented** (`M0-FE-02`) — `Setting` → `Setting General` |
| `LanguageSwitcher` | Switcher for Bahasa Indonesia (`id`) and English (`en`) | `value`, `onChange` | Settings | `$lib/components/settings/LanguageSwitcher.svelte` (`default`) | **Implemented** (`M0-FE-02`) — `Setting` → `Setting General` |
| `HelpFab` | Persistent bottom-right floating action button (`fixed bottom-4 right-4 z-50`) opening the global Help / CS modal | *(internal `open` state)* | Root `+layout.svelte` (below `{@render children()}`) | `$lib/components/support/HelpFab.svelte` (`default`) | **Implemented** (`M0-FE-06`) — global shell utility |
| `HelpModal` | Bug-report `Dialog` with validated email, description, optional screenshot picker (`@tauri-apps/plugin-dialog`), auto-route (`page.url.pathname`), and default-checked sanitized `app.log` toggle | `open` (`$bindable`) | `HelpFab.svelte` | `$lib/components/support/HelpModal.svelte` (`default`) | **Implemented** (`M0-FE-06`) — uses `Dialog` primitive |
| `Dialog` *(UI primitive)* | Minimal `shadcn-svelte` / `bits-ui` dialog wrapper matching `sheet/`'s `rhea` styling (zero new npm packages) | `open`, `children`, standard `bits-ui` props | `HelpModal.svelte`, future modals | `$lib/components/ui/dialog` (`Dialog`, `DialogContent`, etc.) | **Implemented** (`M0-FE-06`) — domain-agnostic primitive |

[← Back to PRD Index](../README.md)
