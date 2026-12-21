# Project Architecture Plan — Museum Image Generator

| Field | Value |
| :--- | :--- |
| **Project** | Museum Image Generator (`museum-image-generator`) |
| **Stack** | Tauri 2 (Rust) + SvelteKit / Svelte 5 (TypeScript) + Tailwind CSS v4 + Konva + ONNX Runtime (`ort`) + `llama.cpp` |
| **Version** | 1.0 (Aligned with Modular PRD & Paper UI Prototype) |
| **Date** | 2026-12-17 |

**Related documents**: [PRD Index](./prd/README.md) · [UI Layouts](./prd/ui/navigation-and-layouts.md) · [Paper MCP Workflow](./prd/ui/paper-mcp-workflow.md) · [Frontend Architecture](./prd/frontend/architecture-and-folders.md) · [Backend Architecture](./prd/backend/architecture-and-modules.md) · [Backend IPC](./prd/backend/ipc-commands-and-events.md) · [AI Model Catalog](./prd/model/catalog-and-licensing.md) · [ROADMAP](./prd/ROADMAP.md)

---

## 1. High-Level System Architecture

Museum Image Generator uses a **strict separation of concerns** between the **Presentation Layer (Svelte 5 SPA Webview)** and the **Native Core Layer (Rust / Tauri 2)**.

- The **Frontend** handles routing, Paper-aligned multi-step UI flows (`Upload → Process → Loading → Result`), Konva canvas interactions, theming, font scaling, and localization (`id`/`en`). It performs **zero heavy pixel manipulation or AI inference**.
- The **Backend (Rust)** owns all file I/O, image decoding/encoding, batch job scheduling, ONNX/GGUF local AI inference, managed sidecars (`yt-dlp`, LGPL `ffmpeg`), model downloads/SHA-256 verification, and persistent settings.

```mermaid
flowchart TD
    subgraph FE["Frontend — Svelte 5 + SvelteKit SPA (src/)"]
        ROUTES["Pages & Multi-Step Flows (Home, 6 Tools, Settings, Maintenance)"]
        UI["Shared UI & Konva Editors (ToolLayout, Dropzone, MaskEditor, ThumbnailComposer)"]
        STORES["Svelte 5 Runes Stores (settings, jobs, models, workspace)"]
        IPC_FE["Typed IPC Client & Event Listeners (src/lib/ipc/)"]
        ROUTES --> UI
        ROUTES --> STORES
        STORES <--> IPC_FE
    end

    subgraph BRIDGE["Tauri 2 IPC Bridge"]
        CMD["invoke() Commands"]
        EVT["Event Bus (job://progress, model://download-progress)"]
        ASSET["Asset Protocol (convertFileSrc for fast local previews)"]
    end

    subgraph BE["Backend — Rust Core (src-tauri/src/)"]
        CMDS["commands/ — Thin IPC Controllers & Validation"]
        QUEUE["services/job_queue.rs — Tokio Semaphore + Rayon + CancellationToken"]
        IMG["features/{compress,convert} — Native Codecs"]
        ORT["services/ort_runtime.rs — ONNX Runtime (DirectML -> CPU)"]
        VLM["services/vlm_runtime.rs — llama.cpp Local GGUF VLM"]
        SIDE["services/sidecar_yt.rs — yt-dlp & LGPL ffmpeg Sidecars"]
        MOD["services/model_manager.rs — Manifest, Download, SHA-256"]
        CFG["services/config_store.rs — settings.json Persistence"]

        CMDS --> QUEUE
        CMDS --> MOD
        CMDS --> CFG
        QUEUE --> IMG
        QUEUE --> ORT
        QUEUE --> VLM
        QUEUE --> SIDE
    end

    subgraph OS["Local Machine Storage"]
        APP_CFG["$APPCONFIG/settings.json"]
        APP_MOD["$APPDATA/models/ (.onnx & .gguf)"]
        APP_TMP["$APPCACHE/ (downscaled previews & auto-cleaned yt_sessions)"]
        USER_FS["User Selected Input / Output Folders"]
    end

    IPC_FE --> CMD
    EVT --> IPC_FE
    UI -.-> ASSET
    CMD --> CMDS
    QUEUE --> EVT
    MOD --> EVT

    IMG --> USER_FS
    IMG --> APP_TMP
    ORT --> APP_MOD
    VLM --> APP_MOD
    SIDE --> APP_TMP
    MOD --> APP_MOD
    CFG --> APP_CFG
```

