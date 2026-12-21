# Feature: Remove Background (`FR-RB` — `/remove-bg`)

| Field | Value |
| :--- | :--- |
| **Domain** | `features/` · [PRD Index](../README.md) |
| **Requirement Scope** | `FR-RB-01` – `FR-RB-06` |
| **Route** | `/remove-bg` |
| **Category** | Edit |
| **Batch Support** | **Yes** (multi-file & folder) |

**Related docs**: [Screen Specs](../ui/screen-specs.md) · [Model Catalog & Licensing](../model/catalog-and-licensing.md) · [Inference Pipelines](../model/inference-pipelines.md) · [Hardware & Budgets](../model/hardware-and-budgets.md) · [ROADMAP](../ROADMAP.md)

---

## Summary
Removes image backgrounds locally using ONNX segmentation models, outputting transparent PNG/WebP or composite images with solid or custom backgrounds—individually or in batch.

## Core Functionality
- Performs foreground/background alpha segmentation locally via ONNX Runtime (`ort`).
- Supports transparent export (PNG/WebP) as well as solid color or custom background image replacement.
- Processes single images or multi-file/folder batches asynchronously.
- Provides optional edge feathering/decontamination and Konva manual brush mask refinement (`P1`).

## Inputs & Outputs
- **Inputs**: Single image or batch (files/folder) in any supported format (`FR-CORE-01`)
- **Outputs**: Transparent PNG or WebP; or flattened PNG/JPEG/WebP on solid color / custom background image

## User Flow
1. User drops image(s) into `/remove-bg`.
2. App checks whether default model (`BiRefNet-lite` or `IS-Net`) is installed; if missing, shows inline Model Required prompt.
3. User picks model profile (Light vs. Balanced) and output background mode (`Transparent`, `Solid Color`, or `Custom Image`).
4. User clicks Process; job runs and renders checkerboard before/after preview (with optional edge refine or manual mask brush).
5. User exports single image or batch outputs to target folder.

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-RB-01` | P0 | **Local AI Segmentation**: Run ONNX segmentation using **BiRefNet-lite** (MIT license, default) with **IS-Net / U²-Net-p** (Apache-2.0 / MIT) as lightweight fallback. | *Licensing rule*: **Do NOT use RMBG-1.4 or RMBG-2.0** (non-commercial license) if the app may be distributed commercially. |
| `FR-RB-02` | P0 | **Output Background Options**: Export with alpha transparency (PNG/WebP), solid color fill (color picker + presets like white `#FFFFFF` for e-commerce), or custom background image overlay. | Alpha edges blend smoothly against chosen solid/image background without dark/white halo artifacts. |
| `FR-RB-03` | P0 | **Batch Background Removal**: Process multiple selected images or a folder sequentially through the job queue. | Batch of 20 images (1024px) completes reliably with per-item status, aggregate progress bar, and individual error isolation. |
| `FR-RB-04` | P1 | **Edge Refinement**: Adjustable feather/softness and alpha matting/decontamination toggle to reduce color fringe around hair and semi-transparent edges. | Slider/toggle updates preview cleanly without re-running full neural network inference when only post-processing mask. |
| `FR-RB-05` | P1 | **Manual Mask Brush (Restore / Erase)**: Konva-based brush overlay allowing the user to paint back missed foreground or erase leftover background on the generated alpha mask. | Supports brush size, restore/erase toggle, undo/redo, and applies directly to final export. |
| `FR-RB-06` | P0 | **Performance Benchmark**: Fast inference on consumer Windows laptops. | A 1024×1024 image completes inference + export in **< 3.0 seconds on CPU** on a mid-range 4-core/8-thread laptop, and faster via DirectML GPU. |

## Edge Cases & Error Handling
- **No segmentation model installed**: Processing button disabled; inline banner directs user to 1-click download (`BiRefNet-lite`) or Model Manager.
- **Image has no clear foreground / blank canvas**: Returns empty or full mask cleanly without dividing by zero or crashing.
- **DirectML GPU OOM or driver error**: Automatically retries inference on CPU Execution Provider and surfaces a non-fatal notice.
- **Custom background image smaller/different aspect ratio**: Scales background cover-fit (centered) to match foreground dimensions without distortion.
- **Transparent output selected with JPEG extension**: UI prevents selecting `.jpg` for transparent mode or switches automatically to `.png`.

## Dependencies
- **Frontend**: `routes/remove-bg/+page.svelte`, `ModelRequiredBanner`, `BeforeAfterSlider` ([Components Inventory](../frontend/components-inventory.md))
- **Backend & AI**: `features/remove_bg/` (`dto.rs`, `service.rs`) delegating inference to `services/ort_runtime.rs` ([Sidecars, Storage & Security](../backend/sidecars-storage-security.md)), BiRefNet-lite / IS-Net specs ([Inference Pipelines](../model/inference-pipelines.md))

[← Back to PRD Index](../README.md)
