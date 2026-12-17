# 02 — Feature Catalog & Functional Requirements

| Field | Value |
| :--- | :--- |
| **Module** | `02-features` |
| **Version** | 0.1 |
| **Status** | Draft |
| **Owner Role** | Product Lead |
| **Last Updated** | 2026-12-17 |

**Purpose & Audience**: Authoritative functional specification for all 8 feature areas (Common Workspace, 6 Image/AI Tools, and Settings). Covers core functionality, inputs/outputs, user flows, acceptance criteria (`FR-*`), edge cases, and cross-module dependencies for PM, Frontend, Backend, AI, and QA.

**Related documents**: [README Index](./README.md) · [01 Product Overview](./01-product-overview.md) · [03 UI/UX](./03-ui-ux.md) · [04 Frontend (Svelte)](./04-frontend-svelte.md) · [05 Backend (Rust)](./05-backend-rust.md) · [06 AI Models](./06-ai-models.md) · [ROADMAP](./ROADMAP.md)

> **Priority Legend**: **P0** = Must-have for v1.0 launch; **P1** = Should-have in v1.0 (cut-line candidate); **P2** = Stretch / post-v1.0.

---

## 1. Common Workspace & Core Pipeline (`FR-CORE`)

### Summary
Shared ingestion, preview, output naming, overwrite safety, and asynchronous job queue shared across every tool page in the application.

### Core Functionality
- Accepts files and folders via OS drag-and-drop or native file dialogs.
- Decodes 8 standard image formats (`PNG`, `JPEG`, `WebP`, `BMP`, `TIFF`, `GIF` first frame, `ICO`, `AVIF`) natively in Rust.
- Renders a 60fps interactive Before/After split slider with zoom and pan.
- Protects original files via configurable output folders, filename suffixes, and conflict resolution policies.
- Executes work off the main thread via a cancellable background job queue with live progress events.

### Metadata
- **Route**: Shared across `/compress`, `/remove-bg`, `/convert`, `/enhance`, `/remove-object`, `/thumbnail`
- **Category**: Core Infrastructure
- **Inputs**: Single image, multiple images, or directory trees (depending on tool batch support)
- **Outputs**: Processed image files written to chosen output directory + Explorer reveal action
- **Batch Support**: Shared queue infrastructure supports both single-item and multi-item batches

### User Flow
1. User opens a tool page from the Home catalog (`/`).
2. User drops image(s) or folder onto the workspace dropzone, or clicks the native file picker.
3. App validates file formats and displays preview + file metadata.
4. User adjusts tool options and output destination/suffix.
5. User triggers processing; job queue emits progress and displays final result with Before/After compare and "Reveal in Explorer".

### Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-CORE-01` | P0 | **Supported Input Formats**: PNG, JPEG, WebP, BMP, TIFF, GIF (first frame extracted cleanly), ICO, AVIF. | All 8 formats decode cleanly via Rust `image` crate (plus AVIF decoder); corrupt or unsupported files display a clear localized error without crashing. |
| `FR-CORE-02` | P1 | **HEIC / HEIF Input Support**: Decode `.heic`/`.heif` photos from iOS devices. | Decodes standard HEIC images via a permissive/BSD/MIT-compatible decoder or OS codec; documented licensing check before bundling (see [09 Risks & Dependencies](./09-risks-dependencies.md)). |
| `FR-CORE-03` | P2 | **SVG Input Rasterization**: Rasterize `.svg` files to bitmap using `resvg` at user-specified target width/DPI. | Vector SVG loads into Convert/Compress/Remove-BG pipelines at crisp resolution. |
| `FR-CORE-04` | P0 | **Input Ingestion**: Support OS drag-and-drop onto the workspace, native file picker (single/multi), and folder picker (for batch-enabled tools). | Dropping 1 file opens single-edit preview; dropping ≥2 files or a folder into batch tools populates the batch queue. |
| `FR-CORE-05` | P0 | **Before / After Compare Slider**: Interactive split-view canvas comparing original vs. processed output with zoom & pan. | User can drag the divider smoothly at 60fps, zoom (25%–400%), and fit-to-screen. |
| `FR-CORE-06` | P0 | **Output Management & Overwrite Protection**: Configurable output directory (default: same folder as source or user-defined folder in Settings), filename suffix pattern (e.g., `{name}_nobg`, `{name}_compressed`), and conflict policy (`Auto-rename (1)`, `Ask`, or `Overwrite`). | Default behavior never silently overwrites original files; saved files can be revealed immediately in Windows Explorer via `tauri-plugin-opener`. |
| `FR-CORE-07` | P0 | **Job Queue with Progress & Cancellation**: Non-blocking background queue emitting progress events (`queued`, `running`, `completed`, `failed`, `cancelled`) to UI. | Cancelling an active single or batch job aborts processing within ≤1s, cleans temporary files, and preserves already-completed items in a batch. |
| `FR-CORE-08` | P1 | **Recent Files / Session History**: Sidebar or drawer showing recently processed files in the app with quick re-open or "Reveal in Folder". | Displays last 20 processed items persisted locally (metadata/paths only), with a "Clear History" action. |

