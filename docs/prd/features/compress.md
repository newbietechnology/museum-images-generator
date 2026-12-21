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
Reduces image file sizes locally using specialized high-efficiency Rust/C-ABI codecs (`mozjpeg`, `oxipng`, `libwebp`, `ravif`) with live size savings comparison and batch folder support.

## Core Functionality
- Encodes images with production-grade compression codecs rather than unoptimized defaults.
- Offers quality sliders, lossless mode, EXIF/GPS metadata stripping, and keep-original-if-smaller protection. *(Per-screen "Max Dimension (px)" and per-screen "Output Settings" controls are omitted from the `/compress` sidebar; original pixel dimensions are preserved and output folder, filename suffix, and conflict policy delegate to global `/settings` defaults.)*
- Computes and displays original vs. compressed byte size and percentage saved.
- Supports batch and recursive folder compression with optional directory structure mirroring.

## Inputs & Outputs
- **Inputs**: Single image or batch (files/folder)
- **Outputs**: Optimized JPEG, PNG, WebP, or AVIF

## User Flow
1. User drops one or more images (or folder) into `/compress`.
2. User chooses a preset (`Balanced`, `Max Compression`, `Lossless`) or customizes output format, quality (`1–100`), lossless toggle, EXIF strip toggle, and keep-original-if-smaller toggle *(output folder, filename suffix, and conflict policy use global Settings defaults)*.
3. For single images, preview and post-run comparison show before/after visual quality and byte reduction (`%`).
4. User clicks Compress; completed jobs display a circular savings ring + per-file and total bytes saved.

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-CMP-01` | P0 | **Codec Engines**: Dedicated high-efficiency encoders: `mozjpeg` (JPEG), `oxipng` (PNG), `libwebp` (WebP), `ravif` (AVIF). | Encoders produce visibly equivalent quality at meaningfully smaller byte sizes than naive `image` crate defaults. |
| `FR-CMP-02` | P0 | **Quality & Lossless Controls**: Quality slider (1–100) for lossy formats and Lossless toggle (PNG/WebP). | Adjusting quality updates estimated output size and visual preview for single images within < 1s. |
| `FR-CMP-03` | P0 | **Metadata Privacy Control**: Toggle to strip EXIF/XMP/GPS metadata (privacy). *(Backend `CompressOptions.max_dimension` remains supported at `null` default, while a per-screen "Max Dimension (px)" input and per-screen "Output Settings" panel are out of scope for `/compress` UI.)* | Stripping EXIF removes GPS/camera tags verified via metadata inspection; `/compress` preserves source dimensions (`max_dimension: null`) and delegates output directory/suffix/conflict policy to global Settings. |
| `FR-CMP-04` | P0 | **Size Savings Telemetry (Local UI)**: Display Original Size, Compressed Size, and Percentage Saved (`%`) per file and total batch savings. | Values match exact bytes written to disk; if compressed output exceeds original size in lossless/high-quality mode, warn user or keep smallest option. |
| `FR-CMP-05` | P0 | **Batch & Folder Compression**: Support multi-file and recursive folder compression with option to mirror folder hierarchy. | Batch preserves relative subfolders when "Keep folder structure" is enabled. |
| `FR-CMP-06` | P1 | **Target File Size Mode**: User specifies a max KB/MB target (e.g., `200 KB` for marketplace/web forms); binary search finds highest quality under target. | Output file size is `<= target` within ≤5 encoding iterations, or reports minimum achievable size if unreachable without resizing. |

## Edge Cases & Error Handling
- **Already-optimized file becomes larger after re-encoding**: Display warning badge (`+X% larger`) and offer "Keep original if smaller" toggle (enabled by default for batch).
- **Alpha PNG compressed as JPEG**: Composites transparency onto white (or configured fill color) so no black artifacts appear.
- **Target File Size (`P1`) unattainable at current dimensions**: After 5 binary-search steps at minimum quality, notifies user that resizing is required to reach target KB.
- **Animated GIF input**: Warns user that only first frame is compressed (animated GIF/WebP encoding out of v1.0 scope).

## Dependencies
- **Frontend**: `routes/compress/+page.svelte`, `OptionsSidebar` (`showOutputSettings={false}`), `BatchQueueList` ([Components Inventory](../frontend/components-inventory.md))
- **Backend**: `features/compress/` (`dto.rs`, `service.rs`) ([Backend Image Pipeline](../backend/image-pipeline.md))

[← Back to PRD Index](../README.md)
