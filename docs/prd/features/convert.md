# Feature: Convert Image Format (`FR-CNV` — `/convert`)

| Field | Value |
| :--- | :--- |
| **Domain** | `features/` · [PRD Index](../README.md) |
| **Requirement Scope** | `FR-CNV-01` – `FR-CNV-03` |
| **Route** | `/convert` |
| **Category** | Convert |
| **Batch Support** | **Yes** (multi-file & folder) |

**Related docs**: [Screen Specs](../ui/screen-specs.md) · [Backend Image Pipeline](../backend/image-pipeline.md) · [Frontend Components](../frontend/components-inventory.md) · [ROADMAP](../ROADMAP.md)

---

## Summary
Converts single images or batch folders cleanly between all supported raster formats, including multi-resolution `.ico` generation and safe alpha flattening.

## Core Functionality
- Converts any of the 7 natively decodable input formats (`PNG`, `JPEG`, `WebP`, `BMP`, `TIFF`, `GIF`, `ICO`) into all 8 `ConvertFormat` targets (`PNG`, `JPEG`, `WebP`, `AVIF`, `BMP`, `TIFF`, `ICO`, `GIF`); AVIF input decoding returns typed `ErrImageDecode` until a native AVIF decoder feature/crate is enabled.
- Exposes conditional per-format options: lossy quality slider (JPEG/WebP/AVIF), lossless toggle (WebP), EXIF metadata strip toggle (JPEG/PNG), and multi-size `.ico` selection (`16`–`256 px`).
- Preserves sRGB color consistency and flattens transparent pixels onto a default white (`#FFFFFF`) background when targeting non-alpha formats (JPEG/BMP), delegating output path, suffix, and conflict defaults to global Settings.

## Inputs & Outputs
- **Inputs**: Any supported input format (single or batch/folder)
- **Outputs**: PNG, JPEG, WebP, AVIF, BMP, TIFF, ICO (multi-size), GIF

## User Flow
1. User drops files or a folder into `/convert`.
2. User selects target output format (`PNG`, `JPEG`, `WebP`, `AVIF`, `BMP`, `TIFF`, `ICO`, `GIF`).
3. User adjusts conditional format-specific controls (quality, lossless mode, EXIF strip, or icon dimensions for `.ico`).
4. User clicks Convert; output directory, filename suffix, and conflict handling use global Settings defaults.
5. On the result view, the user clicks **Save Image** (single: opens OS Save dialog with target-format extension filter and writes atomically via `save_images`) or **Save Images** (batch: opens OS Folder dialog and writes all converted outputs atomically via `save_images` with `ConflictPolicy::AutoRename`), or presses `Ctrl+S`. Cancelling either dialog is a clean no-op, and inline post-save feedback confirms the destination (or reports per-file failures).

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-CNV-01` | P0 | **Broad Format Matrix**: Convert any natively decodable raster input (`PNG`, `JPEG`, `WebP`, `BMP`, `TIFF`, `GIF`, `ICO`) to `PNG`, `JPEG`, `WebP`, `AVIF`, `BMP`, `TIFF`, `ICO`, or `GIF`. | All 7×8 input-to-output pairs (`56` pairs) succeed without color-space inversion (sRGB preserved; CMYK TIFF/JPEG handled gracefully); AVIF input returns typed `ErrImageDecode` until an AVIF decoder is enabled. |
| `FR-CNV-02` | P0 | **Format-Specific Options**: Quality slider for JPEG/WebP/AVIF; lossless toggle for WebP; EXIF metadata strip for JPEG/PNG; automatic default white (`#FFFFFF`) alpha flattening when converting alpha images (PNG/WebP) to non-alpha targets (JPEG/BMP); multi-resolution icon sizes (`16, 32, 48, 64, 128, 256px`) for `.ico`. | Generated `.ico` validates as a true multi-resolution Windows icon; transparent-to-JPEG/BMP conversion never produces random black artifacts. |
| `FR-CNV-03` | P0 | **Batch & Folder Conversion**: Convert multiple files or dropped folders in a single batch job. | All supported images inside dropped files/folders convert cleanly using global output defaults (`preserve_folder_structure: false`). |

## Out of Scope / Deferred (UI)
- **Reveal in Explorer Buttons**: Replaced on `/convert` (`ToolResultStep` actions bar and batch result rows) by the **Save Image(s)** (`save_images`) action so users explicitly save converted outputs via native OS Save/Folder dialogs.
- **Sidebar "Opsi" (`Options`) Back Button**: Removed from the `/convert` `OptionsSidebar` footer on the result step; the sidebar remains focused on format controls and the primary Convert CTA.
- **Transparency Fill Color Picker & Non-Alpha Warning**: Removed from the `/convert` options sidebar UI to keep the panel focused on format conversion; transparent pixels targeting JPEG/BMP automatically flatten onto default white (`#FFFFFF`, `alpha_fill_color: { r: 255, g: 255, b: 255 }`) in the backend.
- **Keep Folder Structure (Subfolder Mirroring Toggle)**: Removed from the `/convert` options sidebar UI; folder batches run with `preserve_folder_structure: false` by default (backend capability retained for future use).
- **Per-Screen Output Settings Section**: Removed from the `/convert` options sidebar (`OptionsSidebar` rendered with `showOutputSettings={false}`), including **Output Folder**, **Filename Suffix** (`_processed`), and **Conflict Policy** (auto-numbering `(1)`). Output defaults are managed globally in `/settings`.

## Edge Cases & Error Handling
- **Non-square image converted to `.ico`**: Scales proportionally and pads transparently onto square canvas before encoding each requested icon size.
- **CMYK JPEG / 16-bit TIFF input**: Converts to 8-bit sRGB cleanly before target encoding to avoid inverted colors.
- **Source and target format + folder identical with Overwrite off**: Suffix or `(1)` auto-rename prevents overwriting the source file.
- **Multi-page TIFF or animated GIF**: Extracts page/frame 0 and informs the user in the UI tooltip.

## Dependencies
- **Frontend**: `routes/convert/+page.svelte` (no sidebar **Opsi** button, no `Reveal in Explorer` buttons), `ConvertOptionsPanel`, `OptionsSidebar` (`showOutputSettings={false}`), `ToolResultStep` (`onSave` → `save_images`), `BatchQueueList` ([Components Inventory](../frontend/components-inventory.md))
- **Backend**: `features/convert/` (`dto.rs`, `service.rs`), `save_images` IPC command ([Backend Image Pipeline](../backend/image-pipeline.md))

## Verification & QA Tasks
- **`M1-QA-01`** ([ROADMAP.md](../ROADMAP.md)): Golden fixtures (`src-tauri/tests/fixtures/`) and automated 7×8 format round-trip matrix (`56` pairs) + typed AVIF input `ErrImageDecode` boundary, CMYK/16-bit sRGB normalization, alpha-to-white flattening, and multi-size `.ico` validation.
- **`M1-QA-02`** ([ROADMAP.md](../ROADMAP.md)): 50-image batch conversion, mid-batch cancel (`<= 1s`, zero leftover `.tmp`), and backend folder mirroring (`preserve_folder_structure: true`) verification ([Testing Strategy](../testing/testing-strategy.md)).
- **`M1-QA-03`** ([ROADMAP.md](../ROADMAP.md)): Windows WebdriverIO + `tauri-driver` E2E (`e2e/specs/m1-compress-convert.e2e.ts`) covering `/convert` format selection, `.ico`/quality controls, alpha-to-JPEG flattening, live `job://progress`, `save_images`, and mid-batch cancel.

[← Back to PRD Index](../README.md)
