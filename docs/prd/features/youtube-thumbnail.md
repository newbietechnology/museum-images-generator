# Feature: YouTube Thumbnail Generator (`FR-YT` — `/thumbnail`)

| Field | Value |
| :--- | :--- |
| **Domain** | `features/` · [PRD Index](../README.md) |
| **Requirement Scope** | `FR-YT-01` – `FR-YT-09` |
| **Route** | `/thumbnail` |
| **Category** | Create |
| **Batch Support** | **No** (single YouTube URL per workflow; generates `1`–`10` thumbnail variants per run) |

**Related docs**: [Canvas & Konva Specs](../ui/canvas-konva-specs.md) · [Screen Specs](../ui/screen-specs.md) · [Paper MCP Workflow](../ui/paper-mcp-workflow.md) · [Sidecars, Storage & Security](../backend/sidecars-storage-security.md) · [Inference Pipelines](../model/inference-pipelines.md) · [Model Catalog](../model/catalog-and-licensing.md) · [Hardware & Budgets](../model/hardware-and-budgets.md) · [ROADMAP](../ROADMAP.md)

---

## Summary
Downloads a YouTube video (`<= 720p`) into an isolated, auto-cleaned temp session, scans candidate frames and extracts video metadata/description/captions locally, optionally integrates and harmonizes a user-uploaded face photo, applies custom user instructions to render `1`–`10` thumbnail concepts within a **<= 6 GB GPU VRAM** sequential budget (OSI-permissive Hugging Face models only), and lets creators save or re-edit any result (`16:9` or `9:16`, `< 2 MB`) in the Thumbnail Editor.

## Core Functionality
- **6-Screen Paper-Aligned Flow** (`Generate Thumbnail`): `process 1` (URL Input + ToS notice + secondary official-thumbnail quick-download) → `process 2` (Optional Custom Face Upload) → `process 3` (Custom Instructions + Output Count `1`–`10`) → `process 4` (Analyzing Your Video) → `result` (Rendered Results Grid: Save / Edit) → `Edit` (Thumbnail Editor: `Edit With AI` with region-masked generative editing, `16:9`/`9:16` Aspect Ratio + 6 YouTube-standard Composer Templates, `Brush`/`Select Area`/`Eraser`/`Hand` canvas tools + adjacent `Delete Object`/`Remove BG` quick actions, animated AI loading cursor, Konva canvas, `Save File`, `Generate Video Title`).
- **Local Video Download, Frame Scan & Context Extraction**: Controlled video-only `yt-dlp` download (`<= 720p`) inside `$APPCACHE/yt_sessions/<uuid>/` with RAII `Drop` cleanup, paired with a separate best-effort single-language captions fetch (`--skip-download --write-subs --write-auto-subs --sub-langs <lang>`, non-fatal on YouTube `HTTP 429` or missing tracks), followed by LGPL `ffmpeg` scene-change + interval frame extraction and local sharpness/exposure/`YuNet` face scoring.
- **User Face Integration & Harmonization**: Optional user face image (`JPEG`/`PNG`/`WebP`) processed locally through `BiRefNet-lite` cutout → `RealPLKSR`/`realesr-general-x4v3` upscaling → deterministic Rust **CIELAB/Reinhard color transfer, lighting/exposure matching, directional rim-light & feathered blending**.
- **Two-Tier Local Rendering Architecture (`<= 6 GB` GPU VRAM)**:
  - **Default v1.0 (`<= 4.5 GB` VRAM peak, zero new runtime)**: Sequential `llama.cpp` VLM (`SmolVLM-500M` default light, `SmolVLM2-2.2B` / `Qwen3-VL-2B` recommended balanced, optional `Qwen3-VL-4B` `<= 5.8 GB` quality — all **Apache-2.0**) outputs `N` structured **Thumbnail Blueprints** (frame selection, crop, color grade, harmonized face placement, typography/template, `id`/`en` headlines); Rust + Konva renders all `N` variants deterministically with crisp text.
  - **Optional `P1` Advanced Generative Mode (`<= 6 GB` VRAM)**: Local `black-forest-labs/FLUX.2-klein-4B` (GGUF `Q4_K_M`, **Apache-2.0**, multi-reference generation/editing) via downloadable `stable-diffusion.cpp` runtime pack with pruned `Qwen3-4B` GGUF text encoder, VAE tiling, and layer offloading.

