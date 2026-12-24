# Feature: Compress Image (`FR-CMP` — `/compress`)

| Field | Value |
| :--- | :--- |
| **Domain** | `features/` · [PRD Index](../README.md) |
| **Requirement Scope** | `FR-CMP-01` – `FR-CMP-06` |
| **Route** | `/compress` |
| **Category** | Edit |
| **Batch Support** | **Yes** (multi-file & folder) |

**Related docs**: [Screen Specs](../ui/screen-specs.md) · [Backend Image Pipeline](../backend/image-pipeline.md) · [Frontend Components](../frontend/components-inventory.md) · [ROADMAP](../ROADMAP.md)

---

## Summary
Reduces image file sizes locally using **same-format** high-efficiency Rust/C-ABI codecs (`mozjpeg` for JPEG, `color_quant` + `oxipng` for PNG, `libwebp` for WebP, `ravif` for AVIF) with live size savings comparison and batch folder support. Format conversion is strictly out of scope here and belongs to `/convert`.

## Core Functionality
- Encodes images in their **original format** (`JPEG → JPEG`, `PNG → PNG`, `WebP → WebP`, `AVIF → AVIF`) using production-grade compression codecs rather than unoptimized defaults. Unsupported formats (BMP, TIFF, GIF, ICO) return a validation error directing the user to `/convert`.
- Offers presets (`Balanced`, `Max Compression`, `Lossless`), a quality slider (`1–100`, automatically disabled in `Lossless` preset), and an EXIF/GPS metadata stripping toggle. *(Per-screen "Output Format", "Keep original if smaller", "Max Dimension (px)", and "Output Settings" controls are omitted from `/compress`: same-format encoding and keeping the original file when re-encoding is not smaller are automatic backend invariants, original pixel dimensions are preserved, and output directory/suffix/conflict policy delegate to global `/settings` defaults.)*
- Computes and displays original vs. compressed byte size and percentage saved.
- Supports batch and recursive folder compression with optional directory structure mirroring.

## Inputs & Outputs
- **Inputs**: Single image or batch (files/folder) in **JPEG, PNG, WebP, or AVIF**
- **Outputs**: Same-format optimized **JPEG, PNG, WebP, or AVIF**

