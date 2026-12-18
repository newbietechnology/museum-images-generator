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

    T2 -. "If Model Missing" .-> SET_MOD["Settings: Models Tab (#models)"]
    T4 -. "If Model Missing" .-> SET_MOD
    T5 -. "If Model Missing" .-> SET_MOD
    T6 -. "If VLM Missing (Optional)" .-> SET_MOD

    SET --> SET_MOD
    SET --> SET_APP["Appearance Tab (Theme)"]
    SET --> SET_LANG["Language Tab (id / en)"]
    SET --> SET_GEN["General & Sidecars Tab"]
    SET --> SET_ABT["About & Licenses Tab"]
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
| **Maintenance** | `/maintenance` route | Centered single-column status card (`max-w-md`, `bg-card border-border rounded-xl p-6`) explaining temporary unavailability with a **Back to Home** button. | Hidden (no tool sidebar). |

---

## 4. Standard UI States

> Detailed state anatomy, iconography, and recovery actions are finalized in `M0-UX-03` using the feedback tokens defined in [Design System](./design-system.md).

1. **Empty State**: Centered dashed dropzone displaying accepted extensions, single/multi/folder picker buttons, and keyboard hint (`Ctrl+O`).
2. **Loading / Progress State**: Non-blocking overlay or status bar inside the viewport showing percentage, current batch item (`3 / 20`) or tile (`Tile 4 / 16`), elapsed time, and an accessible **Cancel** button (`Esc`).
3. **Model Required State (`ModelRequiredBanner`)**: Non-blocking inline card (`bg-warning-subtle text-warning-subtle-foreground`) shown when a required `.onnx` model is not yet installed. Displays model name, license, download size, and a 1-click **Download Now** action (or deep link to `/settings#models`).
4. **Error State**: Localized human-readable alert (`bg-destructive-subtle text-destructive-subtle-foreground`) mapping backend `error_code` to actionable recovery buttons (e.g., **Retry**, **Switch to CPU Mode** on DirectML errors, **Choose Another Folder** on permission errors).
5. **Success State**: Displays output summary (`bg-success-subtle text-success-subtle-foreground` for savings/status), interactive Before/After comparison, **Reveal in Explorer** (`tauri-plugin-opener`), and **Process Another** quick reset.

[← Back to PRD Index](../README.md)