### Edge Cases & Error Handling
- **Corrupt or truncated image**: Decoding fails gracefully with `ERR_IMAGE_DECODE`; item is marked failed without halting remaining batch items.
- **Unsupported file extension dropped**: Non-image files are filtered out and summarized in a localized toast ("2 unsupported files skipped").
- **Read-only or missing output folder**: Pre-flight write check fails early with `ERR_OUTPUT_NOT_WRITABLE` and prompts the user to pick another folder.
- **Cancellation mid-batch**: Already completed files remain saved on disk; current item aborts within ≤1s and temp `.tmp` output is deleted.
- **Zero-byte or huge dimension image**: Zero-byte files fail immediately; oversized dimensions warn before allocating decode buffers.

### Dependencies
- **Frontend**: `ToolLayout`, `Dropzone`, `BeforeAfterSlider`, `JobProgress`, `BatchQueueList` ([04 Frontend](./04-frontend-svelte.md))
- **Backend**: `services/job_queue.rs`, `services/config_store.rs`, `commands/jobs.rs` ([05 Backend](./05-backend-rust.md))

---

## 2. Remove Background (`FR-RB` — `/remove-bg`)

### Summary
Removes image backgrounds locally using ONNX segmentation models, outputting transparent PNG/WebP or composite images with solid or custom backgrounds—individually or in batch.

### Core Functionality
- Performs foreground/background alpha segmentation locally via ONNX Runtime (`ort`).
- Supports transparent export (PNG/WebP) as well as solid color or custom background image replacement.
- Processes single images or multi-file/folder batches asynchronously.
- Provides optional edge feathering/decontamination and Konva manual brush mask refinement (`P1`).

### Metadata
- **Route**: `/remove-bg`
- **Category**: Edit
- **Inputs**: Single image or batch (files/folder) in any supported format (`FR-CORE-01`)
- **Outputs**: Transparent PNG or WebP; or flattened PNG/JPEG/WebP on solid color / custom background image
- **Batch Support**: **Yes** (multi-file & folder)

### User Flow
1. User drops image(s) into `/remove-bg`.
2. App checks whether default model (`BiRefNet-lite` or `IS-Net`) is installed; if missing, shows inline Model Required prompt.
3. User picks model profile (Light vs. Balanced) and output background mode (`Transparent`, `Solid Color`, or `Custom Image`).
4. User clicks Process; job runs and renders checkerboard before/after preview (with optional edge refine or manual mask brush).
5. User exports single image or batch outputs to target folder.

### Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-RB-01` | P0 | **Local AI Segmentation**: Run ONNX segmentation using **BiRefNet-lite** (MIT license, default) with **IS-Net / U²-Net-p** (Apache-2.0 / MIT) as lightweight fallback. | *Licensing rule*: **Do NOT use RMBG-1.4 or RMBG-2.0** (non-commercial license) if the app may be distributed commercially. |
| `FR-RB-02` | P0 | **Output Background Options**: Export with alpha transparency (PNG/WebP), solid color fill (color picker + presets like white `#FFFFFF` for e-commerce), or custom background image overlay. | Alpha edges blend smoothly against chosen solid/image background without dark/white halo artifacts. |
| `FR-RB-03` | P0 | **Batch Background Removal**: Process multiple selected images or a folder sequentially through the job queue. | Batch of 20 images (1024px) completes reliably with per-item status, aggregate progress bar, and individual error isolation. |
| `FR-RB-04` | P1 | **Edge Refinement**: Adjustable feather/softness and alpha matting/decontamination toggle to reduce color fringe around hair and semi-transparent edges. | Slider/toggle updates preview cleanly without re-running full neural network inference when only post-processing mask. |
| `FR-RB-05` | P1 | **Manual Mask Brush (Restore / Erase)**: Konva-based brush overlay allowing the user to paint back missed foreground or erase leftover background on the generated alpha mask. | Supports brush size, restore/erase toggle, undo/redo, and applies directly to final export. |
| `FR-RB-06` | P0 | **Performance Benchmark**: Fast inference on consumer Windows laptops. | A 1024×1024 image completes inference + export in **< 3.0 seconds on CPU** on a mid-range 4-core/8-thread laptop, and faster via DirectML GPU. |