## Inputs & Outputs
- **Inputs**:
  - YouTube URL (`youtube.com/watch?v=...`, `youtu.be/...`, `youtube.com/shorts/...`)
  - Optional custom face photo (`JPEG`, `PNG`, `WebP`)
  - Custom instructions (style, mood, hook/text direction, composition) + output count (`1`–`10`, default `5`)
- **Outputs**:
  - `1`–`10` rendered thumbnail variants (`1280×720` `16:9` default; `720×1280` `9:16` Shorts supported in `Edit`), JPG/PNG strictly `< 2 MB` saved atomically via `save_images` (`AutoRename`)
  - Optional AI-generated YouTube video titles (`Generate Video Title` in `Edit`) and direct download of official YouTube thumbnails (`maxres`/`sd`/`hq`/`mq` in `process 1`)

## Processing Pipeline

```mermaid
flowchart TD
    S1["1. process 1: Validate YouTube URL + ToS Notice"] --> Q{"Quick Official Thumb Only?"}
    Q -- Yes --> D["Preview & Atomic Download (maxres / hq / mq)"]
    Q -- No --> S2["2. process 2: Optional Custom Face Photo (JPEG/PNG/WebP)"]
    S2 --> S3["3. process 3: Custom Instructions + Output Count (1..10)"]
    S3 --> S4["4. process 4: Analyzing Your Video (Cancelable Job)"]
    S4 --> DL["yt-dlp Sidecar: Download <=720p Video + Metadata/Description/Captions to UUID Temp"]
    DL --> FF["LGPL ffmpeg Sidecar: Scene-Change + Interval Frame Scan"]
    FF --> HEUR["ort ONNX: Sharpness/Exposure + YuNet Face Scoring (<0.1 GB VRAM)"]
    HEUR --> VLM{"Local VLM Installed?"}
    VLM -- Yes --> PLAN["llama.cpp VLM (SmolVLM / SmolVLM2-2.2B / Qwen3-VL-2B|4B): Rank Frames + N Blueprints + Headlines, Then Unload"]
    VLM -- No --> FALLBACK["Fallback: Heuristic Top-N Frames + Title/Chapter Headlines"]
    PLAN --> FACE{"User Face Uploaded?"}
    FALLBACK --> FACE
    FACE -- Yes --> HARM["ort ONNX (BiRefNet-lite Cutout + RealPLKSR Upscale) -> Rust CIELAB Color/Exposure Match & Blend"]
    FACE -- No --> REND["Render N Thumbnails (Default: Rust/Konva Composer; Optional P1: FLUX.2-klein-4B GGUF via stable-diffusion.cpp)"]
    HARM --> REND
    REND --> RES["5. result: Rendered Grid (N Cards -> Save file / Edit)"]
    RES -- Save file --> SAVE["Atomic save_images (<2 MB, AutoRename) + Cleanup"]
    RES -- Edit --> ED["6. Edit: Thumbnail Editor (Edit With AI, 16:9 / 9:16, Brush/Eraser + Delete Object/Remove BG, Konva Layers, Generate Video Title, Save File)"]
    ED --> SAVE
```

