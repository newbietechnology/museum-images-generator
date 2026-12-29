# Feature: Erase / Remove Object (`FR-ER` — `/remove-object`)

| Field | Value |
| :--- | :--- |
| **Domain** | `features/` · [PRD Index](../README.md) |
| **Requirement Scope** | `FR-ER-01` – `FR-ER-04` |
| **Route** | `/remove-object` |
| **Category** | AI |
| **Batch Support** | **No** (single image only) |

**Related docs**: [Canvas & Konva Specs](../ui/canvas-konva-specs.md) · [Interactions & Shortcuts](../ui/interactions-a11y-i18n.md) · [Inference Pipelines](../model/inference-pipelines.md) · [ROADMAP](../ROADMAP.md)

---

## Summary
Interactive canvas tool allowing users to paint over unwanted objects, watermarks, or blemishes and remove them locally via AI inpainting (`MI-GAN` or `LaMa`) with multi-pass undo/redo.

## Core Functionality
- Interactive `konva` / `svelte-konva` canvas with brush, eraser, variable brush size, translucent mask overlay, zoom/pan, and undo/redo.
- Generates exact 1:1 source-resolution binary masks and executes local ONNX inpainting (`MI-GAN` default, `LaMa` quality).
- Supports iterative multi-pass cleanup where each pass updates the working canvas while preserving full history.

## Inputs & Outputs
- **Inputs**: Single image (batch out of scope)
- **Outputs**: Inpainted PNG, JPEG, or WebP at original image resolution

## User Flow
1. User drops a single image into `/remove-object`.
2. User paints over unwanted objects using the Konva brush (adjusting size with `[` / `]`, panning with `Space + Drag`, zooming with wheel).
3. User clicks Erase; backend runs MI-GAN/LaMa inpainting on the masked region.
4. Result replaces the active canvas for inspection; user can paint another pass or `Ctrl+Z` back to a previous pass.
5. User exports final image.

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-ER-01` | P0 | **Interactive Mask Editor (`konva` / `svelte-konva`)**: Canvas supporting brush stroke painting, eraser mode (to fix mask overdraw), adjustable brush size (`5px–200px`), translucent red/magenta mask overlay, mouse-wheel zoom & spacebar/drag pan, and stroke-level Undo/Redo stack (`Ctrl+Z` / `Ctrl+Y`). | Drawing stays responsive (≥60fps) on images up to 4K resolution; exported binary mask aligns 1:1 with source image coordinates. |
| `FR-ER-02` | P0 | **Local AI Inpainting Models**: Run **LaMa ONNX** (`Carve/LaMa-ONNX` Opset 17 `lama_fp32.onnx`, Apache-2.0, ~208 MB, default curated model), **LaMa Manga ONNX** (`mayocream/lama-manga-onnx`, Apache-2.0, ~207 MB), and **MI-GAN** (MIT license, ~30 MB) via ONNX Runtime on CPU or DirectML (with automatic CPU fallback + `CpuFallback` warning on unsupported DirectML ops such as 5D `MatMul`). | Masked region is filled cleanly without ghosting or bounding-box seams (via pre-inference mask dilation, conservative downscaling, and feathered compositing), logging structured stage timings to `app.log`. |
| `FR-ER-03` | P0 | **Multi-Pass Iterative Editing**: Result becomes the new active canvas image so the user can paint a second pass or revert to original / previous pass. | History stack tracks both brush strokes and completed inpaint passes. |
| `FR-ER-04` | P2 | **Click-to-Select Object Masking**: Optional integration of MobileSAM / SAM-lite ONNX so users can click an object once to auto-generate the erase mask before refining with brush. | Clicking an object highlights and generates its mask in < 1.5s. |

## Edge Cases & Error Handling
- **User clicks Erase with empty mask (or erases all painted pixels)**: `hasMask` tracks live mask coverage and disables the Erase button / prompts "Paint over an area to erase first".
- **High-DPI Windows scaling (125%/150%/200%) & EXIF-rotated photos**: Konva stage-to-image coordinate mapping normalizes `devicePixelRatio` and `get_image_info` returns post-EXIF-orientation dimensions and previews so exported 1:1 masks always align with decoded source dimensions.
- **Very large mask (>50% of image)**: Warns user that MI-GAN performs best on small/medium objects and suggests switching to `LaMa` if installed.
- **User loads a new image with unsaved passes**: Prompts confirmation before discarding edit history.

## Dependencies
- **Frontend**: `routes/remove-object/+page.svelte`, `MaskEditor` (`konva` / `svelte-konva`) ([Canvas & Konva Specs](../ui/canvas-konva-specs.md))
- **Backend & AI**: `features/erase_object/` (`dto.rs`, `service.rs`) delegating inference to `services/ort_runtime.rs` ([Sidecars, Storage & Security](../backend/sidecars-storage-security.md)), MI-GAN / LaMa pre/post-processing ([Inference Pipelines](../model/inference-pipelines.md))

[← Back to PRD Index](../README.md)
