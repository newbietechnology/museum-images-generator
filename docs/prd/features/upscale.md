# Feature: Upscale Image (`FR-UP` — `/enhance`)

| Field | Value |
| :--- | :--- |
| **Domain** | `features/` · [PRD Index](../README.md) |
| **Requirement Scope** | `FR-UP-01` – `FR-UP-04` |
| **Route** | `/enhance` |
| **Category** | AI |
| **Batch Support** | **No** (single image only) |

**Related docs**: [Screen Specs](../ui/screen-specs.md) · [Inference Pipelines](../model/inference-pipelines.md) · [Hardware & Budgets](../model/hardware-and-budgets.md) · [ROADMAP](../ROADMAP.md)

---

## Summary
Enhances and enlarges low-resolution single images by 2x or 4x locally using tiled Real-ESRGAN ONNX inference to keep memory bounded on 8 GB systems.

## Core Functionality
- Runs Real-ESRGAN super-resolution models locally (`realesr-general-x4v3` default, `RealESRGAN_x4plus` quality, `x4plus_anime` P1).
- Splits large inputs into overlapping tiles with seam-free blending to avoid OOM crashes.
- Guards against extreme output sizes and reports tile-by-tile progress with instant cancellation.

## Inputs & Outputs
- **Inputs**: Single image (batch out of scope in v1.0 due to memory/time constraints)
- **Outputs**: 2x or 4x upscaled PNG, JPEG, or WebP

## User Flow
1. User drops a single image into `/enhance`.
2. User chooses scale factor (`2x` or `4x`) and model (`General Fast` vs. `High Quality` vs. `Anime/Illustration`).
3. App checks model availability and validates input dimensions against the size guard.
4. User clicks Upscale; backend emits per-tile progress (`Tile 4/16`).
5. User inspects zoomed before/after slider and exports.

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-UP-01` | P0 | **Local Super-Resolution Models**: Support Real-ESRGAN ONNX models: `realesr-general-x4v3` (small, default, Apache-2.0/BSD) and `RealESRGAN_x4plus` (quality, BSD-3-Clause). | Both models load via `ort` and output crisp 4x (or downsampled 2x) textures without checkerboard artifacts. |
| `FR-UP-02` | P1 | **Anime / Illustration Model**: Support `RealESRGAN_x4plus_anime_6B` for clean line-art and illustrations. | Selectable in tool options when installed via Model Manager. |
| `FR-UP-03` | P0 | **Tiled Inference with Overlap Blending**: Process images in overlapping tiles (e.g., 256×256 or 512×512 with 16–32px pad) to cap peak RAM/VRAM usage. | No visible seam lines between tiles; peak inference memory stays within budget on 8 GB RAM systems. |
| `FR-UP-04` | P0 | **Input Size Guard, Tile Progress & Cancel**: Enforce a configurable max input dimension guard (e.g., warn above 2048px, block or require confirmation above 4096px), emit per-tile progress (`Tile 4/16`), and support instant cancellation. | Cancelling mid-upscale stops before the next tile and frees buffers immediately. |

## Edge Cases & Error Handling
- **Input larger than 4096px**: Blocks accidental 16K output with a clear confirmation dialog showing estimated output dimensions and processing time.
- **Image has alpha transparency**: Separates RGB and alpha channels, upscales RGB via Real-ESRGAN and alpha cleanly (Lanczos3 or alpha pass), then recombines.
- **Batch drop attempted**: Displays polite notice that Upscale processes one image at a time and loads the first file.
- **GPU VRAM exhausted mid-tile**: Halves tile size (`512 → 256`) or falls back to CPU Execution Provider gracefully.

## Dependencies
- **Frontend**: `routes/enhance/+page.svelte`, `BeforeAfterSlider`, `ModelRequiredBanner` ([Components Inventory](../frontend/components-inventory.md))
- **Backend & AI**: `features/upscale/` (`dto.rs`, `service.rs`) delegating inference to `services/ort_runtime.rs` ([Sidecars, Storage & Security](../backend/sidecars-storage-security.md)), Real-ESRGAN tiling spec ([Inference Pipelines](../model/inference-pipelines.md))

[← Back to PRD Index](../README.md)