---

## 2. Complete Repository Folder Tree

Legend: **`[Existing]`** already in repo · **`[Update]`** exists but needs modification/cleanup · **`[Planned]`** to be created.

```text
museum-images-generator/
├── .github/
│   └── workflows/
│       ├── ci.yml                      [Existing] PR lint, check, i18n, clippy, tests
│       ├── build.yml                   [Planned]  Windows build artifact & <40MB size gate
│       └── release.yml                 [Planned]  Tagged release & Authenticode signing
├── docs/
│   ├── ARCHITECTURE.md                 [Existing] This architecture plan
│   ├── PRD.md                          [Existing] Stub pointing to docs/prd/
│   └── prd/                            [Existing] Modular PRD (29 atomic specs across 6 domains + README)
├── languages/
│   ├── en/                             [Update]   Add common.json, tools.json, errors.json
│   └── id/                             [Update]   Add common.json, tools.json, errors.json
├── project.inlang/
│   └── settings.json                   [Update]   Change locales ["en","es"] -> ["en","id"]
├── static/
│   └── img/
│       ├── bg/                         [Existing] Decorative blobs/stars (Periwinkle, Star, UTube)
│       └── icon/card/                  [Existing] 6 tool card SVG illustrations
├── src/                                [Existing] Frontend SvelteKit SPA root
│   ├── app.css                         [Update]   Tailwind 4 tokens, dark theme & font-size scale
│   ├── app.html                        [Existing] HTML shell
│   ├── routes/
│   │   ├── +layout.svelte              [Update]   Global theme/font sync, Navbar, job event init
│   │   ├── +layout.ts                  [Existing] SPA mode (ssr = false)
│   │   ├── +page.svelte                [Existing] Home tool catalog (/)
│   │   ├── compress/+page.svelte       [Planned]  Compress Image workflow
│   │   ├── remove-bg/+page.svelte      [Planned]  Remove Background workflow
│   │   ├── convert/+page.svelte        [Planned]  Convert Format workflow
│   │   ├── enhance/+page.svelte        [Planned]  Upscale / Enhance Image workflow
│   │   ├── remove-object/+page.svelte  [Planned]  Erase Object (Konva + Inpaint) workflow
│   │   ├── thumbnail/+page.svelte      [Planned]  YouTube Thumbnail 6-step wizard + Editor
│   │   ├── settings/+page.svelte       [Update]   3-tab Settings (General, Model, About)
│   │   └── maintenance/+page.svelte    [Planned]  "Under Development" fallback page (from Paper)
│   └── lib/
│       ├── components/
│       │   ├── ui/                     [Existing] shadcn-svelte / bits-ui atomic primitives
│       │   ├── layout/                 [Planned]  AppShell, LayoutBackground, ToolDecorations
│       │   ├── home/                   [Existing] HomeHero, HomeToolCatalog, ToolCard, Tabs, Pagination
│       │   ├── workspace/              [Planned]  Shared 4-step tool components (Upload, Process, Loading, Result)
│       │   ├── editor/                 [Planned]  Konva MaskEditor (Erase tool & Remove-BG brush)
│       │   ├── thumbnail/              [Planned]  YouTube 4-step wizard, ResultGrid, ThumbnailComposer
│       │   ├── settings/               [Planned]  GeneralTab, ModelTab (Performance + ModelManager), AboutTab
│       │   ├── <route-name>/           [Pattern]  Focused, reusable route UI blocks split from src/routes/<route-name>/+page.svelte
│       │   ├── Navbar.svelte           [Update]   Hamburger drawer menu + quick navigation
│       │   └── card/                   [Update]   Empty folder — remove or consolidate into ui/card
│       ├── ipc/                        [Update]   Typed invoke() wrappers & event listeners
│       ├── stores/                     [Update]   Svelte 5 Runes stores (.svelte.ts)
│       ├── hooks/                      [Update]   Reusable route UI hooks/composables (*.svelte.ts Runes; never inline in src/routes/)
│       ├── types/                      [Planned]  Mandatory centralized TS types & DTOs matching Rust models
│       ├── utils/                      [Planned]  Pure stateless helpers reused by 2+ files (<domain>.ts; no index.ts)
│       ├── utils.ts                    [Existing] shadcn-svelte cn() & element-type shim only (keep intact)
│       └── paraglide/                  [Existing] Auto-generated i18n runtime (read-only)
│   └── tests/                          [Existing] Dedicated Vitest tests, setup.ts & Tauri IPC mocks (mirrors src/)
└── src-tauri/                          [Existing] Tauri 2 Rust backend root
    ├── Cargo.toml                      [Update]   Remove keyring; add ort, codecs, shell, sha2, etc.
    ├── tauri.conf.json                 [Update]   Set strict CSP, assetProtocol, externalBin sidecars
    ├── capabilities/
    │   └── default.json                [Update]   Least-privilege fs scopes + sidecar shell permissions
    ├── binaries/                       [Planned]  Target-tripled sidecars (yt-dlp, LGPL ffmpeg)
    ├── icons/                          [Existing] App icons (.ico, .icns, .png)
    ├── tests/                          [Existing] Dedicated Rust unit/integration tests & golden-image fixtures/
    ├── benches/                        [Planned]  Criterion speed benchmarks
    └── src/
        ├── main.rs                     [Existing] Desktop entry point
        ├── lib.rs                      [Update]   Register plugins, managed state, & commands
        ├── commands/                   [Update]   Thin Tauri command handlers
        ├── features/                   [Planned]  Tool-specific vertical slices (compress, convert, remove_bg, upscale, erase_object, thumbnail; each owns dto.rs + service.rs)
        ├── services/                   [Update]   Shared platform/infra services (job_queue, file_ops, ort/vlm runtimes, model/runtime managers, config_store, logger)
        ├── model/                      [Update]   Shared core platform DTOs only (job, settings, image, catalog, runtime, provider, support, AppError)
        └── utils/                      [Existing] Pure stateless Rust helpers reused by 2+ files
```