### Edge Cases & Error Handling
- **No segmentation model installed**: Processing button disabled; inline banner directs user to 1-click download (`BiRefNet-lite`) or Model Manager.
- **Image has no clear foreground / blank canvas**: Returns empty or full mask cleanly without dividing by zero or crashing.
- **DirectML GPU OOM or driver error**: Automatically retries inference on CPU Execution Provider and surfaces a non-fatal notice.
- **Custom background image smaller/different aspect ratio**: Scales background cover-fit (centered) to match foreground dimensions without distortion.
- **Transparent output selected with JPEG extension**: UI prevents selecting `.jpg` for transparent mode or switches automatically to `.png`.

### Dependencies
- **Frontend**: `routes/remove-bg/+page.svelte`, `ModelRequiredBanner`, `BeforeAfterSlider` ([04 Frontend](./04-frontend-svelte.md))
- **Backend & AI**: `services/ort_runtime.rs` ([05 Backend](./05-backend-rust.md)), BiRefNet-lite / IS-Net specs ([06 AI Models](./06-ai-models.md))

---

## 3. Compress Image (`FR-CMP` — `/compress`)

### Summary
Reduces image file sizes locally using specialized high-efficiency Rust/C-ABI codecs (`mozjpeg`, `oxipng`, `libwebp`, `ravif`) with live size savings comparison and batch folder support.

### Core Functionality
- Encodes images with production-grade compression codecs rather than unoptimized defaults.
- Offers quality sliders, lossless mode, EXIF/GPS metadata stripping, and optional max-dimension resizing.
- Computes and displays original vs. compressed byte size and percentage saved.
- Supports batch and recursive folder compression with optional directory structure mirroring.

### Metadata
- **Route**: `/compress`
- **Category**: Edit
- **Inputs**: Single image or batch (files/folder)
- **Outputs**: Optimized JPEG, PNG, WebP, or AVIF
- **Batch Support**: **Yes** (multi-file & folder)

### User Flow
1. User drops one or more images (or folder) into `/compress`.
2. User chooses a preset (`Balanced`, `Max Compression`, `Lossless`) or customizes format, quality (`1–100`), EXIF strip toggle, and max dimension.
3. For single images, live preview updates showing before/after visual quality and projected byte reduction (`%`).
4. User clicks Compress / Export; batch jobs display per-file and total MB saved.

### Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-CMP-01` | P0 | **Codec Engines**: Dedicated high-efficiency encoders: `mozjpeg` (JPEG), `oxipng` (PNG), `libwebp` (WebP), `ravif` (AVIF). | Encoders produce visibly equivalent quality at meaningfully smaller byte sizes than naive `image` crate defaults. |
| `FR-CMP-02` | P0 | **Quality & Lossless Controls**: Quality slider (1–100) for lossy formats and Lossless toggle (PNG/WebP). | Adjusting quality updates estimated output size and visual preview for single images within < 1s. |
| `FR-CMP-03` | P0 | **Metadata & Resize Controls**: Toggle to strip EXIF/XMP/GPS metadata (privacy), and optional "Max Dimension" (width/height cap preserving aspect ratio). | Stripping EXIF removes GPS/camera tags verified via metadata inspection; max dimension scales down proportionally without upscaling smaller images. |
| `FR-CMP-04` | P0 | **Size Savings Telemetry (Local UI)**: Display Original Size, Compressed Size, and Percentage Saved (`%`) per file and total batch savings. | Values match exact bytes written to disk; if compressed output exceeds original size in lossless/high-quality mode, warn user or keep smallest option. |
| `FR-CMP-05` | P0 | **Batch & Folder Compression**: Support multi-file and recursive folder compression with option to mirror folder hierarchy. | Batch preserves relative subfolders when "Keep folder structure" is enabled. |
| `FR-CMP-06` | P1 | **Target File Size Mode**: User specifies a max KB/MB target (e.g., `200 KB` for marketplace/web forms); binary search finds highest quality under target. | Output file size is `<= target` within ≤5 encoding iterations, or reports minimum achievable size if unreachable without resizing. |

### Edge Cases & Error Handling
- **Already-optimized file becomes larger after re-encoding**: Display warning badge (`+X% larger`) and offer "Keep original if smaller" toggle (enabled by default for batch).
- **Alpha PNG compressed as JPEG**: Composites transparency onto white (or configured fill color) so no black artifacts appear.
- **Target File Size (`P1`) unattainable at current dimensions**: After 5 binary-search steps at minimum quality, notifies user that resizing is required to reach target KB.
- **Animated GIF input**: Warns user that only first frame is compressed (animated GIF/WebP encoding out of v1.0 scope).

