# Product Overview, Personas & KPIs

| Field | Value |
| :--- | :--- |
| **Module** | `product-overview` |
| **Version** | 0.2 |
| **Status** | Draft |
| **Owner Role** | Product Lead |
| **Last Updated** | 2026-12-18 |

**Purpose & Audience**: Establishes why Museum Image Generator exists, what is already built in the repository, v1.0 boundaries (goals vs. non-goals), target personas, user stories, and measurable launch KPIs. Intended for Product Management, Engineering Leads, Design, and Stakeholders.

**Related documents**: [README Index](./README.md) · [Core Workspace](./features/core-workspace.md) · [Remove BG](./features/remove-bg.md) · [Compress](./features/compress.md) · [Convert](./features/convert.md) · [Upscale](./features/upscale.md) · [Erase Object](./features/erase-object.md) · [YouTube Thumbnail](./features/youtube-thumbnail.md) · [Settings](./features/settings.md) · [ROADMAP](./ROADMAP.md) · [Risks & Dependencies](./risks-dependencies.md)

---

## 1. Problem Statement

Content creators, e-commerce sellers, designers, and everyday desktop users routinely perform repetitive image tasks: removing backgrounds, shrinking file sizes for web upload, converting formats, upscaling low-resolution assets, erasing unwanted objects, and designing YouTube thumbnails.

Today, users face fragmented trade-offs:
- **Online web tools** require uploading private, client, or unreleased product photos to third-party servers, enforce file-size caps, stamp watermarks, or lock features behind recurring subscriptions.
- **Heavy desktop suites** (e.g., Photoshop) are expensive, slow to open, and overkill for quick single-purpose edits or batch compression/conversion.
- **Existing local AI wrappers** often ship multi-gigabyte installers, require manual Python/Conda setups, or silently call cloud APIs.

**Museum Image Generator** solves this by providing a fast, lightweight, **100% local/offline** desktop application built with **Tauri 2** (Rust) and **Svelte 5** (SvelteKit). All image operations and AI inference run on-device—zero cloud AI APIs, zero subscriptions, and full bilingual support in Bahasa Indonesia (`id`) and English (`en`).

---

## 2. Current Repository Baseline

The project is underway in `museum-image-generator` with the following verified codebase baseline:
- **Frontend (`src/`)**: Svelte 5 + SvelteKit (`@sveltejs/adapter-static`), TypeScript, Tailwind CSS v4, `shadcn-svelte` / `bits-ui`, `@lucide/svelte`, `konva` + `svelte-konva`, and `@inlang/paraglide-js`.
- **Home Tool Catalog (`src/lib/components/home/tool-catalog.ts`)**: Defines six primary tool routes: `/compress`, `/remove-bg`, `/convert`, `/thumbnail`, `/enhance`, and `/remove-object` (categories: `Semua`, `Edit`, `Konversi`, `Buat`, `AI`), plus `/settings`.
- **i18n Config Gap (`project.inlang/settings.json`)**: Currently configured with locales `["en", "es"]`; must be updated to `["en", "id"]` for v1.0.
- **Backend (`src-tauri/`)**: Tauri 2 with `image` (`0.25.10`), `tauri-plugin-dialog`, `tauri-plugin-fs`, `tauri-plugin-opener`, `reqwest` (`0.13.5`), and `keyring` (`4.2.0`), organized into `src-tauri/src/{commands,services,model}`.
  - *Cleanup Decision*: Because v1.0 uses zero cloud AI API keys, `keyring` will be removed from `Cargo.toml`. `reqwest` remains strictly for downloading AI models in the Model Manager and fetching YouTube assets/updates.

---

## 3. Goals & Non-Goals

### Goals (v1.0)
- **100% Local & Private Processing**: All image edits and AI inference execute locally on the user's device; user files never leave the machine. Network is used only for downloading AI models (`/settings`) and fetching YouTube streams/metadata (`/thumbnail`).
- **Lightweight Installer**: Base installer under **40 MB**; AI weights download on demand via Model Manager.
- **Fast & Responsive UX**: Native Rust codecs and hardware-accelerated ONNX Runtime (DirectML on Windows, CPU fallback) run in background queues so the UI never freezes.
- **Batch Productivity**: Multi-file and folder batch processing for Compress, Convert, and Remove Background.
- **Bilingual Experience**: Full UI parity in Bahasa Indonesia (`id`) and English (`en`), with Light/Dark/System themes.
- **Windows-First Stability**: Signed Windows 10/11 (x64) release in 13 weeks, with macOS & Linux planned for v1.1.

### Non-Goals (Out of Scope for v1.0)
- **Cloud AI Providers**: No OpenAI, Gemini, Replicate, fal.ai, or external inference APIs.
- **Standalone Text-to-Image Studio**: General-purpose prompt-to-image generation is deferred to `v2.0` *(v1.0 `/thumbnail` uses VLM-directed Rust/Konva compositing by default; an optional `P1` local `FLUX.2-klein-4B` Apache-2.0 generative mode scoped strictly to `/thumbnail` within `<= 6 GB` VRAM may be enabled via downloadable `stable-diffusion.cpp` pack)*.
- **Full Layer-Based Photo Editor**: No PSD layer trees, curves, or Photoshop replacement workflows.
- **General Video Editing**: No timeline editing or rendering outside YouTube thumbnail frame extraction/analysis.
- **User Accounts & Cloud Sync**: No login, profiles, or cloud storage sync.
- **Mobile / Web Hosting**: Desktop only.

---

## 4. Target Users & Personas