---

## 3. Folder-by-Folder Function Explanation

### 3.1 Root & Configuration Folders

| Folder | Function & Responsibility |
| :--- | :--- |
| `.github/workflows/` | Houses GitHub Actions CI/CD pipelines: `ci.yml` (PR quality gates for ESLint, `svelte-check`, Paraglide i18n checks, `cargo fmt`, `clippy`, and unit tests), `build.yml` (Windows installer build & `< 40 MB` size assertion), and `release.yml` (signed release publishing). |
| `docs/` & `docs/prd/` | Holds project documentation: this architecture plan (`ARCHITECTURE.md`) and the modular PRD (`29` atomic specs across `features/`, `ui/`, `frontend/`, `backend/`, `model/`, `testing/` + `README.md`). Acts as the single source of truth for PM, Design, Frontend, Backend, AI, and QA. |
| `languages/` | Source JSON translation dictionaries organized by locale (`en/`, `id/`). Split by namespace (`home.json`, `settings.json`, `common.json`, `tools.json`, `errors.json`) so multiple developers can add copy without merge conflicts. |
| `project.inlang/` | Configuration for Paraglide/Inlang i18n compilation (`settings.json`). Maps `languages/{locale}/*.json` into type-safe JS functions inside `src/lib/paraglide/`. *(Must replace `es` with `id`.)* |
| `static/` | Unprocessed static assets served verbatim by Vite/Tauri: decorative background SVGs (`static/img/bg/`) and the 6 tool card icons (`static/img/icon/card/`). |

---

### 3.2 Frontend Folders (`src/`)

