# UI: Navigation, Workspace Layout & Standard States

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` · [PRD Index](../README.md) |
| **Scope** | Information architecture, 3-zone desktop geometry, 4-step shared workspace flow (`M0-FE-03`), responsive rules, and standard UI states |

**Related docs**: [Screen Specs](./screen-specs.md) · [Design System](./design-system.md) · [Paper MCP Workflow](./paper-mcp-workflow.md) · [Core Workspace Feature](../features/core-workspace.md) · [Frontend Components](../frontend/components-inventory.md)

---

## 1. Information Architecture & Navigation Flow

```mermaid
flowchart TD
    HOME["Home Catalog (/) — Category Tabs & 6 Tool Cards"]
    NAV["Top Navbar — Brand Home, Recent History (P1), Theme Quick Toggle, Settings"]
    NAV --> HOME
    NAV --> SET["Settings (/settings)"]

    HOME --> T1["Compress (/compress)"]
    HOME --> T2["Remove BG (/remove-bg)"]
    HOME --> T3["Convert (/convert)"]
    HOME --> T4["Upscale (/enhance)"]
    HOME --> T5["Erase Object (/remove-object)"]
    HOME --> T6["YouTube Thumbnail (/thumbnail)"]

    T2 -. "If Model Missing" .-> SET_MOD["Settings: Model Tab (#models)"]
    T4 -. "If Model Missing" .-> SET_MOD
    T5 -. "If Model Missing" .-> SET_MOD
    T6 -. "If VLM Missing (Optional)" .-> SET_MOD

    SET --> SET_GEN["General Tab (Theme, Language, Font, Output & Cache)"]
    SET --> SET_HW["Hardware Tab (CPU SIMD, RAM/VRAM, GPU Status)"]
    SET --> SET_RT["Runtime Tab (Active Engine, Channels, Plugins)"]
    SET --> SET_MOD
    SET --> SET_ABT["About Tab (Version & Licenses)"]
