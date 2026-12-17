# 03 — UI/UX Specification & Design Guidelines

| Field | Value |
| :--- | :--- |
| **Module** | `03-ui-ux` |
| **Version** | 0.1 |
| **Status** | Draft |
| **Owner Role** | UI/UX Lead |
| **Last Updated** | 2026-12-17 |

**Purpose & Audience**: Defines navigation structure, shared 3-zone tool workspace layout, per-screen specs, standard UI states, visual design tokens, keyboard shortcuts, WCAG AA accessibility standards, and bilingual (`id`/`en`) copywriting rules for UI/UX Designers, Frontend Engineers, and QA.

**Related documents**: [README Index](./README.md) · [02 Features](./02-features.md) · [04 Frontend (Svelte)](./04-frontend-svelte.md) · [07 Testing, QA & CI/CD](./07-testing-qa-cicd.md) · [ROADMAP](./ROADMAP.md)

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

All six tool pages follow a consistent 3-zone desktop layout inside the Tauri window (default/minimum friendly width `>= 1024×700`, scaling cleanly on 1080p/4K displays):

```text
+-----------------------------------------------------------------------------+
| [<- Home]   Tool Title & Mode Badge           [Batch: 12]   [Settings Icon] |
+---------------------------------------------------+-------------------------+
|                                                   | OPTIONS & EXPORT        |
|                                                   | ----------------------- |
|              CENTER VIEWPORT                      | Model / Preset:         |
|   - Empty State: Drag & Drop / Pick Files         |  [ BiRefNet-lite (v) ]  |
|   - Single Mode: Before/After Slider / Konva      |                         |
|   - Batch Mode: Thumbnail Strip + Active Preview  | Tool Controls:          |
|   - Overlay: Progress Bar + [Cancel]              |  [ Sliders / Toggles ]  |
|                                                   |                         |
|  [Zoom -] [100%] [Zoom +] [Fit]                   | Output Settings:        |
|                                                   |  Folder: [Same as src]  |
|                                                   |  Suffix: [_nobg      ]  |
|                                                   |  Conflict: [Auto (1) ]  |
|                                                   |                         |
|                                                   | [   Process / Export  ] |
|                                                   | [ Reveal in Explorer  ] |
+---------------------------------------------------+-------------------------+
```

---

## 3. Per-Screen Specifications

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

---

## 4. Standard UI States

1. **Empty State**: Centered dashed dropzone displaying accepted extensions, single/multi/folder picker buttons, and keyboard hint (`Ctrl+O`).
2. **Loading / Progress State**: Non-blocking overlay or status bar inside the viewport showing percentage, current batch item (`3 / 20`) or tile (`Tile 4 / 16`), elapsed time, and an accessible **Cancel** button (`Esc`).
3. **Model Required State (`ModelRequiredBanner`)**: Non-blocking inline card shown when a required `.onnx` model is not yet installed. Displays model name, license, download size, and a 1-click **Download Now** action (or deep link to `/settings#models`).
4. **Error State**: Localized human-readable alert mapping backend `error_code` to actionable recovery buttons (e.g., **Retry**, **Switch to CPU Mode** on DirectML errors, **Choose Another Folder** on permission errors).
5. **Success State**: Displays output summary (output path, size savings if applicable), interactive Before/After comparison, **Reveal in Explorer** (`tauri-plugin-opener`), and **Process Another** quick reset.

---

## 5. Design System & Visual Tokens

Aligning with the existing frontend codebase (`package.json` & `src/lib/components/home/tool-catalog.ts`):
- **Framework & Primitives**: Tailwind CSS v4 + `shadcn-svelte` / `bits-ui` components (`Button`, `Card`, `Select`, `Separator`, `Sheet`, `Tabs`, `Pagination`).
- **Typography**: `@fontsource-variable/inter` (already installed) with tabular numerals (`tabular-nums`) for byte sizes, percentages, dimensions, and progress counters.
- **Iconography**: `@lucide/svelte` (`1.91.0`) consistent 1.5–2px stroke icons.
- **Existing Tool Card Palette**: Preserve and formalize the six pastel/accent tokens defined in `tool-catalog.ts`:
  - `lavender` (`/compress` — Compress)
  - `peach` (`/remove-bg` — Remove Background)
  - `blue` (`/convert` — Convert Format)
  - `pink` (`/thumbnail` — Thumbnail Generator)
  - `green` (`/enhance` — Upscale / Enhance)
  - `yellow` (`/remove-object` — Erase Object)