### Dependencies
- **Frontend**: `routes/compress/+page.svelte`, `OptionsSidebar`, `BatchQueueList` ([04 Frontend](./04-frontend-svelte.md))
- **Backend**: `services/compress.rs` ([05 Backend](./05-backend-rust.md))

---

## 4. Convert Image Format (`FR-CNV` — `/convert`)

### Summary
Converts single images or entire directory trees cleanly between all supported raster formats, including multi-resolution `.ico` generation and safe alpha flattening.

### Core Functionality
- Converts any of the 8 supported input formats into PNG, JPEG, WebP, AVIF, BMP, TIFF, ICO, or GIF.
- Exposes per-format options (lossy quality, transparency fill color for non-alpha targets, multi-size `.ico` selection).
- Preserves sRGB color consistency and handles batch folder mirroring.

### Metadata
- **Route**: `/convert`
- **Category**: Convert
- **Inputs**: Any supported input format (single or batch/folder)
- **Outputs**: PNG, JPEG, WebP, AVIF, BMP, TIFF, ICO (multi-size), GIF
- **Batch Support**: **Yes** (multi-file & folder)

### User Flow
1. User drops files or a folder into `/convert`.
2. User selects target output format (`PNG`, `JPEG`, `WebP`, `AVIF`, `BMP`, `TIFF`, `ICO`, `GIF`).
3. User adjusts format-specific controls (e.g., transparency fill color for JPEG/BMP, or icon dimensions for `.ico`).
4. User toggles "Keep folder structure" (if folder batch) and clicks Convert.

### Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-CNV-01` | P0 | **Broad Format Matrix**: Convert any supported input format to PNG, JPEG, WebP, AVIF, BMP, TIFF, ICO, or GIF. | All valid input-to-output pairs succeed without color-space inversion (sRGB preserved; CMYK TIFF/JPEG handled gracefully). |
| `FR-CNV-02` | P0 | **Format-Specific Options**: Quality slider for JPEG/WebP/AVIF; transparency background fill color when converting alpha images (PNG/WebP) to non-alpha targets (JPEG/BMP); multi-resolution icon sizes (`16, 32, 48, 64, 128, 256px`) for `.ico`. | Generated `.ico` validates as a true multi-resolution Windows icon; transparent-to-JPEG conversion never produces random black artifacts. |
| `FR-CNV-03` | P0 | **Batch Conversion & Folder Structure**: Convert multiple files or entire directory trees with optional "Keep folder structure". | Source directory structure is mirrored accurately under target output directory when toggled on. |

### Edge Cases & Error Handling
- **Non-square image converted to `.ico`**: Scales proportionally and pads transparently onto square canvas before encoding each requested icon size.
- **CMYK JPEG / 16-bit TIFF input**: Converts to 8-bit sRGB cleanly before target encoding to avoid inverted colors.
- **Source and target format + folder identical with Overwrite off**: Suffix or `(1)` auto-rename prevents overwriting the source file.
- **Multi-page TIFF or animated GIF**: Extracts page/frame 0 and informs the user in the UI tooltip.

### Dependencies
- **Frontend**: `routes/convert/+page.svelte`, `OptionsSidebar`, `BatchQueueList` ([04 Frontend](./04-frontend-svelte.md))
- **Backend**: `services/convert.rs` ([05 Backend](./05-backend-rust.md))

---

## 5. Upscale Image (`FR-UP` — `/enhance`)

### Summary
Enhances and enlarges low-resolution single images by 2x or 4x locally using tiled Real-ESRGAN ONNX inference to keep memory bounded on 8 GB systems.

### Core Functionality
- Runs Real-ESRGAN super-resolution models locally (`realesr-general-x4v3` default, `RealESRGAN_x4plus` quality, `x4plus_anime` P1).
- Splits large inputs into overlapping tiles with seam-free blending to avoid OOM crashes.
- Guards against extreme output sizes and reports tile-by-tile progress with instant cancellation.

### Metadata
- **Route**: `/enhance`
- **Category**: AI
- **Inputs**: Single image (batch out of scope in v1.0 due to memory/time constraints)
- **Outputs**: 2x or 4x upscaled PNG, JPEG, or WebP
- **Batch Support**: **No** (single image only)

### User Flow
1. User drops a single image into `/enhance`.
2. User chooses scale factor (`2x` or `4x`) and model (`General Fast` vs. `High Quality` vs. `Anime/Illustration`).
3. App checks model availability and validates input dimensions against the size guard.
4. User clicks Upscale; backend emits per-tile progress (`Tile 4/16`).
5. User inspects zoomed before/after slider and exports.

### Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-UP-01` | P0 | **Local Super-Resolution Models**: Support Real-ESRGAN ONNX models: `realesr-general-x4v3` (small, default, Apache-2.0/BSD) and `RealESRGAN_x4plus` (quality, BSD-3-Clause). | Both models load via `ort` and output crisp 4x (or downsampled 2x) textures without checkerboard artifacts. |
| `FR-UP-02` | P1 | **Anime / Illustration Model**: Support `RealESRGAN_x4plus_anime_6B` for clean line-art and illustrations. | Selectable in tool options when installed via Model Manager. |
| `FR-UP-03` | P0 | **Tiled Inference with Overlap Blending**: Process images in overlapping tiles (e.g., 256×256 or 512×512 with 16–32px pad) to cap peak RAM/VRAM usage. | No visible seam lines between tiles; peak inference memory stays within budget on 8 GB RAM systems. |
| `FR-UP-04` | P0 | **Input Size Guard, Tile Progress & Cancel**: Enforce a configurable max input dimension guard (e.g., warn above 2048px, block or require confirmation above 4096px), emit per-tile progress (`Tile 4/16`), and support instant cancellation. | Cancelling mid-upscale stops before the next tile and frees buffers immediately. |

### Edge Cases & Error Handling
- **Input larger than 4096px**: Blocks accidental 16K output with a clear confirmation dialog showing estimated output dimensions and processing time.
- **Image has alpha transparency**: Separates RGB and alpha channels, upscales RGB via Real-ESRGAN and alpha cleanly (Lanczos3 or alpha pass), then recombines.
- **Batch drop attempted**: Displays polite notice that Upscale processes one image at a time and loads the first file.
- **GPU VRAM exhausted mid-tile**: Halves tile size (`512 → 256`) or falls back to CPU Execution Provider gracefully.

### Dependencies
- **Frontend**: `routes/enhance/+page.svelte`, `BeforeAfterSlider`, `ModelRequiredBanner` ([04 Frontend](./04-frontend-svelte.md))
- **Backend & AI**: `services/ort_runtime.rs` ([05 Backend](./05-backend-rust.md)), Real-ESRGAN tiling spec ([06 AI Models](./06-ai-models.md))

---

## 6. Erase / Remove Object (`FR-ER` — `/remove-object`)

### Summary
Interactive canvas tool allowing users to paint over unwanted objects, watermarks, or blemishes and remove them locally via AI inpainting (`MI-GAN` or `LaMa`) with multi-pass undo/redo.

### Core Functionality
- Interactive `konva` / `svelte-konva` canvas with brush, eraser, variable brush size, translucent mask overlay, zoom/pan, and undo/redo.
- Generates exact 1:1 source-resolution binary masks and executes local ONNX inpainting (`MI-GAN` default, `LaMa` quality).
- Supports iterative multi-pass cleanup where each pass updates the working canvas while preserving full history.

### Metadata
- **Route**: `/remove-object`
- **Category**: AI
- **Inputs**: Single image (batch out of scope)
- **Outputs**: Inpainted PNG, JPEG, or WebP at original image resolution
- **Batch Support**: **No** (single image only)

### User Flow
1. User drops a single image into `/remove-object`.
2. User paints over unwanted objects using the Konva brush (adjusting size with `[` / `]`, panning with `Space + Drag`, zooming with wheel).
3. User clicks Erase; backend runs MI-GAN/LaMa inpainting on the masked region.
4. Result replaces the active canvas for inspection; user can paint another pass or `Ctrl+Z` back to a previous pass.
5. User exports final image.

### Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-ER-01` | P0 | **Interactive Mask Editor (`konva` / `svelte-konva`)**: Canvas supporting brush stroke painting, eraser mode (to fix mask overdraw), adjustable brush size (`5px–200px`), translucent red/magenta mask overlay, mouse-wheel zoom & spacebar/drag pan, and stroke-level Undo/Redo stack (`Ctrl+Z` / `Ctrl+Y`). | Drawing stays responsive (≥60fps) on images up to 4K resolution; exported binary mask aligns 1:1 with source image coordinates. |
| `FR-ER-02` | P0 | **Local AI Inpainting Models**: Run **MI-GAN** (MIT license, ~30 MB, default/lightweight) and **LaMa** (Apache-2.0, ~200 MB, high-quality large-mask fill) via ONNX Runtime. | Masked region is filled coherently matching surrounding textures/colors without visible bounding-box seams. |
| `FR-ER-03` | P0 | **Multi-Pass Iterative Editing**: Result becomes the new active canvas image so the user can paint a second pass or revert to original / previous pass. | History stack tracks both brush strokes and completed inpaint passes. |
| `FR-ER-04` | P2 | **Click-to-Select Object Masking**: Optional integration of MobileSAM / SAM-lite ONNX so users can click an object once to auto-generate the erase mask before refining with brush. | Clicking an object highlights and generates its mask in < 1.5s. |

