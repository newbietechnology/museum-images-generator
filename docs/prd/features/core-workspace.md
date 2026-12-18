# Feature: Common Workspace & Core Pipeline (`FR-CORE`)

| Field | Value |
| :--- | :--- |
| **Domain** | `features/` · [PRD Index](../README.md) |
| **Requirement Scope** | `FR-CORE-01` – `FR-CORE-08` |
| **Route** | Shared across `/compress`, `/remove-bg`, `/convert`, `/enhance`, `/remove-object`, `/thumbnail` |
| **Category** | Core Infrastructure |
| **Batch Support** | Shared queue infrastructure supports both single-item and multi-item batches |

**Related docs**: [UI Layouts & States](../ui/navigation-and-layouts.md) · [Frontend Components](../frontend/components-inventory.md) · [Frontend State & IPC](../frontend/state-and-ipc.md) · [Backend Job Queue & Errors](../backend/job-queue-and-errors.md) · [ROADMAP](../ROADMAP.md)

---

## Summary
Shared ingestion, preview, output naming, overwrite safety, and asynchronous job queue shared across every tool page in the application.

## Core Functionality
- Accepts files and folders via OS drag-and-drop or native file dialogs.
- Decodes 8 standard image formats (`PNG`, `JPEG`, `WebP`, `BMP`, `TIFF`, `GIF` first frame, `ICO`, `AVIF`) natively in Rust.
- Renders a 60fps interactive Before/After split slider with zoom and pan.
- Protects original files via configurable output folders, filename suffixes, and conflict resolution policies.
- Executes work off the main thread via a cancellable background job queue with live progress events.

## Inputs & Outputs
- **Inputs**: Single image, multiple images, or directory trees (depending on tool batch support)
- **Outputs**: Processed image files written to chosen output directory + Explorer reveal action

## User Flow
1. User opens a tool page from the Home catalog (`/`).
2. User drops image(s) or folder onto the workspace dropzone, or clicks the native file picker.
3. App validates file formats and displays preview + file metadata.
4. User adjusts tool options and output destination/suffix.
5. User triggers processing; job queue emits progress and displays final result with Before/After compare and "Reveal in Explorer".

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-CORE-01` | P0 | **Supported Input Formats**: PNG, JPEG, WebP, BMP, TIFF, GIF (first frame extracted cleanly), ICO, AVIF. | All 8 formats decode cleanly via Rust `image` crate (plus AVIF decoder); corrupt or unsupported files display a clear localized error without crashing. |
| `FR-CORE-02` | P1 | **HEIC / HEIF Input Support**: Decode `.heic`/`.heif` photos from iOS devices. | Decodes standard HEIC images via a permissive/BSD/MIT-compatible decoder or OS codec; documented licensing check before bundling (see [Risks & Dependencies](../risks-dependencies.md)). |
| `FR-CORE-03` | P2 | **SVG Input Rasterization**: Rasterize `.svg` files to bitmap using `resvg` at user-specified target width/DPI. | Vector SVG loads into Convert/Compress/Remove-BG pipelines at crisp resolution. |
| `FR-CORE-04` | P0 | **Input Ingestion**: Support OS drag-and-drop onto the workspace, native file picker (single/multi), and folder picker (for batch-enabled tools). | Dropping 1 file opens single-edit preview; dropping ≥2 files or a folder into batch tools populates the batch queue. |
| `FR-CORE-05` | P0 | **Before / After Compare Slider**: Interactive split-view canvas comparing original vs. processed output with zoom & pan. | User can drag the divider smoothly at 60fps, zoom (25%–400%), and fit-to-screen. |
| `FR-CORE-06` | P0 | **Output Management & Overwrite Protection**: Configurable output directory (default: same folder as source or user-defined folder in Settings), filename suffix pattern (e.g., `{name}_nobg`, `{name}_compressed`), and conflict policy (`Auto-rename (1)`, `Ask`, or `Overwrite`). | Default behavior never silently overwrites original files; saved files can be revealed immediately in Windows Explorer via `tauri-plugin-opener`. |
| `FR-CORE-07` | P0 | **Job Queue with Progress & Cancellation**: Non-blocking background queue emitting progress events (`queued`, `running`, `completed`, `failed`, `cancelled`) to UI. | Cancelling an active single or batch job aborts processing within ≤1s, cleans temporary files, and preserves already-completed items in a batch. |
| `FR-CORE-08` | P1 | **Recent Files / Session History**: Sidebar or drawer showing recently processed files in the app with quick re-open or "Reveal in Folder". | Displays last 20 processed items persisted locally (metadata/paths only), with a "Clear History" action. |

## Edge Cases & Error Handling
- **Corrupt or truncated image**: Decoding fails gracefully with `ERR_IMAGE_DECODE`; item is marked failed without halting remaining batch items.
- **Unsupported file extension dropped**: Non-image files are filtered out and summarized in a localized toast ("2 unsupported files skipped").
- **Read-only or missing output folder**: Pre-flight write check fails early with `ERR_OUTPUT_NOT_WRITABLE` and prompts the user to pick another folder.
- **Cancellation mid-batch**: Already completed files remain saved on disk; current item aborts within ≤1s and temp `.tmp` output is deleted.
- **Zero-byte or huge dimension image**: Zero-byte files fail immediately; oversized dimensions warn before allocating decode buffers.

## Dependencies
- **Frontend**: `ToolLayout`, `Dropzone`, `BeforeAfterSlider`, `JobProgress`, `BatchQueueList` ([Components Inventory](../frontend/components-inventory.md))
- **Backend**: `services/job_queue.rs`, `services/config_store.rs`, `commands/jobs.rs` ([Job Queue & Errors](../backend/job-queue-and-errors.md), [Sidecars, Storage & Security](../backend/sidecars-storage-security.md))

[← Back to PRD Index](../README.md)