## User Flow (Matching Paper `"Generate Thumbnail"` Frame Order)
1. **`process 1` — YouTube URL Input**: User pastes a public/unlisted YouTube URL, sees the creator-use ToS notice, and either clicks **Continue** (or uses the secondary **Official Thumbnails** quick-download panel for `maxres`/`hq`/`mq`).
2. **`process 2` — Add Custom Face (Optional)**: User optionally drags/drops or browses a face photo (`JPEG`, `PNG`, `WebP`) to appear in generated thumbnails, then clicks **Continue** (or skips directly) / **Back**.
3. **`process 3` — Custom Instructions & Output Count**: User optionally enters custom thumbnail requirements (style, mood, headline angle, composition) in **Description** and selects **How many Thumbnails?** (`1`–`10`, default `5`), then clicks **Generate Thumbnail** (or **Back**).
4. **`process 4` — Analyzing Your Video**: Non-blocking progress view (`%` circular gauge + live stage label + **Cancel** / `Esc`) while the backend downloads the `<= 720p` video, scans frames, extracts description/captions, runs local VLM analysis, harmonizes the optional face photo, and renders all `N` thumbnails.
5. **`result` — Rendered Results List**: Displays all `N` generated thumbnails in a responsive grid (`"{N} Thumbnails created!"`), each showing a `16:9` preview, generated concept title, **`Save file`** (atomic `save_images` / `AutoRename`, `< 2 MB`), and **`Edit`** (plus optional header **Save All** / **Start Over**).
6. **`Edit` — Thumbnail Editor (Re-Edit)**: Opens the selected thumbnail in the Konva editor with a sidebar/toolbar containing **`Edit With AI`** prompt + **`Generate AI`** refinement action (forwarding active Brush/Select Area masks to local `FLUX.2-klein-4B` feathered region compositing when installed, or surfacing an actionable Settings notice while preserving the selection when absent), **`Aspect Ratio`** toggle (**`16:9`** `1280×720` / **`9:16`** `720×1280`) + 6 YouTube-standard **Composer Templates** (clearing the bottom-right YouTube timestamp corner), a **Selection Tools** toggle group (**`Brush`** `B` freehand mask, **`Select Area`** `M` rectangular marquee mask, **`Eraser`** `E` mask refinement, and **`Hand`** `H` / `Space` pan tool locking mask drawing) directly beside a **Selection Actions** group (**`Delete Object`** via `JobKind::Inpaint` and **`Remove BG`** via `JobKind::RemoveBg`), an animated AI loading cursor (`cursor-wait` + pointer-tracking spinner while keeping Cancel/`Esc` responsive), layer controls (headline typography, color/contrast, face scale/position/harmonization), and bottom **`Save File`** (`< 2 MB`) + **`Generate Video Title`** actions. Temporary session videos are deleted automatically on completion, cancel, or close.

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-YT-01` | P0 | **URL Validation, Metadata/Captions & Quick Official Thumbnails (`process 1`)**: Validate standard, `youtu.be`, and Shorts URLs. Fetch title, description, chapters, duration, captions/subtitles (`--write-subs`/`--write-auto-subs`), and official thumbnail URLs via `yt-dlp`. | Invalid/private/unavailable URLs show localized errors; secondary quick-download saves official thumbnails (`maxres`/`sd`/`hq`/`mq`) without downloading the video. |
| `FR-YT-02` | P0 | **Controlled Local Video Download & Frame Scanning (`process 4`)**: Download a `<= 720p` stream into `$APPCACHE/yt_sessions/<uuid>/` and extract candidate frames via LGPL `ffmpeg` (scene-change + interval sampling, e.g., 20–40 frames; adaptive sampling cap for videos `> 2h`). | Live download & scan progress emitted via `job://progress`; RAII `Drop` guard + startup sweep guarantee zero leftover temp videos on finish, cancel, error, or crash. |
| `FR-YT-03` | P0 | **Local Heuristic & Face Scoring**: Score scanned frames for sharpness (Laplacian variance), brightness/contrast balance, and face presence/framing via `YuNet` ONNX (`MIT`). | Blurry/dark transition frames are filtered out; top 8–12 clean candidates advance to VLM/rendering. |
| `FR-YT-04` | P0 | **Local VLM Analysis, Custom Instructions & Multi-Output Concepts (`process 3`–`4`)**: Run an OSI-permissive GGUF VLM via `llama.cpp` (`SmolVLM-500M` default light, `SmolVLM2-2.2B` / `Qwen3-VL-2B` recommended balanced, optional `Qwen3-VL-4B` quality — all `Apache-2.0`, strictly `<= 6 GB` VRAM) over candidate frames + title/description/captions + user's **Custom Instructions** to produce `N` (`1`–`10`) Thumbnail Blueprints and `id`/`en` headlines; unload VLM context immediately afterward. | Respects custom instructions and requested count `N` (`1`–`10`) 100% offline; graceful deterministic fallback (heuristic frames + title/chapter keywords) if no VLM is installed. |
| `FR-YT-05` | P1 | **Optional Generative Mode (`FLUX.2-klein-4B`)** *(Whisper audio transcription removed)*: Optional Advanced Generative Mode using curated `unsloth/FLUX.2-klein-4B-GGUF` (`flux-2-klein-4b-Q4_K_M.gguf`, `Apache-2.0`) plus SHA-256-verified companions `Qwen/Qwen3-4B-GGUF` (`Qwen3-4B-Q4_K_M.gguf`, `Apache-2.0`) and `Comfy-Org/flux2-klein-4B` (`flux2-vae.safetensors`, `Apache-2.0`) via curated `leejet/stable-diffusion.cpp` (`master-1352-400a530`, `MIT`, `sd-cli.exe` with `--sampling-method euler`, `--vae-tiling`, `--offload-to-cpu`, `--mmap`, `<= 6 GB` VRAM). `sd_runtime` automatically falls back from a failing GPU pack (`ROCm`/`CUDA`) to an installed `Vulkan` pack before falling back to `CPU`, and Windows AMD auto-ranking prefers `Vulkan` over `ROCm` unless `rocblas.dll`/`hipblas.dll` is present. Local `whisper.cpp` audio transcription (`yt_transcript`) has been removed; video context uses YouTube title, description, chapters, and captions only. | Stays strictly optional, SHA-256 verified across primary + companion files, OSI-permissive, and within `<= 6 GB` peak VRAM via sequential unload; core v1.0 works without it installed. |
| `FR-YT-06` | P0 | **User Face Upload & Local Harmonization (`process 2` & `process 4`)**: Accept optional user face image (`JPEG`/`PNG`/`WebP`) and locally integrate it into generated thumbnails: `BiRefNet-lite` cutout (`MIT`) → `RealPLKSR`/`realesr-general-x4v3` quality upscale (`MIT`/`BSD-3-Clause`) → deterministic Rust CIELAB/Reinhard color grading, exposure/lighting match, directional rim-light & feathered blending. | Harmonized face integrates without harsh halo edges, color cast mismatch, or resolution mismatch; skipping Step 2 produces standard frame-based thumbnails. |
| `FR-YT-07` | P0 | **Rendered Results List & Re-Edit Thumbnail Editor (`result` & `Edit`)**: Display all `N` generated thumbnails in `result` with per-card **`Save file`** (atomic `save_images`/`AutoRename`, `< 2 MB`) and **`Edit`**. In `Edit`, provide Konva `ThumbnailComposer` with **`Edit With AI`** (`Generate AI` refinement with 1:1 logical mask forwarding + feathered `FLUX.2-klein-4B` region compositing when both `yt_generative` + installed compatible `stable_diffusion` runtime are ready, or VLM headline/style update + actionable install/fallback notice with `Delete Object`, `Remove BG`, and `Open Model Settings` → `/settings#models` when absent), **`Aspect Ratio`** toggle (`16:9` `1280×720` / `9:16` `720×1280`) and 6 YouTube-standard **Composer Templates** (bottom-right timestamp safe zone), **Selection Tools** (`Select` `V` 1-by-1 layer selection for `headline`/`face`/`subject` via `Konva.Transformer` + `Remove Selected`/`Delete`, `Brush` `B`, `Select Area` `M`, `Eraser` `E`, `Hand` `H` following `MaskEditor` invariants: 1:1 logical export, Konva `opacity: 1` + CSS overlay, no Stage teardown on resize, no mask visibility eye toggle) directly beside **Selection Actions** (`Delete Object` invoking existing `JobKind::Inpaint` and `Remove BG` invoking existing `JobKind::RemoveBg` via frontend `enqueue_job` with zero cross-feature Rust imports), animated AI loading cursor during active operations, editable headline/face layers, **`Save File`**, and **`Generate Video Title`**. | Exported file is strictly `1280×720` (`16:9`) or `720×1280` (`9:16`) and `< 2 MB` (with JPG auto-optimization if PNG exceeds `2 MB`); `Edit With AI`, `Delete Object`, and `Remove BG` update the active canvas non-destructively with Undo/Redo, show an animated loading cursor without freezing Cancel/`Esc`, and surface backend `error_message` details on job failure; `Select` (`V`) targets objects 1-by-1 without painting a mask; brushed/marquee `Edit With AI` prompts composite generated pixels inside the selection when `FLUX.2-klein-4B` + `stable-diffusion.cpp` are installed or surface a clear actionable notice (with `Open Model Settings`, `Delete Object`, `Remove BG`) while preserving selection when absent; `Delete Object` is disabled when mask coverage is `0`; missing `lama-onnx`/`migan` or `birefnet-lite` disables the affected action with an install prompt without breaking core `Edit`. |
| `FR-YT-08` | P0 | **Legal Disclaimer, Hygiene & Sidecar Updates**: Show creator-use ToS disclaimer on `process 1`, auto-delete all temp videos post-session, and provide 1-click `update_ytdlp` in Settings. | Zero downloaded streams remain in `$APPCACHE/yt_sessions/` after session end/cancel/close. |
| `FR-YT-09` | P2 | **Stickers, Arrows & Badges**: Optional vector overlays (arrows, circles, reaction badges) inside `Edit`. | Users can add, resize, rotate, and recolor overlays on the Konva canvas. |