- **Light & Dark Theme Rules**:
  - Controlled via CSS custom properties / Tailwind `.dark` class driven by `ThemeSwitcher` (`light`, `dark`, `system`).
  - Image preview viewports and Konva canvases use a neutral mid-gray/checkerboard backdrop in both themes so perceived brightness/contrast of edited photos stays accurate.

---

## 6. Interaction & Keyboard Shortcuts

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| `Ctrl + O` | Any Tool Page | Open native file picker dialog |
| `Ctrl + S` | Any Tool Page (Result Ready) | Export / Save processed output |
| `Ctrl + Enter` | Any Tool Page (Input Loaded) | Start processing job |
| `Esc` | Active Job / Modal | Cancel running job or close modal/drawer |
| `Ctrl + Z` / `Ctrl + Y` (`Ctrl+Shift+Z`) | Erase (`MaskEditor`) & Thumbnail Composer | Undo / Redo stroke, text edit, or inpaint pass |
| `Space + Drag` (or Middle Mouse) | Preview Slider & Konva Editors | Pan zoomed canvas |
| `Mouse Wheel` (or `+` / `-`) | Preview Slider & Konva Editors | Zoom in / out (`25%–400%`) |
| `0` | Preview Slider & Konva Editors | Reset zoom to Fit-to-Screen |
| `[` / `]` | Erase (`MaskEditor`) | Decrease / Increase brush size (`5px–200px`) |
| `B` / `E` | Erase (`MaskEditor`) | Switch between Brush and Eraser modes |

---

## 7. Accessibility (WCAG AA)

- **Contrast**: Minimum `4.5:1` text contrast and `3:1` UI component/focus-ring contrast across both Light and Dark themes (verified specifically on pastel tool cards).
- **Keyboard Navigation**: Every interactive control (category tabs, tool cards, sliders, dropzone buttons, modal actions, settings tabs) reachable via `Tab` / `Shift+Tab` with clear `:focus-visible` rings.
- **Screen Reader & Semantics**: Proper `aria-label` on icon-only buttons, `role="progressbar"` with `aria-valuenow` on active jobs, and `aria-live="polite"` announcements for job completion or errors.

---

## 8. Copywriting & i18n Guidelines (`id` / `en`)

- **Zero Hardcoded UI Strings**: Every label, tooltip, error, and button must go through Paraglide message functions.
- **Tone & Clarity**:
  - **English (`en`)**: Concise, action-oriented desktop terminology (e.g., *"Remove Background"*, *"Reveal in Explorer"*).
  - **Bahasa Indonesia (`id`)**: Natural, familiar Indonesian creator/UMKM phrasing matching existing `tool-catalog.ts` labels (e.g., *"Kompres Gambar"*, *"Hapus Latar Belakang"*, *"Konversi Format"*, *"Tingkatkan Gambar"*, *"Hapus Objek"*). Avoid overly literal machine-translated jargon; keep technical terms like `PNG`, `JPEG`, `DirectML`, `ONNX` untranslated.
- **Message Key Naming Convention**: `<namespace>_<component_or_tool>_<element>` — e.g.:
  - `tool_compress_title`, `tool_compress_quality_label`, `tool_compress_saved_summary`
  - `common_action_export`, `common_action_cancel`, `common_reveal_in_explorer`
  - `err_model_missing`, `err_image_decode`, `err_yt_unavailable`

---

## Tasks

- UX & Design tasks across `M0`, `M3`, `M4`, `M5`: [ROADMAP.md](./ROADMAP.md) (filter `UX` area tasks: `M0-UX-01`..`M0-UX-03`, `M3-UX-01`, `M4-UX-01`, `M5-UX-01`).

[← Back to index](./README.md)
