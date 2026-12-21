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
Converts single images or entire directory trees cleanly between all supported raster formats, including multi-resolution `.ico` generation and safe alpha flattening.

## Core Functionality
- Converts any of the 8 supported input formats into PNG, JPEG, WebP, AVIF, BMP, TIFF, ICO, or GIF.
- Exposes per-format options (lossy quality, transparency fill color for non-alpha targets, multi-size `.ico` selection).
- Preserves sRGB color consistency and handles batch folder mirroring.

## Inputs & Outputs
- **Inputs**: Any supported input format (single or batch/folder)
- **Outputs**: PNG, JPEG, WebP, AVIF, BMP, TIFF, ICO (multi-size), GIF

## User Flow
1. User drops files or a folder into `/convert`.
2. User selects target output format (`PNG`, `JPEG`, `WebP`, `AVIF`, `BMP`, `TIFF`, `ICO`, `GIF`).
3. User adjusts format-specific controls (e.g., transparency fill color for JPEG/BMP, or icon dimensions for `.ico`).
4. User toggles "Keep folder structure" (if folder batch) and clicks Convert.

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-CNV-01` | P0 | **Broad Format Matrix**: Convert any supported input format to PNG, JPEG, WebP, AVIF, BMP, TIFF, ICO, or GIF. | All valid input-to-output pairs succeed without color-space inversion (sRGB preserved; CMYK TIFF/JPEG handled gracefully). |
| `FR-CNV-02` | P0 | **Format-Specific Options**: Quality slider for JPEG/WebP/AVIF; transparency background fill color when converting alpha images (PNG/WebP) to non-alpha targets (JPEG/BMP); multi-resolution icon sizes (`16, 32, 48, 64, 128, 256px`) for `.ico`. | Generated `.ico` validates as a true multi-resolution Windows icon; transparent-to-JPEG conversion never produces random black artifacts. |
| `FR-CNV-03` | P0 | **Batch Conversion & Folder Structure**: Convert multiple files or entire directory trees with optional "Keep folder structure". | Source directory structure is mirrored accurately under target output directory when toggled on. |

## Edge Cases & Error Handling
- **Non-square image converted to `.ico`**: Scales proportionally and pads transparently onto square canvas before encoding each requested icon size.
- **CMYK JPEG / 16-bit TIFF input**: Converts to 8-bit sRGB cleanly before target encoding to avoid inverted colors.
- **Source and target format + folder identical with Overwrite off**: Suffix or `(1)` auto-rename prevents overwriting the source file.
- **Multi-page TIFF or animated GIF**: Extracts page/frame 0 and informs the user in the UI tooltip.

## Dependencies
- **Frontend**: `routes/convert/+page.svelte`, `OptionsSidebar`, `BatchQueueList` ([Components Inventory](../frontend/components-inventory.md))
- **Backend**: `features/convert/` (`dto.rs`, `service.rs`) ([Backend Image Pipeline](../backend/image-pipeline.md))

[← Back to PRD Index](../README.md)