### Edge Cases & Error Handling
- **User clicks Erase with empty mask**: Button stays disabled or prompts "Paint over an area to erase first".
- **High-DPI Windows scaling (125%/150%/200%)**: Konva stage-to-image coordinate mapping normalizes `devicePixelRatio` so masks never shift or blur.
- **Very large mask (>50% of image)**: Warns user that MI-GAN performs best on small/medium objects and suggests switching to `LaMa` if installed.
- **User loads a new image with unsaved passes**: Prompts confirmation before discarding edit history.

### Dependencies
- **Frontend**: `routes/remove-object/+page.svelte`, `MaskEditor` (`konva` / `svelte-konva`) ([04 Frontend](./04-frontend-svelte.md))
- **Backend & AI**: `services/ort_runtime.rs` ([05 Backend](./05-backend-rust.md)), MI-GAN / LaMa pre/post-processing ([06 AI Models](./06-ai-models.md))

---

## 7. YouTube Thumbnail Generator (`FR-YT` — `/thumbnail`)

### Summary
Fetches a YouTube video and metadata from a URL, analyzes video scenes locally using heuristic scoring + a lightweight local Vision-Language Model (`llama.cpp`), suggests top frames and punchy headlines (`id`/`en`), and lets the creator compose and export a spec-compliant `1280×720` (`< 2 MB`) thumbnail.

### Core Functionality
- Validates YouTube URLs (standard, `youtu.be`, Shorts) and retrieves metadata + official thumbnails via `yt-dlp` sidecar.
- Downloads a low-resolution stream (`<= 720p`), extracts candidate frames with LGPL `ffmpeg`, and scores sharpness, exposure, and face framing (`YuNet` ONNX).
- Ranks contextual frames and generates 3–5 headline suggestions via a local GGUF VLM (`SmolVLM-500M` / `Moondream2` default, `Qwen2.5-VL-3B` optional), with heuristic-only fallback if no VLM is installed.
- Provides a Konva `1280×720` composer with templates, styled text overlays, optional subject background removal, and automatic temp video cleanup.

### Metadata
- **Route**: `/thumbnail`
- **Category**: Create
- **Inputs**: YouTube URL (`youtube.com/watch?v=...`, `youtu.be/...`, `youtube.com/shorts/...`)
- **Outputs**: Custom composed thumbnail (`1280×720` JPG or PNG, `< 2 MB`), or direct download of official YouTube thumbnails
- **Batch Support**: **No** (single URL per workflow)

### Processing Pipeline

```mermaid
flowchart TD
    A["1. Validate YouTube URL"] --> B["2. yt-dlp Sidecar: Fetch Metadata + Official Thumbs"]
    B --> C{"Quick Official Thumb Only?"}
    C -- Yes --> D["Preview & Download maxres / hq / mq"]
    C -- No --> E["Download Low-Res Stream (<=720p) to Temp"]
    E --> F["3. ffmpeg Sidecar (LGPL): Scene-Change + Interval Frame Extraction"]
    F --> G["4. Local Heuristic + Face Scoring (Sharpness, Exposure, YuNet/SCRFD)"]
    G --> H{"Local VLM Installed?"}
    H -- Yes --> I["5. llama.cpp VLM (SmolVLM-500M / Moondream2 / Qwen2.5-VL-3B): Rank Frames + Suggest 3-5 Headlines"]
    H -- No --> J["Fallback: Heuristic Rank + Title/Chapter Keywords"]
    I --> K["6. Konva Thumbnail Composer (1280x720): Layout, Text, Subject Cutout"]
    J --> K
    K --> L["Export JPG/PNG (<2 MB) + Auto-Delete Temp Video"]
```

### User Flow
1. User pastes a YouTube URL in `/thumbnail` and acknowledges the creator-use notice.
2. App fetches metadata + official thumbnails (user can download `maxres`/`hq`/`mq` immediately or click "Analyze Video for Thumbnail").
3. Backend downloads `<= 720p` temp stream, extracts ~20–40 frames via `ffmpeg`, scores sharpness/faces, and runs local VLM ranking + headline generation (or heuristic fallback).
4. User picks a ranked frame in the Konva `1280×720` composer, selects/edits a suggested headline, applies template styling or 1-click subject cutout (`FR-RB-01`), and exports `< 2 MB` JPG/PNG.
5. App deletes temporary video files automatically.

### Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-YT-01` | P0 | **URL Validation & Metadata Fetch**: Validate standard, short (`youtu.be`), and Shorts URLs. Fetch video title, description, chapters, duration, and official thumbnail URLs via `yt-dlp` sidecar. | Invalid/private/unavailable URLs surface clear localized error messages; user can immediately download official thumbnails (`maxresdefault`, `sddefault`, `hqdefault`, `mqdefault`) without downloading video. |
| `FR-YT-02` | P0 | **Local Stream Download & Frame Extraction**: Download a low-resolution stream (`<= 720p`, video-only or lightweight muxed) into app temp directory and extract candidate frames via `ffmpeg` sidecar (LGPL build) using scene-change detection + uniform interval sampling (e.g., 20–40 candidate frames). | Temp video file is automatically deleted when the session finishes, cancels, or closes; user sees download + extraction progress. |
| `FR-YT-03` | P0 | **Local Heuristic & Face Scoring**: Score extracted frames for sharpness (Laplacian variance), brightness/contrast balance (avoiding dark/faded transitions), and face presence/framing via a lightweight ONNX face detector (e.g., **YuNet** or **SCRFD**, MIT/Apache-2.0). | Blurry transition frames and black screens are filtered out; top 8–12 frames are surfaced quickly. |
| `FR-YT-04` | P0 | **Local VLM Context Analysis & Headline Suggestions**: Run a lightweight local Vision-Language Model via `llama.cpp` (GGUF)—default **SmolVLM-500M** or **Moondream2**, optional quality **Qwen2.5-VL-3B**—passing top candidate frames + video title/description to (a) rank the most contextually relevant frames and (b) generate 3–5 short, high-CTR thumbnail headline suggestions matching the video's language (`id` or `en`). | Generates contextual ranking and headline suggestions completely offline; graceful fallback to heuristic-only ranking if no VLM is downloaded. |
| `FR-YT-05` | P1 | **Local Transcript Context (`whisper.cpp`)**: For videos with sparse titles/descriptions, optionally transcribe audio locally using `whisper.cpp` (`tiny`/`base` GGUF/GGML) to enrich VLM context. | Improves headline relevance for talking-head or vlog videos lacking chapters/descriptions. |
| `FR-YT-06` | P0 | **Thumbnail Composer & Spec-Compliant Export**: Konva-based 1280×720 canvas with template layouts, editable headline text (font, size, fill, stroke/outline, drop shadow, background pill), color/contrast tweaks, optional 1-click subject background removal (reusing `FR-RB-01` to place text behind subject), and export guaranteed `< 2 MB` in JPG/PNG. | Exported file is strictly `1280×720` and `< 2 MB`; file size is shown before export. |
| `FR-YT-07` | P2 | **Stickers, Arrows & Badges**: Built-in vector overlays (arrows, circles, reaction badges) in the composer. | Users can add, resize, rotate, and recolor overlays on the Konva canvas. |
| `FR-YT-08` | P0 | **Legal Disclaimer, Hygiene & Sidecar Updates**: Display a clear notice that downloading YouTube videos may conflict with YouTube Terms of Service and that the tool is intended for creators' own videos / permitted content. Auto-delete temp video files after session and provide a "Update yt-dlp" button in Settings. | No downloaded video stream persists in temp folder after closing or completing a thumbnail session. |

### Legal & Risk Note
Downloading streams from YouTube may conflict with YouTube Terms of Service unless permitted by the content owner or applicable law. The UI must display a concise disclaimer stating that this feature is intended for creators working on their own videos or authorized content, never store downloaded streams permanently, and provide a 1-click `yt-dlp` sidecar update mechanism in Settings.

### Edge Cases & Error Handling
- **Private, age-restricted, geo-blocked, or deleted URL**: `yt-dlp` stderr is parsed into localized error codes (`ERR_YT_UNAVAILABLE`, `ERR_YT_PRIVATE`).
- **Offline when pasting URL**: Immediate pre-check reports `ERR_NETWORK_OFFLINE` (official download/analysis requires network; local composer editing still works if frame already extracted).
- **Very long video (>2 hours)**: Caps download/sampling to key chapters or first/middle/end segments (or warns user) so temp storage and extraction stay fast.
- **VLM not installed**: Skips step 5 seamlessly, ranks frames via sharpness + face score, and derives headline ideas from video title/chapters with a non-blocking tip to install SmolVLM.
- **PNG export exceeds 2 MB**: Automatically warns user or offers 1-click optimized JPG (`quality 90–95`) to stay strictly under YouTube's 2 MB limit.

### Dependencies
- **Frontend**: `routes/thumbnail/+page.svelte`, `ThumbnailComposer` ([04 Frontend](./04-frontend-svelte.md))
- **Backend & AI**: `services/sidecar_yt.rs`, `services/vlm_runtime.rs` ([05 Backend](./05-backend-rust.md)), YuNet & SmolVLM/Qwen2.5-VL prompts ([06 AI Models](./06-ai-models.md))

---

## 8. Settings & Model Manager (`FR-SET` — `/settings`)

