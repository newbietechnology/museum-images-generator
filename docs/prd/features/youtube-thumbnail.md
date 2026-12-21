# Feature: YouTube Thumbnail Generator (`FR-YT` — `/thumbnail`)

| Field | Value |
| :--- | :--- |
| **Domain** | `features/` · [PRD Index](../README.md) |
| **Requirement Scope** | `FR-YT-01` – `FR-YT-08` |
| **Route** | `/thumbnail` |
| **Category** | Create |
| **Batch Support** | **No** (single URL per workflow) |

**Related docs**: [Canvas & Konva Specs](../ui/canvas-konva-specs.md) · [Sidecars, Storage & Security](../backend/sidecars-storage-security.md) · [Inference Pipelines](../model/inference-pipelines.md) · [Model Catalog](../model/catalog-and-licensing.md) · [ROADMAP](../ROADMAP.md)

---

## Summary
Fetches a YouTube video and metadata from a URL, analyzes video scenes locally using heuristic scoring + a lightweight local Vision-Language Model (`llama.cpp`), suggests top frames and punchy headlines (`id`/`en`), and lets the creator compose and export a spec-compliant `1280×720` (`< 2 MB`) thumbnail.

## Core Functionality
- Validates YouTube URLs (standard, `youtu.be`, Shorts) and retrieves metadata + official thumbnails via `yt-dlp` sidecar.
- Downloads a low-resolution stream (`<= 720p`), extracts candidate frames with LGPL `ffmpeg`, and scores sharpness, exposure, and face framing (`YuNet` ONNX).
- Ranks contextual frames and generates 3–5 headline suggestions via a local GGUF VLM (`SmolVLM-500M` / `Moondream2` default, `Qwen2.5-VL-3B` optional), with heuristic-only fallback if no VLM is installed.
- Provides a Konva `1280×720` composer with templates, styled text overlays, optional subject background removal, and automatic temp video cleanup.

## Inputs & Outputs
- **Inputs**: YouTube URL (`youtube.com/watch?v=...`, `youtu.be/...`, `youtube.com/shorts/...`)
- **Outputs**: Custom composed thumbnail (`1280×720` JPG or PNG, `< 2 MB`), or direct download of official YouTube thumbnails

## Processing Pipeline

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

## User Flow
1. User pastes a YouTube URL in `/thumbnail` and acknowledges the creator-use notice.
2. App fetches metadata + official thumbnails (user can download `maxres`/`hq`/`mq` immediately or click "Analyze Video for Thumbnail").
3. Backend downloads `<= 720p` temp stream, extracts ~20–40 frames via `ffmpeg`, scores sharpness/faces, and runs local VLM ranking + headline generation (or heuristic fallback).
4. User picks a ranked frame in the Konva `1280×720` composer, selects/edits a suggested headline, applies template styling or 1-click subject cutout (`FR-RB-01`), and exports `< 2 MB` JPG/PNG.
5. App deletes temporary video files automatically.

## Functional Requirements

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

## Legal & Risk Note
Downloading streams from YouTube may conflict with YouTube Terms of Service unless permitted by the content owner or applicable law. The UI must display a concise disclaimer stating that this feature is intended for creators working on their own videos or authorized content, never store downloaded streams permanently, and provide a 1-click `yt-dlp` sidecar update mechanism in Settings.

## Edge Cases & Error Handling
- **Private, age-restricted, geo-blocked, or deleted URL**: `yt-dlp` stderr is parsed into localized error codes (`ERR_YT_UNAVAILABLE`, `ERR_YT_PRIVATE`).
- **Offline when pasting URL**: Immediate pre-check reports `ERR_NETWORK_OFFLINE` (official download/analysis requires network; local composer editing still works if frame already extracted).
- **Very long video (>2 hours)**: Caps download/sampling to key chapters or first/middle/end segments (or warns user) so temp storage and extraction stay fast.
- **VLM not installed**: Skips step 5 seamlessly, ranks frames via sharpness + face score, and derives headline ideas from video title/chapters with a non-blocking tip to install SmolVLM.
- **PNG export exceeds 2 MB**: Automatically warns user or offers 1-click optimized JPG (`quality 90–95`) to stay strictly under YouTube's 2 MB limit.

## Dependencies
- **Frontend**: `routes/thumbnail/+page.svelte`, `ThumbnailComposer` ([Canvas & Konva Specs](../ui/canvas-konva-specs.md))
- **Backend & AI**: `features/thumbnail/` (`dto.rs`, `service.rs`) orchestrating `services/sidecar_yt.rs`, `services/ort_runtime.rs`, and `services/vlm_runtime.rs` ([Sidecars, Storage & Security](../backend/sidecars-storage-security.md)), YuNet & SmolVLM/Qwen2.5-VL prompts ([Inference Pipelines](../model/inference-pipelines.md))

[← Back to PRD Index](../README.md)