| Folder | Function & Responsibility |
| :--- | :--- |
| `src/routes/` | SvelteKit file-based routing (SPA mode via `+layout.ts`). Each folder maps to a top-level desktop view: `/` (Home catalog), `/compress`, `/remove-bg`, `/convert`, `/enhance`, `/remove-object`, `/thumbnail`, `/settings`, and `/maintenance` (for upcoming tools shown in Paper's pagination). Follow **component-blocking**: keep `+page.svelte` files thin rather than holding large monolithic blocks—split distinct or growing UI sections into focused, reusable `.svelte` components under `src/lib/components/<route-name>/<ComponentName>.svelte` (e.g., `home/`, `settings/`), extract reusable UI hooks into `src/lib/hooks/*.svelte.ts`, and delegate state/calls to `stores/` and `ipc/`. |
| `src/lib/components/ui/` | Low-level, domain-agnostic UI primitives installed via `shadcn-svelte` / `bits-ui` (`button`, `card`, `select`, `tabs`, `sheet`, `separator`, `pagination`, plus future `slider`, `dialog`, `progress`). Never put business logic or Tauri IPC calls here. |
| `src/lib/components/layout/` | Global structural and decorative chrome shared across screens (e.g., `LayoutBackground.svelte` for the pastel blobs/stars seen across Home, Upload, Loading, Result, and Maintenance screens, plus navigation drawer/shell wrappers). |
| `src/lib/components/home/` | Home catalog domain components: `HomeHero`, `HomeDecorations`, `HomeToolCatalog`, `ToolCategoryTabs`, `ToolCard`, `ToolPagination`, and `tool-catalog.ts` (central metadata registry for routes, colors, categories, and icons). |
| `src/lib/components/workspace/` | Reusable building blocks implementing the **Paper 4-step tool workflow** shared by Compress, Remove BG, Convert, Upscale, and Erase: <br>• `ToolUploadStep.svelte` (Step 1 dropzone + browse)<br>• `ToolProcessLayout.svelte` (Step 2 split viewport + `21rem` `--workspace-sidebar-w` right sidebar)<br>• `BeforeAfterSlider.svelte` (zoomable split compare with optional checkerboard & resolution badges)<br>• `BatchThumbnailGrid.svelte` (4-column paginated thumbnail queue from the Paper sidebar)<br>• `ToolLoadingStep.svelte` (Step 3 full-screen circular progress ring + cancel)<br>• `ToolResultStep.svelte` (Step 4 *"Tugas ini telah Berhasil"* save/reveal/reset view)<br>• `ModelRequiredBanner.svelte` (inline prompt when an ONNX/GGUF model is missing). |
| `src/lib/components/editor/` | Specialized `konva` / `svelte-konva` interactive canvas editors: `MaskEditor.svelte` (brush/eraser strokes, circular cursor ring, `[`/`]` brush sizing, `Space+Drag` pan, `Ctrl+Z/Y` undo/redo, 1:1 source-resolution mask export, and the `Hapus | Generate` mode toggle). Reused by `/remove-object` and `/remove-bg` (`P1` manual mask refine). |
| `src/lib/components/thumbnail/` | Dedicated components for the 6-screen YouTube Thumbnail experience: `ThumbnailStepper.svelte` (linear 1–4 stepper), `StepUrlInput.svelte`, `StepCustomFace.svelte` (optional face photo upload), `StepInstructions.svelte` (count slider + prompt), `StepAnalyzing.svelte`, `ThumbnailResultGrid.svelte` (cards with `Save file` / `Edit`), and `ThumbnailComposer.svelte` (Konva `16:9` / `9:16` editor + `Generate Video Title` + `< 2 MB` export). |
| `src/lib/components/settings/` | Components for `/settings` matching the 3-tab Paper design: `SettingsGeneralTab.svelte` (Language, Light/Dark/Auto Appearance, Font Size), `SettingsModelTab.svelte` (Performance tiers `Eco Mode` / `Balanced` / `Ultra High` + local Model Manager cards + hardware EP selector), and `SettingsAboutTab.svelte` (version, engine stack, Check for Update, GitHub/Support links). |
| `src/lib/ipc/` | **Single gateway to Rust**. Wraps `@tauri-apps/api/core` (`invoke`) and `@tauri-apps/api/event` (`listen`) into strongly typed TypeScript functions (`client.ts`, `jobs.ts`, `models.ts`, `settings.ts`, `thumbnail.ts`, `events.ts`). Automatically parses Rust `AppError` codes into UI-friendly error objects. UI components should never call `invoke()` directly. |
| `src/lib/stores/` | Reactive global state built with **Svelte 5 Runes** (`*.svelte.ts`):<br>• `settings.svelte.ts` — synced with Rust `settings.json` (theme, locale, font size, performance tier, output defaults).<br>• `jobs.svelte.ts` — live job map driven by `job://progress` events.<br>• `models.svelte.ts` — installed model registry & download progress (`model://download-progress`).<br>• `workspace.svelte.ts` — transient active tool step (`upload | process | loading | result`) and batch selection state. |
| `src/lib/hooks/` | **Mandatory home** for reusable reactive UI hooks/composables used within routes (using `*.svelte.ts` for Svelte 5 Runes, e.g., `useShortcuts.svelte.ts`, `useDropzone.svelte.ts`, `useSystemTheme.svelte.ts`). Never write reusable hook/composable logic inline inside `src/routes/`. |
| `src/lib/types/` | **Mandatory sole home** for shared TypeScript interfaces, enums, domain types, and IPC DTOs (`ipc.ts`, `models.ts`, `settings.ts`, `editor.ts`, `thumbnail.ts`) mirroring Rust `serde` structs in `src-tauri/src/model/` and `src-tauri/src/features/*/dto.rs`. Never duplicate shared types inline across `.svelte`, `stores/`, or `ipc/` files. |
| `src/lib/utils.ts` | Compatibility shim for `shadcn-svelte` (`cn()` + `WithoutChild*`/`WithElementRef` helper types) so `"$lib/utils.js"` imports in `ui/` never break. Do not place project domain helpers here. |
| `src/lib/utils/` | Pure, stateless helper modules (`<domain>.ts`, e.g., `format.ts`, `mask.ts`, `validation.ts`) extracted whenever logic is reused by **2 or more files**. Import by explicit path (`$lib/utils/format`) and **never** add `utils/index.ts` (prevents shadowing against `src/lib/utils.ts`). Zero IPC calls, Svelte stores, or DOM side effects. |
| `src/lib/paraglide/` | Auto-generated output from Paraglide compiler. Imported as `m.some_key()` in `.svelte` files. **Never edit manually.** |
| `src/tests/` | **Dedicated frontend test root** (Vitest + `@testing-library/svelte` + `jsdom`). Houses `setup.ts`, `tauri-mocks.ts`, and all `*.test.ts` / `*.spec.ts` files mirroring `src/` paths (including `src/tests/lib/utils/` and `src/tests/lib/hooks/`). Never co-locate tests in `src/lib/` or `src/routes/`. |

---

### 3.3 Backend Folders (`src-tauri/`)

| Folder | Function & Responsibility |
| :--- | :--- |
| `src-tauri/capabilities/` | Tauri 2 security permission manifests (`default.json`). Defines least-privilege `fs` scopes (`$APPDATA`, `$APPCACHE`, `$APPCONFIG`, and dialog-selected user paths), `dialog`, `opener`, and `shell` execute permissions restricted strictly to `yt-dlp` and `ffmpeg` sidecars. |
| `src-tauri/binaries/` | Stores target-tripled sidecar executables bundled via `bundle.externalBin` (`yt-dlp-x86_64-pc-windows-msvc.exe` and LGPL-compiled `ffmpeg-x86_64-pc-windows-msvc.exe` without GPL codecs). |
| `src-tauri/src/commands/` | **Thin IPC controller layer**. Every file exposes `#[tauri::command]` functions that validate inputs, grab managed `tauri::State`, delegate work to `features/` (tool workflows) or `services/` (shared platform infra), and return `Result<T, AppError>`:<br>• `jobs.rs` (`enqueue_job`, `cancel_job`, `list_jobs`)<br>• `image_ops.rs` (`get_image_info`, `create_preview`)<br>• `ai_ops.rs` (`get_hardware_info`, `check_model_ready`)<br>• `thumbnail.rs` (`yt_fetch_metadata`, `yt_download_official_thumbnail`, `update_ytdlp`)<br>• `models.rs` (`list_models`, `download_model`, `cancel_model_download`, `delete_model`, `set_default_model`, `import_model`)<br>• `settings.rs` (`get_settings`, `update_settings`, `clear_cache`). |
| `src-tauri/src/features/` | **Tool-specific vertical slices** (pure Rust, unit-testable independently of Tauri window state). Each tool owns its own subfolder containing pure `serde` `dto.rs` (zero I/O) and domain engine `service.rs` (plus focused sub-modules such as `codecs.rs` or `target_size.rs` as needed):<br>• `compress/` — Dedicated high-efficiency encoders (`mozjpeg`, `oxipng`, `webp`, `ravif`), EXIF stripping, max-dimension scaling, and target-KB binary search.<br>• `convert/` — 8×8 format matrix, CMYK/16-bit sRGB normalization, alpha background fill, and multi-size `.ico` builder.<br>• `remove_bg/` — `BiRefNet-lite`/`IS-Net` segmentation workflow, edge feathering, and background compositing (delegates inference to `services/ort_runtime.rs`).<br>• `upscale/` — Tiled `Real-ESRGAN` super-resolution workflow, overlap blending, and size guards (delegates inference to `services/ort_runtime.rs`).<br>• `erase_object/` — `MI-GAN`/`LaMa` mask inpainting workflow and feathered compositing (delegates inference to `services/ort_runtime.rs`).<br>• `thumbnail/` — YouTube metadata/frame extraction, heuristic/`YuNet` scoring, and VLM headline ranking orchestration (delegates to `services/sidecar_yt.rs`, `services/ort_runtime.rs`, and `services/vlm_runtime.rs`). |
| `src-tauri/src/services/` | **Shared cross-cutting platform & infrastructure services ONLY** (no tool-specific pipelines or tool DTOs):<br>• `job_queue.rs` — Tokio `Semaphore` + Rayon blocking worker pool + `CancellationToken` registry emitting `job://progress`.<br>• `image_ops.rs` — Shared image inspection (`get_image_info`) and downscaled preview cache.<br>• `ort_runtime.rs` — ONNX Runtime (`ort`) session cache, **DirectML GPU → CPU fallback**, and idle session unloading.<br>• `vlm_runtime.rs` — Local `llama.cpp` GGUF Vision-Language Model runtime (`SmolVLM-500M` / `Moondream2` / optional `Qwen2.5-VL-3B`).<br>• `sidecar_yt.rs` — Spawns and monitors `yt-dlp` & LGPL `ffmpeg`, manages isolated UUID session temp folders, and enforces automatic temp video deletion.<br>• `model_manager.rs` — Reads `manifest.json`, performs resumable `reqwest` streaming downloads with `model://download-progress`, verifies SHA-256 (`sha2`), and handles storage folder migration.<br>• `runtime_manager.rs` — Manages verified third-party runtime extension packs (`CPU`, `ROCm`, `Vulkan`, `CUDA`) and GPU/SIMD capability probes.<br>• `config_store.rs` — Atomic read/write of `settings.json` in `$APPCONFIG`.<br>• `file_ops.rs` — Output path resolution, filename suffix templates (`{name}_nobg`), overwrite conflict protection (`Auto-rename (1)`), and recursive folder traversal.<br>• `logger.rs` & `support.rs` — Unified rotating file logging and user-initiated support ticket transport. |
| `src-tauri/src/model/` | **Shared core platform models ONLY** (`serde::Serialize`/`Deserialize`; never put tool-specific DTOs here — keep those in `features/<tool>/dto.rs`):<br>• `job.rs` — `JobKind`, `JobPayload`, `JobStatus`, `JobProgressEvent`, `JobHandle`.<br>• `settings.rs` — `AppSettings` (theme, locale, font size, performance tier `Eco/Balanced/UltraHigh`, execution provider, output config).<br>• `image.rs` — `ImageInfo` metadata & preview path contract.<br>• `catalog.rs` — `ModelManifest`, `ModelEntry`, `ModelStatus`.<br>• `runtime.rs` — `RuntimePackInfo`, `RuntimeChannel`, `RuntimeProgressEvent`.<br>• `provider.rs` — `ExecutionProvider` (`Auto`, `DirectML`, `Cpu`) and `HardwareInfo` structs.<br>• `support.rs` — Support ticket & diagnostic payload structs.<br>• `error.rs` — Typed `AppError` enum (`thiserror`) mapping every failure to a stable `error_code` for frontend i18n lookup. |
| `src-tauri/src/utils/` | Pure, stateless Rust helper functions reused by **2 or more files** (e.g., filename/path sanitization, hashing, byte/string formatting, pure math) with zero business state, IPC coupling, or panics. Domain orchestration and stateful I/O stay in `services/`. |
| `src-tauri/tests/` | **Dedicated Rust test root** for all unit and integration tests — including tests for `src-tauri/src/utils/` helpers (importing `museum_image_generator_lib`; zero inline `#[cfg(test)]` blocks in `src-tauri/src/`) — plus `fixtures/` containing canonical golden sample images (`RGB`, `Alpha PNG`, `CMYK`, `GIF`, `WebP`, `AVIF`, `BMP`, `TIFF`, `ICO`) for format round-trip and codec regression testing. |
| `src-tauri/benches/` | `criterion` micro-benchmarks measuring Remove BG, Upscale, Inpaint, and Compression latency against the PRD KPIs. |

---

### 3.4 Runtime AppData Layout (User's Local Machine)

At runtime, the app organizes persistent and temporary data cleanly inside standard OS directories (via Tauri `path()` API):

```text
%APPDATA%/com.museum-image-generator/
├── settings.json                       # Persisted user preferences (ConfigStore)
└── models/                             # User-configurable model storage folder
    ├── manifest.json                   # Synced model catalog & SHA-256 hashes
    ├── remove_bg/birefnet-lite.onnx
    ├── upscale/realesr-general-x4v3.onnx
    ├── inpaint/migan.onnx
    └── vlm/smolvlm-500m-q4.gguf

%LOCALAPPDATA%/com.museum-image-generator/cache/
├── previews/                           # Downscaled UI preview images (cleared via Clear Cache)
└── yt_sessions/<session-uuid>/         # Temp <=720p stream & extracted frames (auto-deleted on close/finish)
```

---

## 4. End-to-End Runtime Workflow (Aligned with Paper Prototype)

### Standard 4-Step Tool Execution Flow

```mermaid
sequenceDiagram
    actor User
    participant Page as "Svelte Tool Page (/remove-bg, /compress, ...)"
    participant IPC as "src/lib/ipc/ & stores/jobs"
    participant Cmd as "Rust commands/ & JobQueue"
    participant Svc as "Rust Service (Image / ORT / VLM)"

    User->>Page: Step 1 (Upload): Drop files or click Browse
    Page->>IPC: getImageInfo(paths)
    IPC->>Cmd: invoke("get_image_info")
    Cmd-->>Page: Dimensions, size, preview_path (convertFileSrc)
    Page->>Page: Transition to Step 2 (Process Workspace + Batch Grid)

    User->>Page: Adjust options (2x/4x, format, brush) & click CTA
    Page->>IPC: enqueueJob(kind, payload)
    IPC->>Cmd: invoke("enqueue_job")
    Cmd-->>IPC: JobHandle { job_id }
    Page->>Page: Transition to Step 3 (Loading Circular Progress)

    loop Per Batch Item / Upscale Tile
        Cmd->>Svc: Execute on Rayon/Tokio worker
        Svc-->>Cmd: Progress % (checks CancellationToken)
        Cmd-->>IPC: emit("job://progress")
        IPC-->>Page: Update circular progress ring
    end

    Svc-->>Cmd: Saved output paths + byte stats
    Cmd-->>IPC: emit("job://progress", status="completed")
    Page->>Page: Transition to Step 4 (Result: Save / Reveal in Explorer)
```

### Architecture Note on Paper Prototype Reconciliation
- **Paper MCP Dev-Time Bridge**: `paper.design` (`Musseum Image Generator`) is the primary visual design source connected strictly at dev-time via Paper MCP (`export_jsx`, `get_computed_styles`, `create_tokens`, `set_component_link`). Every new route and shared component must reference its mapped Paper artboard and link back via `set_component_link`; zero Paper dependencies enter the runtime app. See [Paper MCP Workflow](./prd/ui/paper-mcp-workflow.md).
- **Performance Tiers (`Eco Mode` / `Balanced` / `Ultra High`)**: Stored in `AppSettings.performance_tier` (`src-tauri/src/model/settings.rs`). Services read this tier to cap working preview/inference dimensions (`1024px` / `2048px` / `Original`) automatically across tools.
- **Font Size Setting**: Stored in `AppSettings.font_size` (`sm | md | lg`) and applied as `html[data-font-size]` in `src/app.css` / `src/routes/+layout.svelte`.
- **Settings → Model Tab**: Backend architecture strictly enforces **100% embedded local ONNX (`ort`) + `llama.cpp` inference** (`services/model_manager.rs`, `ort_runtime.rs`, `vlm_runtime.rs`) with zero external or `localhost` OpenAI-compatible server connectors (reconciling legacy prototype fields per `.agents/rules/security-ai.md`).

---

## 5. Phased Architectural Rollout Plan

Follow this exact scaffolding order so frontend and backend engineers can work in parallel without blocking each other:

1. **Phase 0 — Foundation & Cleanup (M0, Weeks 1–2)**
   - Fix `project.inlang/settings.json` (`es` → `id`), add `common`/`tools`/`errors` JSONs in `languages/{en,id}/`, remove unused `keyring` from `Cargo.toml`, and harden `capabilities/default.json` + CSP in `tauri.conf.json`.
   - Scaffold `src-tauri/src/model/{error,job,settings,catalog,provider}.rs`, `services/{job_queue,config_store,file_ops}.rs`, `utils/`, and matching `src/lib/{types,utils,ipc,stores}/`.
   - Build shared `src/lib/components/workspace/` (`ToolUploadStep`, `ToolProcessLayout`, `BeforeAfterSlider`, `BatchThumbnailGrid`, `ToolLoadingStep`, `ToolResultStep`) and `/maintenance`.
2. **Phase 1 — Native Image Pipeline (M1, Weeks 3–4)**
   - Implement vertical feature slices `features/compress/` (`dto.rs`, `service.rs`) and `features/convert/` (`dto.rs`, `service.rs`) with `mozjpeg`, `oxipng`, `webp`, `ravif` + `src-tauri/tests/fixtures/` golden tests.
   - Wire `/compress` and `/convert` pages.
3. **Phase 2 — Local AI Runtime & Model Manager (M2, Weeks 5–6)**
   - Implement `services/{model_manager,ort_runtime}.rs` (`ort` DirectML → CPU fallback, SHA-256 downloads).
   - Build `/settings` 3-tab UI (`General`, `Model`, `About`) and `/remove-bg`.
4. **Phase 3 — Tiled Upscaling & Konva Erase Editor (M3, Weeks 7–9)**
   - Add tiled Real-ESRGAN and `MI-GAN`/`LaMa` pipelines to `ort_runtime.rs`.
   - Build `src/lib/components/editor/MaskEditor.svelte`, `/enhance`, and `/remove-object`.
5. **Phase 4 — YouTube Thumbnail Pipeline & Release Hardening (M4–M5, Weeks 9–13)**
   - Add `src-tauri/binaries/` (`yt-dlp`, LGPL `ffmpeg`), `services/{sidecar_yt,vlm_runtime}.rs`, and `src/lib/components/thumbnail/` + `/thumbnail`.
   - Complete `build.yml` / `release.yml`, Criterion benchmarks, and full Windows QA matrix.