### Summary
Central configuration hub for downloading, verifying, and managing local AI models, selecting hardware execution providers (DirectML/CPU), switching themes (`Light`/`Dark`/`System`), switching languages (`id`/`en`), and configuring output/cache preferences.

### Core Functionality
- Manages the full lifecycle of local `.onnx` and `.gguf` models (download with resume, SHA-256 verification, delete, set active default).
- Detects CPU/GPU capabilities and configures ONNX Runtime Execution Provider (`Auto`, `DirectML`, `CPU`).
- Persists theme (`Light`/`Dark`/`System`), language (`id`/`en`), default output folder, naming suffixes, and max concurrent jobs.
- Provides cache/temp cleanup, `yt-dlp` sidecar updates, and third-party license disclosures.

### Metadata
- **Route**: `/settings`
- **Category**: System
- **Inputs**: User preferences, model downloads, optional local model imports (`P1`)
- **Outputs**: Persisted `settings.json` in `app_config_dir`, verified models in model storage directory
- **Batch Support**: N/A (supports concurrent/queued model downloads)

### User Flow
1. User navigates to `/settings` from Navbar (or via "Download Model" deep link from any AI tool).
2. User browses tabs (`Models`, `Appearance`, `Language`, `General`, `About`).
3. In `Models`, user downloads/deletes models or switches Execution Provider; changes save immediately to Rust config store.

### Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-SET-01` | P0 | **AI Model Manager**: List all supported models grouped by feature showing name, description, disk size, license, status (`Not Installed`, `Downloading (XX%)`, `Installed`, `Update Available`), and whether it is the active default for that feature. | User can download (with pause/resume & cancel), verify **SHA-256** checksum automatically upon completion, delete to reclaim disk space, and set active default per feature. |
| `FR-SET-02` | P1 | **Import Local Model File**: Allow offline/air-gapped users to import a compatible `.onnx` or `.gguf` file from disk into the Model Manager directory. | Validates file extension/header and registers model under the chosen feature slot. |
| `FR-SET-03` | P0 | **Storage & Hardware Execution Settings**: Show total model disk usage, custom model storage folder selector, detected CPU/GPU info, and Execution Provider selector (`Auto`, `DirectML (GPU)`, `CPU Only`). | Changing storage folder moves or re-indexes models safely; switching to `CPU Only` bypasses GPU driver issues on the next inference job. |
| `FR-SET-04` | P0 | **Theme Switcher**: Switch between `Light`, `Dark`, and `System` (OS preference) themes, persisted across restarts. | Theme applies instantaneously without page reload across all pages and Konva canvas chrome. |
| `FR-SET-05` | P0 | **Language Switcher (`id` / `en`)**: Switch UI language between Bahasa Indonesia (`id`) and English (`en`) via Paraglide i18n. Default on first launch matches OS locale (if `id`, else `en`), persisted across restarts. | Replacing `es` with `id` in `project.inlang/settings.json`; 100% of UI labels, errors, and dialogs translate without reload. |
| `FR-SET-06` | P0 | **General App Preferences**: Configure default output directory, default filename suffix pattern, max concurrent jobs (1–4), Clear Temp/Cache button, `yt-dlp` sidecar updater, and About/Version + Third-Party Licenses viewer. | Settings persist via JSON config in Tauri `app_config_dir`. |
| `FR-SET-07` | P1 | **App Auto-Updater**: Check for application updates from Settings using `tauri-plugin-updater`. | Displays release notes and downloads/installs signed updates cleanly. |

### Edge Cases & Error Handling
- **SHA-256 checksum mismatch after download**: Deletes corrupted partial/downloaded file immediately, marks failed (`ERR_MODEL_CHECKSUM`), and offers Retry.
- **Insufficient disk space before model download**: Checks available space on target drive before starting download and warns if free space `< 1.2x model_size`.
- **Deleting a model while a job is using it**: Prevents deletion with clear warning ("Model is currently in use by an active job").
- **Moving model folder across drives**: Copies and verifies files before removing old directory; preserves config atomically.

### Dependencies
- **Frontend**: `routes/settings/+page.svelte`, `ModelCard`, `ThemeSwitcher`, `LanguageSwitcher` ([04 Frontend](./04-frontend-svelte.md))
- **Backend & AI**: `services/model_manager.rs`, `services/config_store.rs` ([05 Backend](./05-backend-rust.md)), Model Manifest Schema ([06 AI Models](./06-ai-models.md))

---

## Tasks

- Feature implementation tasks across `M0`–`M5`: [ROADMAP.md](./ROADMAP.md) (see `M1` Compress/Convert, `M2` Remove BG & Model Manager, `M3` Upscale & Erase, `M4` YouTube Thumbnail).

[← Back to index](./README.md)