## Legal & Risk Note
Downloading streams from YouTube may conflict with YouTube Terms of Service unless permitted by the content owner or applicable law. `process 1` must display a clear creator-use disclaimer, never persist downloaded streams beyond the active session, use strictly **LGPL** `ffmpeg` (no `--enable-gpl`), and enforce OSI-permissive Hugging Face models (`MIT`, `Apache-2.0`, `BSD-3-Clause` — excluding non-commercial `ZHKKKe/Harmonizer` and research-restricted `Qwen2.5-VL-3B-Instruct`).

## Edge Cases & Error Handling
- **Private, age-restricted, geo-blocked, or deleted URL**: `yt-dlp` stderr maps to localized error codes (`ERR_YT_UNAVAILABLE`, `ERR_YT_PRIVATE`).
- **Offline when pasting URL**: Immediate pre-check reports `ERR_NETWORK_OFFLINE`; once frames/captions are cached in the active session, all VLM, face harmonization, `result` browsing, and `Edit` steps work 100% offline.
- **Missing or rate-limited captions / sparse description**: Captions are fetched in a separate best-effort, single-language `yt-dlp --skip-download` call (short `20s` timeout) decoupled from the video stream; any `HTTP 429` rate-limit or subtitle error logs a warning and proceeds cleanly with title + description + chapters.
- **Very long video (`> 2h`)**: Caps download/frame sampling to chapter anchors or bounded segments so disk and extraction stay predictable.
- **VLM or optional ONNX/diffusion model not installed / runtime fallback**: VLM-absent falls back seamlessly to heuristic sharpness/face ranking + title keywords (`tools_thumbnail_vlm_fallback_hint`); `BiRefNet-lite` missing prompts download on `process 2` or uses feathered oval/crop fallback (and any non-cancellation ONNX cutout runtime error degrades cleanly to the feathered oval fallback); `JobKind::YtAnalyze` passes single-item `inputs: [normalizedUrl]` with optional `face_path` in `options.face_path` to honor the non-batch queue guard; in `Edit`, `Delete Object` is disabled at `0` mask coverage and missing `lama-onnx`/`migan` (for `Delete Object`) or `birefnet-lite` (for `Remove BG`) disables the affected Selection Action with a clear install prompt without breaking core `Edit` (text, crop, aspect ratio, save); `P1` generative mode requires BOTH an installed `yt_generative` model (`FLUX.2-klein-4B` + companions) and an installed compatible `stable_diffusion` runtime pack (`stable-diffusion.cpp`); if the active GPU pack fails (e.g., `ROCm` `STATUS_DLL_NOT_FOUND`), `sd_runtime` automatically retries on installed `Vulkan` before `CPU` and surfaces the real pack ID/exit code via `JobProgressEvent.error_message` if all packs fail.
- **PNG export exceeds `2 MB`**: Warns user and offers 1-click bounded quality-search JPEG export (`95 → 70`) guaranteed `< 2 MB`.

## Dependencies
- **Frontend**: `src/routes/thumbnail/+page.svelte` (thin stepper/state orchestrator) + `src/lib/components/thumbnail/` (`ThumbnailStepper`, `StepUrlInput`, `StepCustomFace`, `StepInstructions`, `StepAnalyzing`, `ThumbnailResultGrid`, `ThumbnailComposer`, reusing `MaskEditor`/`MaskEditorToolbar` invariants and dispatching `JobKind::Inpaint` / `JobKind::RemoveBg` via `enqueue_job`) ([Canvas & Konva Specs](../ui/canvas-konva-specs.md), [Components Inventory](../frontend/components-inventory.md))
- **Backend & AI**: Standalone leaf slice `features/thumbnail/{mod,dto,service}.rs` (zero cross-feature Rust imports into `features/erase_object/` or `features/remove_bg/`) orchestrating shared `services/{sidecar_yt,ort_runtime,vlm_runtime,image_ops,file_ops}.rs` (plus optional `P1` `services/sd_runtime.rs` for `stable-diffusion.cpp`) ([Sidecars, Storage & Security](../backend/sidecars-storage-security.md), [Inference Pipelines](../model/inference-pipelines.md))

[← Back to PRD Index](../README.md)