| Persona | Profile | Primary Needs | Key Features Used |
| :--- | :--- | :--- | :--- |
| **1. Content Creator / YouTuber** *(Primary)* | Indonesian or global solo creator producing 2–5 videos/week on a mid-range Windows laptop. | Needs high-CTR 1280×720 thumbnails quickly without uploading unreleased videos or paying SaaS fees. | YouTube Thumbnail (`/thumbnail`), Remove BG (`/remove-bg`), Upscale (`/enhance`) |
| **2. E-Commerce Seller (UMKM / Marketplace)** *(Primary)* | Online store owner selling on Shopee, Tokopedia, TikTok Shop, or Etsy. | Needs clean backgrounds on dozens of product photos and bulk compression under marketplace size limits. | Batch Remove BG (`/remove-bg`), Batch Compress (`/compress`), Convert (`/convert`) |
| **3. General / Office User** | Admin staff, student, or marketer handling mixed image formats. | Needs quick offline format conversion (WebP/AVIF/TIFF → PNG/JPG, multi-size `.ico`), EXIF removal, and compression. | Convert (`/convert`), Compress (`/compress`), Settings (`/settings`) |
| **4. Visual / UI Designer** | Freelance designer cleaning stock photos or upscaling low-res client assets. | Needs fast object removal and 2x/4x upscaling without launching heavy creative suites. | Erase Object (`/remove-object`), Upscale (`/enhance`), Remove BG (`/remove-bg`) |

---

## 5. User Stories

### Core & Workspace
- **US-01**: As a user, I want to drag and drop images or folders into the app so that I can start editing without navigating deep file dialogs.
- **US-02**: As a user, I want to inspect a before/after split slider before saving so that I can verify quality and edge accuracy.
- **US-03**: As a user, I want non-destructive output naming (e.g., `_nobg`, `_compressed`) and overwrite protection so that I never accidentally destroy original photos.

### Remove Background
- **US-04**: As an e-commerce seller, I want to remove backgrounds from 20 product images in one batch and export transparent PNGs or white-background JPGs so that my catalog looks uniform.
- **US-05**: As a designer, I want edge refinement and optional manual brush mask cleanup so that hair and fine edges look natural.

### Compress & Convert
- **US-06**: As an office user, I want to see the exact file size reduction (e.g., `4.2 MB → 380 KB, -91%`) before and after compression so that I know the file meets upload limits.
- **US-07**: As a developer or designer, I want to batch-convert images between PNG, JPEG, WebP, AVIF, BMP, TIFF, GIF, and multi-size ICO while optionally preserving folder structure.

### Upscale & Erase Object
- **US-08**: As a designer, I want to upscale a blurry 512px asset by 2x or 4x locally so that it stays sharp in presentations without uploading client assets.
- **US-09**: As a photographer/creator, I want to paint over an unwanted object and erase it cleanly with AI inpainting, with undo/redo and multiple passes if needed.

### YouTube Thumbnail Generator
- **US-10**: As a YouTuber, I want to paste a YouTube link, optionally add my face photo and custom instructions, and pick how many thumbnails to generate so the app scans the video and context locally, harmonizes my face, renders multiple ready-to-save thumbnails, and lets me save or re-edit (`16:9` / `9:16`, AI edit, video title) under 2 MB.
- **US-11**: As a creator, I want a fast option to download the video's existing official thumbnails (`maxresdefault`, `hqdefault`, `mqdefault`) without waiting for video analysis.

### Settings & AI Model Management
- **US-12**: As a user on a modest laptop, I want to choose between lightweight and high-quality local AI models, download/delete them with progress tracking, and switch between GPU (DirectML) and CPU execution.
- **US-13**: As an Indonesian user, I want to switch the interface between Bahasa Indonesia and English and choose Light, Dark, or System theme.

---

## 6. Success Metrics & KPIs

| Metric | Target (v1.0) | Measurement Method |
| :--- | :--- | :--- |
| **Remove BG Speed (1024px)** | `< 3.0s` (CPU), `< 1.0s` (DirectML GPU) | Automated benchmark suite on mid-range Windows laptop (4-core CPU, 8–16 GB RAM). |
| **Compress / Convert Speed (4K JPG/PNG)** | `< 1.5s` single image; `< 20s` for 20-image batch | Rust benchmark harness (`cargo bench` / integration timing). |
| **Upscale 2x Speed (512px → 1024px)** | `< 5.0s` (CPU `realesr-general-x4v3`), `< 1.5s` (GPU) | Automated benchmark suite. |
| **Inpaint Speed (1024px, MI-GAN)** | `< 2.5s` (CPU), `< 0.8s` (GPU) | Automated benchmark suite. |
| **YouTube Thumbnail End-to-End** | `< 45s` for a 10-min video (download 720p + extract + VLM rank) | End-to-end QA test run on standard broadband. |
| **Stability / Crash-Free Rate** | `>= 99%` crash-free beta sessions | Beta tester logs & QA smoke suite (zero unhandled Rust panics). |
| **Installer Size** | `< 40 MB` (base app) | CI artifact size check on Windows `.msi` / `.exe`. |
| **Beta Task Completion & CSAT** | `>= 90%` unassisted completion across all 6 tools; `>= 4.2 / 5` satisfaction | Structured beta test with 10–15 target users (Indonesian creators & sellers). |

---

## Tasks

- Milestone alignment & full delivery schedule: [ROADMAP.md](./ROADMAP.md) (specifically `M0` scope confirmation and `M5` beta validation tasks `M5-QA-01`..`M5-QA-04`).

[← Back to index](./README.md)