```

---

## 2. Shared 3-Zone Tool Workspace Layout

All six tool pages share a locked full-viewport desktop workspace (`h-screen overflow-hidden flex flex-col`) designed for Tauri windows `>= 1024×700` and scaling cleanly across 1080p, 1440p, and 4K displays (including `125%`/`150%` Windows DPI scaling and `data-font-size="sm" | "md" | "lg"`):

```text
+-----------------------------------------------------------------------------+
| [<- Home]   Tool Title & Mode Badge           [Batch: 12]   [Settings Icon] |  <- Zone 1 (3.5rem)
+---------------------------------------------------+-------------------------+
| [ Optional: ModelRequiredBanner / Error Alert ]   | OPTIONS & EXPORT        |
|                                                   | ----------------------- |
|              CENTER VIEWPORT                      | Model / Preset:         |
|   - Upload: Centered Dropzone                     |  [ BiRefNet-lite (v) ]  |
|   - Single: Before/After Slider / Konva Stage     |                         |
|   - Batch: Active Preview + Bottom Thumb Strip    | Tool Controls:          |
|   - Loading: Non-blocking Progress + [Cancel]     |  [ Sliders / Toggles ]  |  <- Zone 3 (21rem)
|                                                   |                         |     Scrollable body
| [ Batch Thumbnail Strip (batch tools only, 5.5rem)| Output Settings:        |
+---------------------------------------------------+  Folder: [Same as src]  |
| [Zoom -] [100%] [Zoom +] [Fit]    1920x1080 · 2MB |  Suffix: [_nobg      ]  |
|                                                   |  Conflict: [Auto (1) ]  |
|   <- Zone 2 (flex-1 fluid) + Toolbar (2.75rem)    +-------------------------+
|                                                   | [   Process / Export  ] |  <- Sticky CTA Footer
|                                                   | [ Reveal in Explorer  ] |
+---------------------------------------------------+-------------------------+
```

### 3-Zone Geometry, Tokens & Scroll Boundaries
| Zone | Dimensions & Token | Surface & Borders | Scroll & Overflow Rule |
| :--- | :--- | :--- | :--- |
| **Workspace Shell** | `h-screen w-full flex flex-col` (target `>= 1024×700`) | `bg-background text-foreground` | `overflow-hidden` (no outer page scrollbar) |
| **Zone 1: Top Tool Header** | `h-workspace-header` (`3.5rem` / `56px`), `shrink-0` | `bg-background border-b border-border` | Single row `flex items-center justify-between gap-3 px-4`; title truncates cleanly |
| **Zone 2: Center Viewport** | `flex-1 min-w-0 min-h-0 flex flex-col` | `bg-viewport text-viewport-foreground` (or `bg-checkerboard` for transparent output) | Stage uses `flex-1 min-h-0 relative overflow-hidden`; banners sit above stage without shifting header |
| **Zone 2a: Batch Strip** *(batch tools only)* | `h-workspace-strip` (`5.5rem` / `88px`), `shrink-0` | `bg-card border-t border-border` | `overflow-x-auto flex items-center gap-2 px-3` (`/compress`, `/convert`, `/remove-bg`) |
| **Zone 2b: Zoom Toolbar** | `h-workspace-toolbar` (`2.75rem` / `44px`), `shrink-0` | `bg-card border-t border-border` | `flex items-center justify-between gap-3 px-4`; numeric zoom & dims use `tabular-nums` |
| **Zone 3: `OptionsSidebar`** | `w-workspace-sidebar` (`21rem` / `336px`), `shrink-0` | `bg-sidebar text-sidebar-foreground border-l border-border` | `flex flex-col min-h-0`; controls scroll (`flex-1 overflow-y-auto p-4 flex flex-col gap-5`), CTA footer stays pinned (`shrink-0 border-t border-border p-4 flex flex-col gap-2`) |

### Responsive Breakpoints
- **Desktop (`>= 1024px`, primary)**: Persistent 3-zone split (`flex-row`) with fixed `w-workspace-sidebar` (`21rem`) on the right.
- **Narrow Window (`< 1024px`, e.g., Windows Snap half-screen)**: Center Viewport expands to `100%` width and `OptionsSidebar` renders inside a right-anchored `shadcn-svelte` `Sheet` drawer toggled from an Options button in Zone 1 so the preview/Konva stage remains usable (`>= 600px` wide).
- **Root Font-Size Compatibility (`sm`/`md`/`lg`)**: All chrome widths/heights use `rem` tokens; control labels wrap gracefully with `flex gap-*` and never clip at `data-font-size="lg"` (`112.5%`).

---

## 3. Shared 4-Step Workspace Flow (`M0-FE-03` Component Contract)

Every tool route composes the same shared `src/lib/components/workspace/` shell through four deterministic steps (plus the standalone `/maintenance` route), aligning directly with the `Home` (Upload), `Process`, `Result`, `Loading`, and `Maintanance Page` frames in Paper (while `--workspace-sidebar-w: 21rem` supersedes the wider legacy `517px` prototype sidebar; see [Paper MCP Workflow](./paper-mcp-workflow.md)):

| Step | Primary Workspace Component(s) | Center Viewport Behavior | `OptionsSidebar` Behavior |
| :--- | :--- | :--- | :--- |
| **1. Upload** | `ToolUploadStep`, `Dropzone` | Centered dashed dropzone (`max-w-xl`, `rounded-lg border-dashed`) showing accepted extensions, Pick File(s)/Folder buttons, and `Ctrl+O` hint. Optional `ModelRequiredBanner` renders non-blockingly above the dropzone. | Visible with default tool presets; Primary CTA disabled until `>= 1` valid input is loaded. |
| **2. Configure / Process** | `ToolProcessLayout`, `OptionsSidebar` | Displays loaded single image preview (or Konva editor) and, for batch tools, active item + bottom `BatchThumbnailGrid` strip. | All tool options and Output Settings editable; Primary CTA enabled (`Ctrl+Enter`). |
| **3. Loading** | `ToolLoadingStep` / `JobProgress` | Non-blocking viewport overlay (`bg-background/80 backdrop-blur-xs`) with `role="progressbar"`, `%` / `3 / 20` / `Tile 4 / 16` (`tabular-nums`), elapsed time, and **Cancel** (`Esc`). | Controls temporarily disabled to prevent mid-job config mutation. |
| **4. Result** | `ToolResultStep`, `BeforeAfterSlider` | Interactive `BeforeAfterSlider` (with `bg-checkerboard` when alpha exists) or batch result list + summary pill (`bg-success-subtle text-success-subtle-foreground` with `tabular-nums` savings). | Footer emphasizes **Reveal in Explorer**, **Export / Save** (`Ctrl+S`), and **Process Another** quick reset. |
| **Maintenance** | `/maintenance` route | Full-viewport borderless centered layout over `LayoutBackground` (`Navbar` + `LayoutDecorations`) utilizing the Paper `Maintanance Page` design: 3D maintenance illustration cluster, gradient display headline, subtitle, and `bg-info` **Back to Home** CTA. | Hidden (no tool sidebar). |

---

## 4. Standard UI States (`M0-UX-03`)

All six standard UI states share the semantic surface tokens in [Design System](./design-system.md) ([src/app.css](../../../src/app.css)), `shadcn-svelte` primitives in `src/lib/components/ui/`, `@lucide/svelte` icons (`stroke-width: 1.75`), and bilingual Paraglide keys in [Interactions, A11y & Copy](./interactions-a11y-i18n.md). Visual Light & Dark reference frames live side-by-side on the `Standard States` artboard in `Musseum Image Generator` (see [Paper MCP Workflow](./paper-mcp-workflow.md)).

### 4.1 Workspace State Transitions

```mermaid
stateDiagram-v2
    [*] --> Empty : Open tool route
    Empty --> Ready : Valid image(s) / folder loaded
    Empty --> Error : Decode / permission error
    Ready --> Loading : Process (Ctrl+Enter)
    Loading --> Result : Completed (all or partial batch)
    Loading --> Error : Fatal AppError
    Loading --> Ready : Cancelled (Esc, <= 1s)
    Error --> Empty : Choose Another Image
    Error --> Ready : Retry / Switch to CPU / Pick Folder
    Result --> Empty : Process Another
    Result --> Ready : Adjust options & re-run
```

> **Orthogonal States**:
> - **Model-Required (`ModelRequiredBanner`)** is a non-blocking banner anchored at the top of Zone 2 during `Empty` and `Ready` states whenever a required local `.onnx`/`.gguf` model is missing.
> - **Maintenance (`/maintenance`)** is a standalone route outside the 3-zone tool shell.

### 4.2 Standard State Reference Matrix

| State | Primary Component(s) | Placement | Semantic Surface Tokens | `@lucide/svelte` Icon | `shadcn-svelte` Primitives | Keyboard & ARIA Contract |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **1. Empty** | `ToolUploadStep`, `Dropzone` | Zone 2 center (`max-w-xl`) | `bg-card border-2 border-dashed border-border` (drag-active: `border-primary bg-accent/60`) | `ImageUp` / `UploadCloud`, `FolderOpen` | `Button` (`default`, `outline`) | `Ctrl+O` opens file picker; `role="region"`, focusable buttons (`Tab`), skipped-file toast `aria-live="polite"` |
| **2. Loading** | `ToolLoadingStep`, `JobProgress` | Zone 2 non-blocking overlay (`bg-background/80 backdrop-blur-xs`) | `bg-card border-border`, bar track `bg-muted`, fill `bg-info` (cancelling: `bg-warning`) | `Loader2` (`animate-spin`), `X` | `Card`, `Button` (`outline`/`destructive`) | `Esc` cancels job (`<= 1s`); `role="progressbar"` (`aria-valuemin="0"`, `aria-valuemax="100"`, `aria-valuenow`), `aria-busy="true"`, `tabular-nums` |
| **3. Model-Required** | `ModelRequiredBanner` | Zone 2 top slot (above dropzone/canvas) | `bg-warning-subtle text-warning-subtle-foreground border border-warning/30` | `DownloadCloud`, `TriangleAlert`, `Settings` | `Button` (`default`, `ghost`) | `role="status"` (`aria-live="polite"`); inline download switches banner progress to `role="progressbar"` without blocking settings navigation |
| **4. Error** | `ErrorBanner` (inline) / `ErrorCard` (blocking) | Zone 2 top slot (recoverable) or Zone 2 center `max-w-md` (fatal) | `bg-destructive-subtle text-destructive-subtle-foreground border border-destructive/30` | `AlertCircle`, `RotateCcw`, `Cpu`, `FolderOpen` | `Card`, `Button` (`destructive`, `outline`, `ghost`) | `role="alert"` (`aria-live="assertive"`); primary recovery button receives keyboard focus when blocking card mounts; `Esc` dismisses non-blocking banner |
| **5. Result** | `ToolResultStep`, `BeforeAfterSlider`, `BatchQueueList` | Zone 2 stage (`bg-viewport` / `bg-checkerboard`) + Zone 3 sticky CTA footer | Summary pill: `bg-success-subtle text-success-subtle-foreground` (partial batch: `bg-warning-subtle`) | `CheckCircle2`, `FolderOpen`, `Download`, `RotateCcw` | `Card`, `Button` (`default`, `secondary`, `outline`), `Separator` | `Ctrl+S` exports; `aria-live="polite"` announces completion summary; slider handle supports `ArrowLeft` / `ArrowRight` (`Shift` for 10% step) |
| **6. Maintenance** | `/maintenance` route | Full-viewport centered composition over `LayoutBackground` (`Navbar` + `LayoutDecorations`, no sidebar) | `bg-background text-foreground`, ambient `LayoutDecorations`, gradient headline, CTA `bg-info text-info-foreground` | Paper `Maintanance Page` 3D illustration cluster + `ArrowLeft` | `Button` (`default` styled with `bg-info`) | `role="main"` with `<h1>` title; single primary CTA **Back to Home** (`/`) reachable immediately via `Tab` / `Enter` |

### 4.3 Detailed State Anatomy & Recovery Behavior

#### 1. Empty State (`Dropzone` / `ToolUploadStep`)
- **Structure**: Centered dashed container (`w-full max-w-xl rounded-lg border-2 border-dashed border-border bg-card p-8 flex flex-col items-center justify-center gap-4 text-center`) inside Zone 2 (`bg-viewport`).
- **Content Hierarchy**:
  1. Icon badge (`size-12 rounded-full bg-muted text-muted-foreground flex items-center justify-center` with `ImageUp`).
  2. Heading (`text-base font-semibold text-foreground`) using `common_dropzone_title`.
  3. Primary action row (`flex flex-wrap items-center justify-center gap-2`): **Pick Files** (`common_dropzone_pick_files`, `Button` `default`) and, on batch-enabled tools (`/compress`, `/convert`, `/remove-bg`), **Pick Folder** (`common_dropzone_pick_folder`, `Button` `outline`).
  4. Metadata footer (`flex flex-col gap-1 text-xs text-muted-foreground`): accepted formats (`common_dropzone_formats_hint` listing the 8 supported formats `PNG, JPEG, WebP, BMP, TIFF, GIF, ICO, AVIF`) and shortcut hint (`common_dropzone_shortcut_hint` → `Ctrl+O`).
- **Interactive Sub-States**:
  - **OS Drag-Over Active**: Border transitions to `border-primary`, surface tints to `bg-accent/60`, heading swaps to `common_dropzone_drag_hint` (*"Drop images to load"*).
  - **Unsupported Files Filtered (`FR-CORE-04`)**: Non-image files dropped alongside valid images are skipped without blocking; show a non-blocking `bg-warning-subtle` toast/inline notice with `common_dropzone_skipped_warning`.
  - **Sidebar Behavior**: `OptionsSidebar` displays default tool presets; Primary Process CTA stays disabled until `>= 1` valid input is loaded.

#### 2. Loading / Progress State (`ToolLoadingStep` / `JobProgress`)
- **Structure**: Non-blocking semi-opaque overlay (`absolute inset-0 z-20 bg-background/80 backdrop-blur-xs flex items-center justify-center p-6`) inside Zone 2 so the user keeps spatial context of their image/workspace.
- **Card Anatomy (`max-w-md w-full rounded-xl border border-border bg-card p-6 shadow-sm flex flex-col gap-4`)**:
  1. **Header Row**: `Loader2` (`size-5 text-info animate-spin`) + state label (`common_status_processing` or `common_status_cancelling`) on the left, bold percentage (`text-sm font-semibold tabular-nums`) on the right.
  2. **Progress Bar**: Full-width track (`h-2 w-full rounded-full bg-muted overflow-hidden`) with smooth fill (`bg-info`, switching to `bg-warning` while cancelling) exposing `role="progressbar"` + `aria-valuenow`.
  3. **Metrics Row (`flex items-center justify-between text-xs text-muted-foreground tabular-nums`)**: Active scope counter on the left (`common_batch_progress` → `Item 3 / 20`, or `tools_enhance_tile_progress` → `Tile 4 / 16` for tiled Upscale) and elapsed timer on the right (`common_state_loading_elapsed_label` → `Elapsed 00:08`).
  4. **Footer Action**: Accessible **Cancel** button (`common_action_cancel`, `Button` `outline`, `Esc`) + muted hint (`common_state_loading_cancel_hint`). Clicking Cancel disables the button, swaps label to `common_status_cancelling`, and triggers Rust `CancellationToken` abort (`<= 1s`), preserving already-completed batch items.
- **Sidebar Behavior**: All `OptionsSidebar` controls and the Process CTA are disabled (`aria-disabled="true"`) until the job terminates.

#### 3. Model-Required State (`ModelRequiredBanner`)
- **Structure**: Non-blocking inline alert bar pinned at the top of Zone 2 (`w-full rounded-lg border border-warning/30 bg-warning-subtle px-4 py-3 text-warning-subtle-foreground flex flex-wrap items-center justify-between gap-3`), leaving the header and dropzone visible.
- **Content Anatomy**:
  1. **Left Group (`flex items-start gap-3 min-w-0 flex-1`)**: `DownloadCloud` icon (`size-5 shrink-0 mt-0.5`), title (`common_state_model_required_title`, `text-sm font-semibold`), and body (`common_state_model_required_body` with model ID, license badge, and download size, e.g., `BiRefNet-lite · MIT · 176 MB`).
  2. **Right Action Group (`flex items-center gap-2 shrink-0`)**: Primary **Download Now** (`common_state_model_download_action`) and secondary **Open Model Settings** (`common_state_model_settings_action` → deep link to `/settings#models`).
- **Inline Download Progression**: Clicking **Download Now** transitions the banner in place to show `settings_model_status_downloading` (`Downloading (42%)`) with an inline `h-1.5` progress bar and **Pause** / **Cancel**, then `settings_model_status_verifying` (`Verifying SHA-256…`), and auto-dismisses with a brief `bg-success-subtle` confirmation once verified.
- **Tool-Specific Gating**:
  - **Hard Requirement (`/remove-bg`, `/enhance`, `/remove-object`)**: Users can still preview/drop images, while the Primary Process CTA remains disabled until the required model is installed.
  - **Optional Enhancement (`/thumbnail`)**: Uses `bg-info-subtle` fallback note (`tools_thumbnail_vlm_fallback_hint`) when the local VLM is missing; thumbnail extraction and heuristic ranking remain enabled.

#### 4. Error State (`ErrorBanner` & `ErrorCard`)
- **Two Surface Densities**:
  - **Inline Error Banner** (`Zone 2 top slot`): Used for recoverable pre-flight errors (`ErrOutputNotWritable`, `ErrDiskSpace`, `ErrNetworkOffline`, `ErrYtUnavailable`) and batch partial failures so the user's loaded workspace stays intact.
  - **Centered Error Card** (`Zone 2 center, max-w-md`): Used when a single-file decode fails (`ErrImageDecode`) or a blocking single-image job aborts (`ErrGpuExecution`, `ErrModelChecksum`, fallback `ErrUnknown`).
- **Visual Anatomy**: `rounded-lg border border-destructive/30 bg-destructive-subtle text-destructive-subtle-foreground p-4 flex flex-col gap-3` with `AlertCircle` icon (`size-5 shrink-0`), heading (`common_state_error_title`), localized `errors_*_message` body, monospace diagnostic tag (`common_state_error_code_label`, `text-xs opacity-80`), and an action row with the primary recovery CTA + optional **Close** (`common_action_close`).
- **Deterministic `AppError` → Recovery Action Contract**:

| `AppError.code` | Surface Density | Primary Recovery CTA (`errors_*_recovery`) | Secondary Action |
| :--- | :--- | :--- | :--- |
| `ErrImageDecode` | Centered `ErrorCard` (single) / item badge (batch) | **Choose Another Image** → opens `Ctrl+O` picker | Return to Empty state |
| `ErrOutputNotWritable` | Inline `ErrorBanner` | **Choose Another Folder** → opens output folder picker | Dismiss banner |
| `ErrModelMissing` | Inline `ModelRequiredBanner` / `ErrorBanner` | **Download Model** → starts inline model download | Open `/settings#models` |
| `ErrModelChecksum` | Centered `ErrorCard` / inline in Model Manager | **Retry Download** → restarts clean download | Open `/settings#models` |
| `ErrDiskSpace` | Inline `ErrorBanner` | **Free Up Space or Change Folder** → opens output folder picker | Open Settings (`Clear Cache`) |
| `ErrGpuExecution` | Centered `ErrorCard` | **Switch to CPU Mode** → sets `executionProvider = "cpu"` & retries job | Dismiss / keep config |
| `ErrYtUnavailable` | Inline `ErrorBanner` | **Check URL & Try Again** → focuses URL input | Dismiss banner |
| `ErrNetworkOffline` | Inline `ErrorBanner` | **Retry Connection** → retries model download / YouTube fetch | Dismiss banner |
| `ErrCancelled` | Dismissible `bg-muted` / `bg-info-subtle` toast | **Dismiss** (non-destructive; no error card) | — |
| *(Fallback)* `ErrUnknown` | Centered `ErrorCard` | **Retry** → re-runs current job | Copy error code / Dismiss |

#### 5. Result State (`ToolResultStep` / `BeforeAfterSlider` / `BatchQueueList`)
- **Single-Image Mode**:
  - **Top Summary Strip (inside Zone 2)**: Compact pill (`bg-success-subtle text-success-subtle-foreground border border-success/25 rounded-lg px-3 py-2 flex items-center justify-between gap-3`) displaying `CheckCircle2`, status (`common_status_completed`), and `tabular-nums` metric summary (e.g., `tools_compress_saved_summary` → `Saved 91% (4.2 MB → 380 KB)` or output dimensions `3840×2160 px`). If compressed output is larger than original, swap pill to `bg-warning-subtle` with `tools_compress_larger_warning`.
  - **Stage**: Interactive `BeforeAfterSlider` over `bg-viewport` (or `bg-checkerboard` for transparent outputs on `/remove-bg`, `/convert`, `/enhance`), paired with Zone 2b Zoom Toolbar (`-`, `100%`, `+`, `Fit`, dimensions & file size).
- **Batch Mode (`/compress`, `/convert`, `/remove-bg`)**:
  - **Summary Banner**: Full success uses `bg-success-subtle` (`common_state_result_batch_summary`: `20 of 20 files completed`); partial failures or mid-batch cancellations use `bg-warning-subtle` (`common_state_result_partial_warning`: `18 completed, 2 failed`) so users can inspect failed rows without losing completed outputs.
  - **Queue & Strip**: Zone 2 displays active item's Before/After or preview; `BatchQueueList` / Zone 2a strip shows per-item status badges (`Completed` in `success-subtle`, `Failed` in `destructive-subtle`, `Cancelled` in `muted`) and per-item **Reveal in Explorer** buttons.
- **Sticky Sidebar Footer (Zone 3)**:
  - Primary CTA: **Reveal in Explorer** (`common_action_reveal_explorer`, `FolderOpen`, calls `tauri-plugin-opener`).
  - Secondary CTA: **Export / Save** (`common_action_export`, `Ctrl+S`) when tool requires explicit export (e.g., `/remove-object`, `/thumbnail`).
  - Ghost/Outline Quick Reset: **Process Another** (`common_action_process_another`, `RotateCcw`) returning cleanly to Step 1 (Empty).

#### 6. Maintenance State (`/maintenance`)
- **Design Source**: Directly utilizes the **`Maintanance Page`** artboard in Paper (`Musseum Image Generator`), adapted with semantic Light/Dark tokens (`src/app.css`) and `Inter Variable` typography (`--font-sans`) as paired on the `Standard States` artboard.
- **Layout**: Standalone full-viewport borderless route (`min-h-screen w-full relative overflow-hidden flex flex-col items-center justify-center p-8 bg-background text-foreground`) wrapped in `LayoutBackground` (`Navbar` + ambient `LayoutDecorations` blobs/stars/periwinkle/U-tube with reduced opacity in `.dark`), with no tool `OptionsSidebar` or Zoom Toolbar.
- **Content Hierarchy (`w-full max-w-2xl flex flex-col items-center text-center gap-4`)**:
  1. **3D Maintenance Illustration Cluster**: Centered 3-part illustration from Paper `Maintanance Page` (pink-purple gear, blue terminal badge, and cyan-pink wrench over pastel gradient circles; exported as static assets in `static/img/maintenance/`).
  2. **Gradient Display Headline (`<h1>`)**: `text-2xl sm:text-3xl font-bold tracking-tight bg-clip-text text-transparent` (Light: `from-foreground via-slate-600 to-indigo-700`; Dark: `from-foreground via-indigo-200 to-indigo-400`) using `common_maintenance_title`.
  3. **Subtitle**: `text-sm sm:text-base text-muted-foreground leading-relaxed` using `common_maintenance_body`.
  4. **Primary Action**: Prominent `bg-info text-info-foreground hover:bg-info/90 rounded-[10px] h-11 px-7` **Back to Home** button (`common_maintenance_back_action`, `ArrowLeft`, navigates to `/`).

### 4.4 Prototype Reconciliation (Paper `Standard States` Artboard)
- **Preserves & Reconciles Paper Artboards**: Preserves the `Maintanance Page` visual composition (3D illustration cluster + `LayoutBackground` + gradient headline + blue Back CTA) while reconciling legacy prototype elements (`"png, pdf, jpg, docx accepted"` dropzone copy, un-cancellable `Loading` spinner, and social-share buttons on legacy `Result` frames) into the deterministic 3-zone desktop states above.
- **Dual-Theme Contrast Verification**: Every state is authored in **both Light Mode and Dark Mode side-by-side** on the `Standard States` artboard in `Musseum Image Generator` (`Page 1`) so `M0-FE-02`, `M0-FE-03`, and `M0-FE-04` can verify surface hierarchy, borders, and WCAG AA (`>= 4.5:1`) contrast prior to implementation.

[← Back to PRD Index](../README.md)
