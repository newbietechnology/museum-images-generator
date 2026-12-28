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
Enhances and enlarges low-resolution single images by `2x`, `4x`, `6x`, `8x`, or `10x` locally using a single tiled `4x` Real-ESRGAN ONNX pass plus `Lanczos3` post-resize (`2x` downsample or `1.5×`/`2.0×`/`2.5×` for `6x`/`8x`/`10x`) to keep memory bounded on 8 GB systems.

## Core Functionality
- Runs Real-ESRGAN super-resolution models locally (`realesr-general-x4v3` default, `RealESRGAN_x4plus` quality, `x4plus_anime` P1).
- Splits large inputs into overlapping tiles with seam-free blending to avoid OOM crashes.
- Guards against extreme output sizes and reports tile-by-tile progress with instant cancellation.

## Inputs & Outputs
- **Inputs**: Single image (batch out of scope in v1.0 due to memory/time constraints)
- **Outputs**: `2x`, `4x`, `6x`, `8x`, or `10x` upscaled PNG, JPEG, or WebP (capped at `16,384 px` max output dimension; `16,383 px` for WebP)

## User Flow
1. User drops a single image into `/enhance`.
2. User chooses scale factor (`2x`, `4x`, `6x`, `8x`, or `10x`) and model (`General Fast` vs. `High Quality` vs. `Anime/Illustration`).
3. App checks model availability and validates input dimensions against the size guard.
4. User clicks Upscale; backend emits per-tile progress (`Tile 4/16`).
5. User inspects zoomed before/after slider and exports.

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-UP-01` | P0 | **Local Super-Resolution Models**: Support Real-ESRGAN ONNX models: `realesr-general-x4v3` (small, default, Apache-2.0/BSD) and `RealESRGAN_x4plus` (quality, BSD-3-Clause). | Both models load via `ort` and output crisp native `4x` textures (or `Lanczos3`-resized `2x`/`6x`/`8x`/`10x` outputs from the single `4x` pass) without checkerboard artifacts. |
| `FR-UP-02` | P1 | **Anime / Illustration Model**: Support `RealESRGAN_x4plus_anime_6B` for clean line-art and illustrations. | Selectable in tool options when installed via Model Manager. |
| `FR-UP-03` | P0 | **Tiled Inference with Overlap Blending**: Process images in overlapping tiles (e.g., 256×256 or 512×512 with 16–32px pad) to cap peak RAM/VRAM usage. | No visible seam lines between tiles; peak inference memory stays within budget on 8 GB RAM systems. |
| `FR-UP-04` | P0 | **Input/Output Size Guard, Tile Progress & Cancel**: Enforce a configurable max input dimension guard (warn above `2048px`, require confirmation above `4096px`), a hard backend output cap of `16,384 px` (`16,383 px` for WebP), per-tile progress (`Tile 4/16`), and instant cancellation. | Oversized outputs fail fast with `ErrValidation` before inference; cancelling mid-upscale stops before the next tile and frees buffers immediately. |

## Edge Cases & Error Handling
- **Input larger than 4096px or output above 16,384px (`16,383px` WebP)**: UI warns above `2048px` / requires confirmation above `4096px` with estimated output dimensions, while the backend hard-blocks outputs exceeding `16,384 px` (`16,383 px` for WebP) up front with `ErrValidation` to prevent OOM on 8 GB laptops.
- **Image has alpha transparency**: Separates RGB and alpha channels, upscales RGB via Real-ESRGAN and alpha cleanly (Lanczos3 or alpha pass), then recombines.
- **Batch drop attempted**: Displays polite notice that Upscale processes one image at a time and loads the first file.
- **GPU VRAM exhausted mid-tile**: Halves tile size (`512 → 256`) or falls back to CPU Execution Provider gracefully.

## Dependencies
- **Frontend**: `routes/enhance/+page.svelte`, `BeforeAfterSlider`, `ModelRequiredBanner` ([Components Inventory](../frontend/components-inventory.md))
- **Backend & AI**: `features/upscale/` (`dto.rs`, `service.rs`) delegating inference to `services/ort_runtime.rs` ([Sidecars, Storage & Security](../backend/sidecars-storage-security.md)), Real-ESRGAN tiling spec ([Inference Pipelines](../model/inference-pipelines.md))

[← Back to PRD Index](../README.md)