## User Flow (Aligned with Paper `Kompress Img`)
1. **Home (`upload` step — full-width, no sidebar)**: User drops or browses one or more JPEG/PNG/WebP/AVIF images into `/compress`.
2. **Process / Configure (`configure` step — preview/queue + right sidebar)**: User previews the image(s), picks a preset (`Balanced`, `Max Compression`, `Lossless`) or adjusts the quality slider (`1–100`) and EXIF strip toggle, then clicks **Compress Image**.
3. **Loading (`loading` step — full-width, no sidebar)**: Clicking **Compress Image** automatically transitions into the shared `Standard States › Loading` progress view (`ToolLoadingStep`) showing live job progress and cancel.
4. **Result (`result` step — top-aligned full-width, no sidebar, bottom thumbnail strip, or bottom footer bar)**: Upon completion, `/compress` automatically transitions to the top-aligned, full-width scrollable result view (`ToolProcessLayout` omits `sidebar` and `batchStrip`; `ToolResultStep` sets `showStatusBanner={false}`, `showActionsBar={false}`):
   - **Full-width top completion banner (`CompressSavingsBanner`)**: Prominent wide completion card anchored at the top with unmistakable actionable copy (*"Compression complete — please save your image(s)."* / *"Gambar selesai dikompresi, silakan simpan."*), circular savings ring, live-recalculated processed/kept-original stats, **Process Another** (secondary/outline) next to the single **Save Image(s)** (primary) CTA, and inline post-save feedback.
   - **Stacked Outcome Cards & Per-Card Remove (no large preview canvas, before/after slider, or bottom strip)**: Single-image mode shows a compact full-width file summary card (compact thumbnail, filename, dimensions, `original → compressed` size, `% saved` / `Kept original` badge, and remove button) directly beneath `CompressSavingsBanner`; batch mode shows `BatchQueueList` (without per-row Reveal buttons, with per-row remove buttons). Removing an item removes it from the UI result list only (never deletes disk files), recalculates banner stats live, excludes it from `save_images`, and transitions back to `upload` if the last item is removed. *(The interactive `BeforeAfterSlider` is strictly reserved for `/enhance` (`upscale`), `/remove-bg`, and `/remove-object`.)*
   - **Save Image(s) replacing Reveal in Explorer**: Clicking **Save Image** (single) opens the OS Save dialog and atomically writes the file via `save_images`; clicking **Save Images** (batch) opens the OS Folder dialog and atomically writes all succeeded outputs with `ConflictPolicy::AutoRename` (even if the destination matches the output folder), reporting any per-file failures without aborting the batch; cancelling either dialog is a clean no-op.
   - **Navigation**: Back (`◀`) returns to `configure` with the queue intact; **Process Another** clears the workspace.

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-CMP-01` | P0 | **Same-Format Codec Engines**: Dedicated high-efficiency encoders preserving the source format: `mozjpeg` (JPEG), `color_quant` + `oxipng` (PNG), `libwebp` (WebP), `ravif` (AVIF). | Encoders preserve input format and produce visibly equivalent quality at meaningfully smaller byte sizes than naive `image` crate defaults; non-native formats (BMP/TIFF/GIF/ICO) return `ErrValidation`. |
| `FR-CMP-02` | P0 | **Preset & Quality Controls**: Preset selector (`Balanced` q80, `Max Compression` q60, `Lossless` q100) and Quality slider (`1–100`, disabled when `Lossless` is active). | Adjusting presets or quality changes encoder parameters and output byte sizes across JPEG, PNG (via NeuQuant palette quantization when `< 100`), WebP, and AVIF; `Lossless` runs pure lossless `oxipng`/`libwebp`. |
| `FR-CMP-03` | P0 | **Metadata Privacy Control**: Toggle to strip EXIF/XMP/GPS metadata (privacy). *(Backend `CompressOptions.max_dimension` remains supported at `null` default, while a per-screen "Max Dimension (px)" input and per-screen "Output Settings" panel are out of scope for `/compress` UI.)* | Stripping EXIF removes GPS/camera tags verified via metadata inspection; `/compress` preserves source dimensions (`max_dimension: null`) and delegates output directory/suffix/conflict policy to global Settings. |
| `FR-CMP-04` | P0 | **Size Savings Telemetry & Always-On Keep-Original**: Display Original Size, Compressed Size, and Percentage Saved (`%`) per file and total batch savings. Automatically keep the original bytes whenever re-encoding is not smaller (unless EXIF stripping removes metadata). | Values match exact bytes written to disk; when re-encoding is larger or equal (without EXIF removal), backend automatically writes the original bytes, sets `kept_original = true`, and surfaces a badge/warning without requiring a user toggle. |
| `FR-CMP-05` | P0 | **Batch & Folder Compression**: Support multi-file and recursive folder compression with option to mirror folder hierarchy. | Batch preserves relative subfolders when "Keep folder structure" is enabled. |
| `FR-CMP-06` | P1 | **Target File Size Mode**: User specifies a max KB/MB target (e.g., `200 KB` for marketplace/web forms); binary search finds highest quality under target. | Output file size is `<= target` within ≤5 encoding iterations, or reports minimum achievable size if unreachable without resizing. |

## Edge Cases & Error Handling
- **Already-optimized file does not shrink after re-encoding**: Backend automatically keeps the original bytes (`kept_original: true`) and surfaces the `Kept original` badge (and `OutputLargerThanOriginal` warning if encoded bytes exceeded original) without user intervention; EXIF stripping still takes precedence when source contains EXIF metadata.
- **Unsupported input format (BMP, TIFF, GIF, ICO)**: Rejected by `/compress` file filter and backend `ErrValidation` directing the user to `/convert`.
- **Target File Size (`P1`) unattainable at current dimensions**: After 5 binary-search steps at minimum quality, notifies user that resizing is required to reach target KB.

## Dependencies
- **Frontend**: `routes/compress/+page.svelte` (sidebar and bottom thumbnail strip rendered only in `configure`; top-aligned full-width `result` with per-card removal, no `BeforeAfterSlider`, no `Reveal in Explorer`, and no bottom strip/footer bar), `CompressOptionsPanel`, `CompressSavingsBanner`, `OptionsSidebar` (`showOutputSettings={false}`), `ToolLoadingStep`, `ToolResultStep` (`showStatusBanner={false}`, `showActionsBar={false}`), `BatchQueueList` ([Components Inventory](../frontend/components-inventory.md))
- **Backend**: `features/compress/` (`dto.rs`, `service.rs`, `codecs.rs`, `target_size.rs`), `commands/image_ops.rs` (`save_images`), `services/file_ops.rs` (`save_images_to_target`) ([Backend Image Pipeline](../backend/image-pipeline.md))

## Verification & QA Tasks
- **`M1-QA-01`** ([ROADMAP.md](../ROADMAP.md)): Golden fixtures (`src-tauri/tests/fixtures/`, including `sample_exif_gps.jpg` and `sample_avif.avif` decode-boundary check; AVIF input decoding returns typed `ErrImageDecode` until a native AVIF decoder is enabled).
- **`M1-QA-02`** ([ROADMAP.md](../ROADMAP.md)): 50-image batch compression, mid-batch cancel (`<= 1s`, zero leftover `.tmp`), backend folder mirroring (`preserve_folder_structure: true`), and EXIF/GPS stripping verification ([Testing Strategy](../testing/testing-strategy.md)).
- **`M1-QA-03`** ([ROADMAP.md](../ROADMAP.md)): Windows WebdriverIO + `tauri-driver` E2E (`e2e/specs/m1-compress-convert.e2e.ts`) covering `/compress` presets, quality slider, EXIF toggle, live `job://progress`, savings banner & `kept_original`, `save_images`, and mid-batch cancel.

[← Back to PRD Index](../README.md)
