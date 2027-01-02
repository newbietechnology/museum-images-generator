# ROADMAP — Milestones, Sprints & Actionable Task Checklist (13 Weeks)

| Field | Value |
| :--- | :--- |
| **Module** | `ROADMAP` |
| **Version** | 0.4 |
| **Status** | Active Tracking Checklist |
| **Owner Role** | Engineering Lead / PM |
| **Last Updated** | 2026-12-18 |

**Purpose & Audience**: Actionable sprint-by-sprint checklist (`- [ ]`) for building Museum Image Generator v1.0 across 13 weeks (`M0`–`M5`) with a 3–5 person team, plus automated task execution rules, context mappings, exit criteria, P0/P1 schedule cut lines, and the post-v1.0 roadmap.

**Related documents**: [README Index](./README.md) · [Architecture Plan](../ARCHITECTURE.md) · [Core Rules](../../.agents/rules/core-workflow.md) · [Git Rules](../../.agents/rules/git.md) · [Testing Rules](../../.agents/rules/testing.md) · [Product Overview](./product-overview.md) · [Risks & Dependencies](./risks-dependencies.md) · [CHANGELOG](../../CHANGELOG.md)

---

## Automated Task Execution Protocol

When executing any task from this roadmap (manually or via AI coding agents), follow this exact loop:

1. **Branch Guard ([git.md](../../.agents/rules/git.md))**: Run `git branch --show-current`. Never work directly on `main` or `master`—if on `main`/`master`, stop and confirm a task branch name (`feat/<task-id-lowercase>` or `chore/<task-id-lowercase>`) first.
2. **Select One Ready Task**: Pick **one** unchecked task (`- [ ]`) whose `dep` tasks are all complete (`- [x]`).
3. **Load Minimal PRD Context + Rules**:
   - Follow [core-workflow.md](../../.agents/rules/core-workflow.md) and load **only** the matching domain rule file ([ui-frontend.md](../../.agents/rules/ui-frontend.md), [backend.md](../../.agents/rules/backend.md), [security-ai.md](../../.agents/rules/security-ai.md), or [testing.md](../../.agents/rules/testing.md)).
   - Check the **AI Agent Context Routing** table in [README.md](./README.md) and load **only** the `Context` files listed on that Sprint/track below (never bulk-read unrelated PRD folders).
4. **Respect Approval Gates**: Follow [core-workflow.md](../../.agents/rules/core-workflow.md) — pause with a concise plan (`<= 15` lines) before editing if touching `>= 3` files, IPC/DTO contracts, dependencies, or config/security files.
5. **Implement & Verify**: Follow architecture boundaries, run all applicable checks in [testing.md](../../.agents/rules/testing.md) until exit code `0`, and present the concise Final Report for user review.
6. **Post-Approval Sync (Mandatory)**: Immediately after the user approves the completed task:
   - Mark the task `- [x]` in this `ROADMAP.md`.
   - **Automatically update [CHANGELOG.md](../../CHANGELOG.md)** under `## [Unreleased]` (`Added` / `Changed` / `Fixed` / `Removed`) with a concise entry referencing the Task ID (e.g., `- M0-BE-01: Removed unused keyring crate and added typed AppError.`).

---

## Team Roles (3–5 People)

| Role | Count | Primary Ownership |
| :--- | :---: | :--- |
| **Rust / AI Engineer** | 1–2 | `ort` (ONNX Runtime + DirectML), `llama.cpp` VLM, image codecs, Model Manager, sidecars (`yt-dlp`, LGPL `ffmpeg`), job queue. |
| **Frontend Svelte Engineer** | 1 | Svelte 5 tool routes, Konva editors (`MaskEditor`, `ThumbnailComposer`), Before/After slider, Shadcn UI, Theme & Paraglide i18n (`id`/`en`). |
| **Full-Stack Engineer** | 1 | Tauri IPC bridge, batch file management, Settings persistence, CI/CD, Windows packaging & signing. |
| **UI/UX & QA (Part-Time)** | 1 | Design tokens, `id`/`en` copy review, usability testing, benchmark & cross-hardware QA matrix. |

## Timeline Overview

```mermaid
flowchart LR
    M0["Sprint 0 / M0: Foundation (Wk 1-2)"] --> M1["Sprint 1 / M1: Compress & Convert (Wk 3-4)"]
    M1 --> M2["Sprint 2 / M2: AI Runtime & Remove BG (Wk 5-6)"]
    M2 --> M3["Sprint 3 / M3: Upscale & Erase (Wk 7-9)"]
    M2 --> M4["Sprint 4 / M4: YouTube Thumbnail (Wk 9-11)"]
    M3 --> M5["Sprint 5 / M5: Hardening & v1.0 (Wk 12-13)"]
    M4 --> M5
```

> **Parallel Track (`M3 || M4`)**: After `M2` lands the shared `ort` runtime, Model Manager, and workspace shell, engineers split across `M3` (Wk 7–9) and `M4` (Wk 9–11), converging in `M5` (Wk 12–13).

---

## Sprint 0 / M0 — Foundation (Weeks 1–2)

**Goal**: CI quality gates, bilingual `id`/`en` & theme support, shared 4-step workspace shell, typed IPC + cancellable Rust job queue, and hardened security config.

### DevOps & QA
> **Context**: [testing/cicd-pipeline.md](./testing/cicd-pipeline.md) · [testing/testing-strategy.md](./testing/testing-strategy.md)
- [x] **`M0-DEVOPS-01`** *(Full-Stack · 1.5d)* — Verify/extend `.github/workflows/ci.yml` (`pnpm lint`, `pnpm check`, `pnpm check:i18n`, `pnpm lint:i18n`, `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`).
- [x] **`M0-QA-01`** *(Full-Stack/QA · 1.5d · dep: `M0-DEVOPS-01`)* — Add Vitest + `@testing-library/svelte` harness and baseline Rust unit tests. `[FR-CORE-07]`

### UI/UX
> **Context**: [ui/design-system.md](./ui/design-system.md) · [ui/navigation-and-layouts.md](./ui/navigation-and-layouts.md) · [ui/interactions-a11y-i18n.md](./ui/interactions-a11y-i18n.md) · [ui/paper-mcp-workflow.md](./ui/paper-mcp-workflow.md)
- [x] **`M0-UX-01`** *(UI/UX · 2.0d)* — Finalize Tailwind 4 light/dark tokens, font-size scale, and shared workspace layout specs. `[FR-SET-04]`
- [x] **`M0-UX-02`** *(UI/UX · 1.5d)* — Define `id` & `en` copy glossary and Paraglide message key naming guide. `[FR-SET-05]`
- [x] **`M0-UX-03`** *(UI/UX · 1.5d · dep: `M0-UX-01`)* — Finalize standard Empty, Loading, Model-Required, Error, Result, and Maintenance states. `[FR-CORE-04]`
- [x] **`M0-UX-04`** *(UI/UX · 1.0d · dep: `M0-UX-01`)* — Sync `src/app.css` Tailwind v4 design tokens into Paper via Paper MCP (`create_tokens`) and establish `set_component_link` conventions so every new page/shared component links to its Paper artboard/component. `[FR-SET-04]`

### Backend (Rust)
> **Context**: [features/core-workspace.md](./features/core-workspace.md) · [backend/architecture-and-modules.md](./backend/architecture-and-modules.md) · [backend/job-queue-and-errors.md](./backend/job-queue-and-errors.md) · [backend/sidecars-storage-security.md](./backend/sidecars-storage-security.md)
- [x] **`M0-BE-01`** *(Rust/AI · 1.0d)* — Remove unused `keyring` from `Cargo.toml`, repurpose `model/provider.rs` for `ExecutionProvider`/`HardwareInfo`, and implement typed `AppError`. `[FR-CORE-01]`
- [x] **`M0-BE-02`** *(Rust/AI · 2.5d · dep: `M0-BE-01`)* — Implement Tokio/Rayon `services/job_queue.rs` with `CancellationToken` and `job://progress` events. `[FR-CORE-07]`
- [x] **`M0-BE-03`** *(Full-Stack · 1.5d · dep: `M0-BE-01`)* — Implement atomic `services/config_store.rs` (`$APPCONFIG/settings.json`) and `get_settings`/`update_settings`. `[FR-SET-06]`
- [x] **`M0-BE-04`** *(Rust/AI · 2.0d · dep: `M0-BE-01`)* — Implement `get_image_info`, downscaled preview cache, and `file_ops.rs` naming/overwrite-protection helper. `[FR-CORE-01, FR-CORE-06]`
- [x] **`M0-BE-05`** *(Full-Stack · 1.0d)* — Harden `src-tauri/capabilities/default.json` `fs` scopes and replace `"csp": null` with strict CSP in `tauri.conf.json`. `[FR-CORE-06]`
- [x] **`M0-BE-06`** *(Full-Stack · 1.0d · dep: `M0-BE-03`)* — Wire Explorer reveal (`tauri-plugin-opener`) and `clear_cache` command. `[FR-CORE-06, FR-SET-06]`
- [x] **`M0-BE-07`** *(Rust/Full-Stack · 1.5d · dep: `M0-BE-01`)* — Add unified `services/logger.rs` (`app_local_data_dir()/logs/app.log`, `[BE]`/`[FE]`, secret sanitization, 2 MB / 5,000-line rotation, tail reader), `ErrValidation`/`ErrSupportSubmit`, `log_frontend_error`, and `submit_support_ticket` (`SupportTransport` live `reqwest` via `MIG_SUPPORT_ENDPOINT` / mock fallback, zero-extra-dep diagnostics; `thiserror = "2"`). `[FR-CORE-07]`
- [x] **`M0-BE-08`** *(Rust/Full-Stack · 0.5d · dep: `M0-BE-07`)* — Format Discord webhook payloads (`payload_json` embed with `ticketId`, `email`, `description`, `activeRoute`, and `diagnostics` alongside `app.log`/screenshot `files[n]` attachments) in `services/support.rs` when `MIG_SUPPORT_ENDPOINT` points to a Discord webhook URL, while preserving generic `multipart/form-data` for custom/relay endpoints. `[FR-CORE-07]`

### Frontend (Svelte)
> **Context**: [features/core-workspace.md](./features/core-workspace.md) · [frontend/architecture-and-folders.md](./frontend/architecture-and-folders.md) · [frontend/components-inventory.md](./frontend/components-inventory.md) · [frontend/state-and-ipc.md](./frontend/state-and-ipc.md) · [frontend/i18n-and-theming.md](./frontend/i18n-and-theming.md) · [ui/paper-mcp-workflow.md](./ui/paper-mcp-workflow.md)
- [x] **`M0-FE-01`** *(Frontend · 1.0d · dep: `M0-UX-02`)* — Switch `project.inlang/settings.json` locales from `["en", "es"]` to `["en", "id"]`; add `common`, `tools`, `errors` JSON namespaces. `[FR-SET-05]`
- [x] **`M0-FE-02`** *(Frontend · 1.5d · dep: `M0-FE-01`)* — Build `ThemeSwitcher` (`Light`/`Dark`/`System`), `LanguageSwitcher` (`id`/`en`), and `FontSize` scale sync. `[FR-SET-04, FR-SET-05]`
- [x] **`M0-FE-03`** *(Frontend · 2.5d · dep: `M0-UX-01`)* — Build shared `workspace/` components (`ToolUploadStep`, `ToolProcessLayout`, `Dropzone`, `OptionsSidebar`, `ToolResultStep`) and `/maintenance`. `[FR-CORE-04, FR-CORE-06]`
- [x] **`M0-FE-04`** *(Frontend · 2.5d · dep: `M0-FE-03`)* — Build `BeforeAfterSlider` (zoom/pan/fit) and `ToolLoadingStep` / `JobProgress` with Cancel. `[FR-CORE-05, FR-CORE-07]`
- [x] **`M0-FE-05`** *(Full-Stack · 2.0d · dep: `M0-BE-02`)* — Implement typed `src/lib/ipc/` client, `events.ts`, and Svelte 5 Runes stores (`settings`, `jobs`). `[FR-CORE-07]`
- [x] **`M0-FE-06`** *(Frontend · 1.5d · dep: `M0-BE-07`)* — Route `safeInvoke()` failures and global `window` `error`/`unhandledrejection` listeners to `log_frontend_error` (loop-guarded), add minimal `bits-ui` `ui/dialog/` wrapper, build `HelpFab.svelte` + `HelpModal.svelte` mounted in root `+layout.svelte`, and add `common.json`/`errors.json` namespaces (keeping `["en", "es"]` until `M0-FE-01`). `[FR-CORE-07]`

### M0 Exit Criteria
- [x] Full CI & test pyramid pass cleanly (`pnpm check`, `pnpm lint`, `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm test`, `pnpm build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and Windows `pnpm test:e2e` via WebdriverIO + `tauri-driver`).
- [x] Appearance preferences — theme (`Light`/`Dark`/`System`), language (`id`/`en`), and font size (`sm`/`md`/`lg`) — switch instantaneously and persist atomically in `$APPCONFIG/settings.json` across desktop restarts (`config_store.rs` + WebdriverIO `reloadSession()`).
- [x] Mock background job runs end-to-end over real Tauri IPC (`enqueue_job`, `job://progress`, `cancel_job`, `list_jobs`) with monotonic live progress, typed `AppError` → localized `m.errors_*` mapping, and instant (`< 1s`) cancellation.
- [x] Shared 4-step workspace shell (`ToolUploadStep`, `ToolProcessLayout`, `Dropzone`, `OptionsSidebar`, `ToolLoadingStep`/`JobProgress`, `BeforeAfterSlider`, `ToolResultStep`), `/maintenance` route, and Paper MCP design tokens (`src/app.css`) are verified by component tests and component links.
- [x] Core file/image & cache utilities (`get_image_info`, downscaled preview cache, overwrite-protected output naming, symlink-safe `clear_cache`, and Explorer reveal) are wired and verified by Rust & frontend tests.
- [x] Security & dependency baseline is hardened: `keyring` removed, strict CSP active in `tauri.conf.json`, and `fs` scopes locked down in `src-tauri/capabilities/default.json` (verified by `src-tauri/tests/security_config.rs`).
- [x] Unified logging & support reporting are verified end-to-end: sanitized/rotating `[BE]`/`[FE]` `app.log`, loop-guarded `log_frontend_error` forwarding (`safeInvoke` + `window` `error`/`unhandledrejection`), global `HelpFab`/`HelpModal`, and `submit_support_ticket` supporting both Discord webhook embeds (`payload_json` + `files[n]`) and generic `multipart/form-data` (verified by `logger.rs`, `support.rs`, and `HelpSupport.test.ts`).

---

## Sprint 1 / M1 — Core Image Tools: Compress & Convert (Weeks 3–4)

**Goal**: High-efficiency Rust image compression (`mozjpeg`, `oxipng`, `webp`, `ravif`) and 8×8 format conversion with full batch & folder support.

### Backend (Rust)
> **Context**: [features/compress.md](./features/compress.md) · [features/convert.md](./features/convert.md) · [backend/image-pipeline.md](./backend/image-pipeline.md) · [backend/ipc-commands-and-events.md](./backend/ipc-commands-and-events.md)
- [x] **`M1-BE-01`** *(Rust/AI · 3.0d · dep: `M0-BE-04`)* — Implement `features/compress/` (`dto.rs`, `service.rs`: `mozjpeg`, `oxipng`, `webp`, `ravif`, quality slider, lossless toggle, EXIF strip, max-dimension resize). `[FR-CMP-01..03]`
- [x] **`M1-BE-02`** *(Rust/AI · 2.5d · dep: `M0-BE-04`)* — Implement `features/convert/` (`dto.rs`, `service.rs`: 8-format matrix, CMYK/16-bit sRGB normalization, transparency fill color, multi-resolution `.ico`). `[FR-CNV-01..02]`
- [x] **`M1-BE-03`** *(Full-Stack · 2.0d · dep: `M0-BE-02, M1-BE-01`)* — Add recursive folder traversal, subfolder mirroring, and target-KB binary search (`P1`) to batch worker. `[FR-CMP-05..06, FR-CNV-03]`

### Frontend (Svelte)
> **Context**: [features/compress.md](./features/compress.md) · [features/convert.md](./features/convert.md) · [ui/screen-specs.md](./ui/screen-specs.md) · [ui/paper-mcp-workflow.md](./ui/paper-mcp-workflow.md) · [frontend/components-inventory.md](./frontend/components-inventory.md)
- [x] **`M1-FE-01`** *(Frontend · 3.0d · dep: `M0-FE-04, M1-BE-01`)* — Build `/compress` page + `BatchThumbnailGrid` / `BatchQueueList` with live byte & `%` savings readout. `[FR-CMP-01..05]`
- [x] **`M1-FE-02`** *(Frontend · 2.5d · dep: `M0-FE-04, M1-BE-02`)* — Build `/convert` page with per-format controls (`.ico` size checkboxes, JPEG fill color, keep folder tree). `[FR-CNV-01..03]`

### QA & Verification
> **Context**: [testing/testing-strategy.md](./testing/testing-strategy.md) · [testing/qa-checklist.md](./testing/qa-checklist.md) · [backend/image-pipeline.md](./backend/image-pipeline.md) · [features/compress.md](./features/compress.md) · [features/convert.md](./features/convert.md)
- [x] **`M1-QA-01`** *(Rust/QA · 2.0d · dep: `M1-BE-02`)* — Create `src-tauri/tests/fixtures/` golden images (`sample_rgb.jpg`, `sample_alpha.png`, `sample_anim.gif`, `sample_cmyk.jpg`, `sample_webp.webp`, `sample_avif.avif`, `sample.bmp`, `sample.tiff`, `sample_multipage.tiff`, `sample.ico`, `sample_exif_gps.jpg`) and automated 7×8 format round-trip integration suite (56 pairs) + typed AVIF input `ErrImageDecode` boundary, CMYK/16-bit sRGB normalization, alpha-to-white flattening, and multi-size `.ico` validation. `[FR-CORE-01, FR-CNV-01, FR-CNV-02]`
- [x] **`M1-QA-02`** *(Rust/QA · 1.5d · dep: `M1-FE-01, M1-FE-02, M1-QA-01`)* — Verify 50-image batch compress/convert integration suite, mid-batch cancel (`<= 1s`, zero leftover `.tmp`, completed items preserved), backend recursive folder mirroring (`preserve_folder_structure: true`), and EXIF/GPS metadata stripping on golden fixtures. `[FR-CMP-03, FR-CMP-05, FR-CNV-03, FR-CORE-07]`
- [x] **`M1-QA-03`** *(Full-Stack/QA · 1.5d · dep: `M1-QA-02`)* — Add Windows WebdriverIO + `tauri-driver` E2E suite (`e2e/specs/m1-compress-convert.e2e.ts`) covering real desktop `/compress` and `/convert` flows (single & multi-file jobs, live `job://progress`, byte/`%` savings & `kept_original`, format-specific `.ico`/quality options, `save_images` output validation, and mid-batch `cancel_job`). `[FR-CMP-01..05, FR-CNV-01..03, FR-CORE-07]`

### M1 Exit Criteria
- [x] Automated golden-fixture round-trip tests pass for all 7 natively decodable input formats × 8 target output formats (56 pairs) without color inversion, plus typed `ErrImageDecode` for AVIF input.
- [x] 50-image batch compress/convert, backend folder mirroring, EXIF GPS stripping, and mid-batch cancel (`<= 1s`, zero leftover `.tmp`) pass reliably with accurate byte savings.
- [x] Windows WebdriverIO + `tauri-driver` M1 E2E suite (`e2e/specs/m1-compress-convert.e2e.ts`) passes via `pnpm test:e2e`.

---

## Sprint 2 / M2 — Local AI Runtime, Model Manager & Remove BG (Weeks 5–6)

**Goal**: Embedded ONNX Runtime (`ort`) with DirectML → CPU fallback, 5-tab Settings (`General`, `Hardware`, `Runtime`, `Model`, `About`) with SHA-256 Model & Runtime Extension Pack Managers, canonical `model_storage_dir`, and single/batch Remove Background.

### UI/UX
> **Context**: [features/settings.md](./features/settings.md) · [ui/screen-specs.md](./ui/screen-specs.md) · [ui/paper-mcp-workflow.md](./ui/paper-mcp-workflow.md) · [ui/interactions-a11y-i18n.md](./ui/interactions-a11y-i18n.md)
- [x] **`M2-UX-01`** *(UI/UX · 2.0d · dep: `M0-UX-04`)* — Author Paper Design frames for `Setting Hardware`, `Setting Runtime`, and updated `Setting Model` (canonical `model_storage_dir` folder picker + browsable downloadable models) in Light & Dark modes. `[FR-SET-01, FR-SET-03, FR-SET-08, FR-SET-09]`

### Backend & AI
> **Context**: [features/settings.md](./features/settings.md) · [features/remove-bg.md](./features/remove-bg.md) · [backend/ipc-commands-and-events.md](./backend/ipc-commands-and-events.md) · [backend/sidecars-storage-security.md](./backend/sidecars-storage-security.md) · [model/catalog-and-licensing.md](./model/catalog-and-licensing.md) · [model/inference-pipelines.md](./model/inference-pipelines.md) · [model/hardware-and-budgets.md](./model/hardware-and-budgets.md)
- [x] **`M2-BE-01`** *(Full-Stack · 3.0d · dep: `M0-BE-03`)* — Build `services/model_manager/{mod.rs, manifest.rs, download.rs}` (`model_manifest.json` registry with `manifest_version`/`updated_at` and embedded `include_str!` + `$APPDATA/models/manifest_cache.json` loader seam, resumable `reqwest` streaming download, SHA-256 verification, delete, disk space guard). `[FR-SET-01, FR-SET-03]`
- [x] **`M2-BE-02`** *(Full-Stack · 1.5d · dep: `M2-BE-01`)* — Implement `get_hardware_info`, custom model storage folder migration, and local `.onnx`/`.gguf` import (`P1`). `[FR-SET-02, FR-SET-03]`
- [x] **`M2-BE-05`** *(Backend · 1.0d · dep: `M2-BE-01`)* — Implement public remote manifest sync in `services/model_manager/manifest.rs` (fetch raw `src-tauri/resources/model_manifest.json` from `main` without auth, validate schema/OSI license allowlist/SHA-256, atomically update `$APPDATA/models/manifest_cache.json`, emit `model://manifest-updated` refresh event). `[FR-SET-01]`
- [x] **`M2-AI-01`** *(Rust/AI · 3.0d · dep: `M0-BE-02`)* — Integrate `ort` in `services/ort_runtime.rs` with DirectML → CPU fallback, session cache, and idle memory unloading. `[FR-RB-06, FR-SET-03]`
- [x] **`M2-AI-02`** *(Rust/AI · 2.5d · dep: `M2-AI-01`)* — Implement `BiRefNet-lite` (MIT) & `IS-Net` (Apache-2.0) segmentation + transparent, solid-color, and custom-image compositing. `[FR-RB-01..03]`
- [x] **`M2-AI-03`** *(Rust/AI · 1.5d · dep: `M2-AI-02`)* — Implement edge feather/decontamination (`P1`) and publish verified SHA-256 manifest entries for Remove BG models. `[FR-RB-04]`
- [x] **`M2-BE-03`** *(Rust/AI · 1.0d · dep: `M2-AI-02`)* — Wire single & batch Remove BG job handlers in `commands/ai_ops.rs`. `[FR-RB-03]`
- [x] **`M2-AI-04`** *(Rust/AI · 2.5d · dep: `M2-BE-01`)* — Build `services/runtime_manager.rs` (runtime plugin registry/manifest, resumable third-party downloader with mandatory SHA-256 verification before execution for `CPU`, `ROCm`, `Vulkan`, and `CUDA` `llama.cpp` packs, `Stable`/`Beta` update checker) plus `GPU survey`, RAM/VRAM, and CPU architecture/SIMD (`x86_64`, `AVX`, `AVX2`) compatibility detection. `[FR-SET-08, FR-SET-09]`
- [x] **`M2-BE-04`** *(Full-Stack · 1.5d · dep: `M0-BE-03, M2-AI-04`)* — Implement runtime plugin IPC commands & DTOs (`list_runtimes`, `install_runtime`, `set_active_runtime`, `check_runtime_updates`, `runtime://download-progress`, extended `get_hardware_info`) and enforce `model_storage_dir` persistence/sync in `settings.json` as the single canonical base path for AI model storage and rendering lookup. `[FR-SET-03, FR-SET-08, FR-SET-09]`

### DevOps & Automation
> **Context**: [model/catalog-and-licensing.md](./model/catalog-and-licensing.md) · [backend/sidecars-storage-security.md](./backend/sidecars-storage-security.md) · [testing/cicd-pipeline.md](./testing/cicd-pipeline.md)
- [x] **`M2-DEVOPS-01`** *(DevOps · 1.0d · dep: `M2-BE-01`)* — Add weekly GitHub Action (`.github/workflows/update-model-manifest.yml`) + zero-dep sync script (`scripts/sync_model_manifest.mjs`) to fetch curated Hugging Face repos, enforce OSI-permissive license allowlist (exclude `RMBG-1.4`/`RMBG-2.0`), compute/verify streaming SHA-256, bump `manifest_version`/`updated_at`, and open a PR. `[FR-SET-01]`

### Frontend (Svelte)
> **Context**: [features/settings.md](./features/settings.md) · [features/remove-bg.md](./features/remove-bg.md) · [ui/screen-specs.md](./ui/screen-specs.md) · [ui/paper-mcp-workflow.md](./ui/paper-mcp-workflow.md) · [frontend/state-and-ipc.md](./frontend/state-and-ipc.md)
- [x] **`M2-FE-01`** *(Frontend · 3.0d · dep: `M2-BE-01`)* — Build `/settings` 4-tab shell (`General`, `Runtime` with `Max Concurrent Jobs` & `Temporary Cache`, `Model` with canonical `ModelStorageSelector` + local `.onnx`/`.gguf` import + search/category pills + `ModelCard` manager with `Reveal Location`, `About`) and `models.svelte.ts`. `[FR-SET-01, FR-SET-03]`
- [x] **`M2-FE-02`** *(Frontend · 2.5d · dep: `M2-FE-01, M2-BE-03`)* — Build `/remove-bg` page (`ModelRequiredBanner`, checkerboard Before/After, background mode picker, batch queue). `[FR-RB-01..03]`
- [x] **`M2-FE-03`** *(Frontend · 2.5d · dep: `M2-UX-01, M2-BE-04, M2-FE-01`)* — Expand `/settings` from 4 tabs to 5 tabs (`General`, `Hardware`, `Runtime`, `Model`, `About`), adding `SettingsHardwareTab` (CPU SIMD/compatibility, RAM/VRAM, GPU cards, relocated Model Performance `Eco`/`Balanced`/`Ultra High` & Execution Provider controls) and extending `SettingsRuntimeTab` with active runtime selector, auto-update toggle, `Stable`/`Beta` channel, and searchable/filterable `RuntimeCard` list. `[FR-SET-01, FR-SET-03, FR-SET-08, FR-SET-09]`

### QA & Verification
> **Context**: [testing/testing-strategy.md](./testing/testing-strategy.md) · [model/hardware-and-budgets.md](./model/hardware-and-budgets.md) · [features/settings.md](./features/settings.md) · [features/remove-bg.md](./features/remove-bg.md)
- [x] **`M2-QA-01`** *(QA · 1.5d · dep: `M2-FE-02, M2-FE-03, M2-BE-04, M2-BE-05, M2-DEVOPS-01`)* — Full M2 QA verification across four areas: `[FR-RB-01..04, FR-RB-06, FR-SET-01..03, FR-SET-08, FR-SET-09]`
  - **Remove BG benchmark & quality**: Benchmark 1024px Remove BG (`< 3.0s` on reference CPU), verify 20-image batch offline, and confirm edge feather/decontamination + background-gated border despill produce clean hair/shoulder edges (no red halo/color spill on high-contrast red backdrops) with `BiRefNet-lite` / `IS-Net`.
  - **Model & Remote Manifest Sync**: Test resumable download (`.part`), SHA-256 verification/tampered-file rejection, disk-space guard, custom `model_storage_dir` migration & persistence across restarts, local `.onnx`/`.gguf` import, and 3-tier manifest sync (embedded fallback → `manifest_cache.json` → public raw GitHub sync with license allowlist excluding `RMBG-1.4`/`RMBG-2.0`).
  - **Runtime Pack Manager & 5-Tab Settings**: Verify `llama.cpp` runtime downloads (valid HTTP 200/302 URLs, SHA-256 verification before extraction, DEFLATE `.zip` extraction, `404`/`410` error messaging), Stable/Beta channel version formatting, CPU/GPU/RAM/VRAM/SIMD hardware detection, active runtime locking, and all 5 Settings tabs (`General`, `Hardware`, `Runtime`, `Model`, `About`).
  - **Before/After Slider & UI**: Confirm the Remove BG Before/After slider renders both `Before` and `After` outputs properly and stays aligned across zoom/fit controls.

### M2 Exit Criteria
- [x] Model and runtime pack downloads resume, verify SHA-256 before execution/activation, and reject tampered or missing (`404`) assets cleanly with clear user-facing errors.
- [x] Public remote manifest sync updates `$APPDATA/models/manifest_cache.json` atomically without auth, enforces the OSI-permissive license allowlist (excludes `RMBG-1.4`/`RMBG-2.0`), and falls back cleanly offline.
- [x] Canonical `model_storage_dir` persists in `settings.json`, migrates cleanly, and local `.onnx`/`.gguf` import works end-to-end.
- [x] 5-tab `/settings` (`General`, `Hardware`, `Runtime`, `Model`, `About`) accurately reports hardware/SIMD/GPU compatibility, active runtime state, and runtime/model catalogs.
- [x] 1024px Remove BG finishes in `< 3.0s` on reference CPU with clean halo-free edges (edge decontamination + inner-border despill), Before/After slider renders both sides properly, and a 20-image batch completes offline.

---

## Sprint 3 / M3 — Upscale & Erase Object (Weeks 7–9)

**Goal**: Seam-free tiled Real-ESRGAN super-resolution (`/enhance`) and interactive Konva mask inpainting (`/remove-object`).

### UI/UX
> **Context**: [ui/canvas-konva-specs.md](./ui/canvas-konva-specs.md) · [ui/interactions-a11y-i18n.md](./ui/interactions-a11y-i18n.md) · [ui/paper-mcp-workflow.md](./ui/paper-mcp-workflow.md)
- [x] **`M3-UX-01`** *(UI/UX · 1.5d · dep: `M0-UX-01`)* — Finalize `MaskEditor` brush/eraser toolbar, cursor ring, and high-res Upscale size-guard modal. `[FR-ER-01, FR-UP-04]`

### Backend & AI
> **Context**: [features/upscale.md](./features/upscale.md) · [features/erase-object.md](./features/erase-object.md) · [model/inference-pipelines.md](./model/inference-pipelines.md) · [model/hardware-and-budgets.md](./model/hardware-and-budgets.md)
- [x] **`M3-AI-01`** *(Rust/AI · 3.5d · dep: `M2-AI-01`)* — Implement tiled Real-ESRGAN (`realesr-general-x4v3`, `RealESRGAN_x4plus`, `x4plus_anime` `P1`) with overlap blending. `[FR-UP-01..03]`
- [x] **`M3-AI-02`** *(Rust/AI · 1.5d · dep: `M3-AI-01, M3-UX-01`)* — Add `2x`/`4x`/`6x`/`8x`/`10x` Lanczos3 scaling from native `4x`, `16,384 px` (`16,383 px` WebP) max output guard, alpha-channel upscaling, per-tile progress (`Tile X/Y`), and tile cancellation. `[FR-UP-03, FR-UP-04]`
- [x] **`M3-AI-03`** *(Rust/AI · 3.5d · dep: `M2-AI-01`)* — Implement `MI-GAN` (MIT) & `LaMa` (Apache-2.0) ONNX inpainting with crop-context and feathered mask compositing. `[FR-ER-02]`
- [x] **`M3-BE-01`** *(Rust/AI · 1.5d · dep: `M3-AI-02, M3-AI-03`)* — Wire `/enhance` & `/remove-object` commands and source-resolution binary mask ingestion. `[FR-UP-04, FR-ER-02]`

### Frontend (Svelte)
> **Context**: [features/upscale.md](./features/upscale.md) · [features/erase-object.md](./features/erase-object.md) · [ui/canvas-konva-specs.md](./ui/canvas-konva-specs.md) · [ui/paper-mcp-workflow.md](./ui/paper-mcp-workflow.md) · [frontend/components-inventory.md](./frontend/components-inventory.md)
- [x] **`M3-FE-01`** *(Frontend · 2.0d · dep: `M3-BE-01`)* — Build `/enhance` page (`2x`/`4x`/`6x`/`8x`/`10x` scale selector, model picker, resolution badges, tile progress, size guard, zoom Before/After). `[FR-UP-01..04]`
- [x] **`M3-FE-02`** *(Frontend · 4.5d · dep: `M3-UX-01, M3-BE-01`)* — Build `MaskEditor` (`konva`/`svelte-konva`: brush/eraser, `[`/`]`, zoom/pan, `Ctrl+Z/Y`, DPI-normalized 1:1 mask export, multi-pass) & `/remove-object`. `[FR-ER-01, FR-ER-03]`

### QA & Verification
> **Context**: [testing/testing-strategy.md](./testing/testing-strategy.md) · [testing/qa-checklist.md](./testing/qa-checklist.md) · [features/upscale.md](./features/upscale.md) · [features/erase-object.md](./features/erase-object.md) · [model/inference-pipelines.md](./model/inference-pipelines.md) · [ui/canvas-konva-specs.md](./ui/canvas-konva-specs.md)
- [x] **`M3-QA-01`** *(QA · 2.0d · dep: `M3-FE-01, M3-FE-02`)* — Full M3 QA verification across four areas: `[FR-UP-01..04, FR-ER-01..03]`
  - **Upscale (`/enhance`) quality, bounds & cancellation**: Verify zero visible tile seams across `2x`/`4x`/`6x`/`8x`/`10x` Real-ESRGAN upscales (`realesr-general-x4v3`, `RealESRGAN_x4plus`, `x4plus_anime`), alpha-channel preservation, input size-guard warn (`> 2048 px`) / confirm (`> 4096 px`), hard backend output cap (`16,384 px`, `16,383 px` WebP → `ErrValidation`), per-tile progress (`Tile X/Y`), mid-tile cancellation freeing buffers, zoomed Before/After slider, and bounded memory on 8 GB laptops.
  - **Erase Object (`/remove-object`) models, DirectML/CPU parity & inpainting quality**: Verify **LaMa ONNX** (Opset 17 `lama_fp32.onnx`, manifest v6), **LaMa Manga ONNX**, and **MI-GAN** run cleanly on both CPU and DirectML — with automatic per-model DirectML→CPU fallback (`EraseWarning::CpuFallback`), structured runtime/stage timings logged to `app.log`, invalid/incompatible ONNX graph load failures mapped & logged as `ErrValidation` (never `ErrGpuExecution`/`ErrImageDecode`), and clean ghost-free object removal via conservative mask downscaling, pre-inference dilation, and feathered compositing.
  - **`MaskEditor` canvas, DPI & EXIF alignment**: Verify Konva `Stage` stays mounted across resizes and Brush/Eraser switches (zero `ResizeObserver` loops), Brush paints without alpha stacking and Eraser (`destination-out`) cleanly erases painted strokes (with measured mask coverage disabling Run when cleared), mask visibility eye toggle stays removed, exported binary masks align 1:1 at `100%`/`125%`/`150%` Windows DPI and on EXIF-rotated photos (`get_image_info` orientation normalization), and multi-pass erase + `Ctrl+Z`/`Ctrl+Y` undo/redo works 100% offline.
  - **Automated gates & KPIs**: Confirm Rust (`cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`) and Frontend (`pnpm check`, `pnpm lint`, `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm test`, `pnpm build`) pass cleanly, and verify M3 speed/memory KPIs against [hardware-and-budgets.md](./model/hardware-and-budgets.md).

### M3 Exit Criteria
- [x] Zero visible tile seams on `2x`–`10x` Real-ESRGAN upscales, alpha transparency is preserved, `16,384 px` (`16,383 px` WebP) output guards and mid-tile cancellation work, and memory stays bounded on 8 GB laptops.
- [x] `LaMa ONNX` (Opset 17 `lama_fp32.onnx`), `LaMa Manga ONNX`, and `MI-GAN` produce clean, ghost-free object removal on CPU and DirectML with automatic per-model CPU fallback (`CpuFallback`), `ErrValidation` handling for incompatible graphs, and structured stage telemetry in `app.log`.
- [x] `MaskEditor` Brush/Eraser switching, zoom/pan, `125%`/`150%` DPI 1:1 mask export, EXIF-rotated photo alignment, and multi-pass erase + undo/redo work reliably 100% offline.
- [x] All automated Rust, Frontend, and `en`/`id` i18n verification gates pass with zero warnings/errors.

---

## Sprint 4 / M4 — YouTube Thumbnail Generator (Weeks 9–11 · Parallel with M3)

**Goal**: Paper-aligned 6-screen `/thumbnail` flow (`process 1`–`4` → `result` → `Edit`), controlled `<= 720p` video download & frame/captions scan (`yt-dlp` + LGPL `ffmpeg`), optional user face harmonization (`BiRefNet-lite` + `RealPLKSR` + Rust CIELAB), `<= 6 GB` VRAM OSI-permissive GGUF VLM (`SmolVLM-500M` / `SmolVLM2-2.2B` / `Qwen3-VL-2B|4B`) multi-output concepts & optional `P1` `FLUX.2-klein-4B` generative mode, and Konva `16:9`/`9:16` (`< 2 MB`) Thumbnail Editor.

### UI/UX
> **Context**: [features/youtube-thumbnail.md](./features/youtube-thumbnail.md) · [ui/canvas-konva-specs.md](./ui/canvas-konva-specs.md) · [ui/screen-specs.md](./ui/screen-specs.md) · [ui/paper-mcp-workflow.md](./ui/paper-mcp-workflow.md)
- [x] **`M4-UX-01`** *(UI/UX · 2.0d · dep: `M0-UX-01`)* — Finalize `/thumbnail` 6-screen Paper flow (`process 1`–`4`, `result`, `Edit`), ToS creator-use disclaimer, custom face upload, custom instructions + output count (`1–10`), result grid, and `16:9`/`9:16` composer templates. `[FR-YT-06, FR-YT-07, FR-YT-08]`

### Backend & AI
> **Context**: [features/youtube-thumbnail.md](./features/youtube-thumbnail.md) · [backend/sidecars-storage-security.md](./backend/sidecars-storage-security.md) · [model/catalog-and-licensing.md](./model/catalog-and-licensing.md) · [model/inference-pipelines.md](./model/inference-pipelines.md) · [model/hardware-and-budgets.md](./model/hardware-and-budgets.md)
- [x] **`M4-BE-01`** *(Full-Stack · 3.0d · dep: `M0-BE-02`)* — Bundle/configure `yt-dlp` & LGPL `ffmpeg` sidecars (`tauri-plugin-shell`), URL validator, `yt_fetch_metadata` (including captions availability), and secondary official thumbnail quick-download. `[FR-YT-01, FR-YT-08]`
- [x] **`M4-BE-02`** *(Rust/AI · 2.5d · dep: `M4-BE-01`)* — Implement controlled `<= 720p` video download & decoupled best-effort single-language captions/transcript extraction (non-fatal on `HTTP 429`) into UUID temp session, LGPL `ffmpeg` scene/interval frame scanning, RAII `Drop` auto-cleanup, and `update_ytdlp`. `[FR-YT-02, FR-YT-08]`
- [x] **`M4-BE-03`** *(Rust/AI · 1.5d · dep: `M4-BE-02`)* — Support Step 1 **Video Edit** local video validation (`.mp4`/`.mkv`/`.webm`/`.mov`, probed via LGPL `ffmpeg`, no `ffprobe`) & YouTube `<= 720p` video-only preview download (`yt_prepare_youtube_video` / `yt_cancel_preview_download`, decoupled captions) staged in `$APPCACHE/yt_sessions/<uuid>/media/`, guaranteed automatic post-generate/cancel/error/`Drop` cache cleanup (never modifying/deleting original local files), timeline frame-capture/remove (`yt_capture_timeline_take` / `yt_remove_timeline_take`, max `6`), and priority candidate frame handoff (`is_manual_take`) + staged session reuse in `process 4`. `[FR-YT-01, FR-YT-02, FR-YT-03, FR-YT-08]`
- [x] **`M4-AI-01`** *(Rust/AI · 2.5d · dep: `M2-AI-01, M4-BE-02`)* — Implement local heuristic scoring (Laplacian sharpness, exposure/contrast, `YuNet` ONNX face detection) and user face integration/harmonization (`BiRefNet-lite` cutout with feathered-oval fallback on missing/failed cutout, `RealPLKSR`/`realesr-general-x4v3` upscale, Rust CIELAB color/exposure match & blend). `[FR-YT-03, FR-YT-06]`
- [x] **`M4-AI-02`** *(Rust/AI · 4.0d · dep: `M4-AI-01, M2-BE-01`)* — Integrate embedded `llama.cpp` (`services/vlm_runtime.rs`: `b13718` `--single-turn`/`--mmproj-offload` CLI flags, `--list-devices` GPU-pack promotion from `0`-device ROCm to Vulkan, strict `ErrGpuExecution` scoping) for OSI-permissive GGUF VLMs (`SmolVLM-500M` / `SmolVLM2-2.2B` / `Qwen3-VL-2B` / optional `Qwen3-VL-4B`, `<= 6 GB` VRAM with immediate unload) supporting custom instructions, `1`–`10` Thumbnail Blueprints, `id`/`en` headlines, `Edit With AI`, and `yt_generate_video_titles`. `[FR-YT-04, FR-YT-07]`
- [x] **`M4-AI-03`** *(Rust/AI · 1.5d · dep: `M4-AI-02`)* — Implement heuristic-only fallback (when VLM is absent), optional `P1` `whisper.cpp` audio transcript context, and optional `P1` local generative mode (`FLUX.2-klein-4B` Apache-2.0 GGUF via `stable-diffusion.cpp`, `<= 6 GB` VRAM). `[FR-YT-04, FR-YT-05]`

### Frontend (Svelte)
> **Context**: [features/youtube-thumbnail.md](./features/youtube-thumbnail.md) · [ui/canvas-konva-specs.md](./ui/canvas-konva-specs.md) · [ui/paper-mcp-workflow.md](./ui/paper-mcp-workflow.md) · [frontend/components-inventory.md](./frontend/components-inventory.md)
- [x] **`M4-FE-01`** *(Frontend · 2.5d · dep: `M4-UX-01, M4-BE-01`)* — Build `/thumbnail` Paper-ordered stepper (`process 1` URL + ToS + quick official thumbs → `process 2` optional custom face → `process 3` custom instructions + output count `1–10` → `process 4` analyzing progress) and `result` rendered grid (`Save file` atomic `save_images` / `Edit`). `[FR-YT-01, FR-YT-04, FR-YT-06, FR-YT-07]`
- [x] **`M4-FE-02`** *(Frontend · 4.0d · dep: `M4-FE-01, M2-AI-02`)* — Build `ThumbnailComposer` (`Edit` screen: Konva `16:9` `1280×720` & `9:16` `720×1280`, `Edit With AI`, harmonized face layer, styled headlines, 1-click subject cutout, `Generate Video Title`, `< 2 MB` export). `[FR-YT-06, FR-YT-07]`
- [x] **`M4-FE-03`** *(Frontend · 2.0d · dep: `M4-FE-01, M4-BE-03`)* — Upgrade `/thumbnail` Step 1 (`process 1`) to **Video Edit** (YouTube URL auto-download preview with `%` progress & Cancel + Local Video Drag & Drop/Browse, shared `<video>` preview player, interactive timeline scrubber with `1..=6` double-click take/untake markers, strict `Continue →` gate alert, dismissible 3-step onboarding cue, plus `en`/`id` i18n and WCAG AA keyboard support). `[FR-YT-01, FR-YT-02, FR-YT-08]`

### QA & Verification
> **Context**: [features/youtube-thumbnail.md](./features/youtube-thumbnail.md) · [testing/testing-strategy.md](./testing/testing-strategy.md)
- [ ] **`M4-QA-01`** *(QA · 2.0d · dep: `M4-FE-02, M4-FE-03, M4-BE-03, M4-AI-03`)* — End-to-end test live YouTube URL & local video input across all 6 Paper screens (Step 1 **Video Edit** timeline takes `1..=6`, VLM & VLM-absent fallback, with & without user face harmonization, custom instructions + multi-output `1–10`, `result` → `Edit` `16:9`/`9:16` + `Edit With AI`, `< 2 MB` export cap, `<= 6 GB` VRAM peak, offline errors, and zero leftover cached session videos while original local files stay untouched). `[FR-YT-01..08]`

### M4 Exit Criteria
- [ ] End-to-end 6-screen Paper flow (`process 1` Video Edit with YouTube URL or local video + up to `6` timeline takes → `process 2`–`4` → `result` → `Edit`) works with local VLM (`<= 6 GB` VRAM sequential peak) and heuristic-only fallback, including optional face harmonization and `1`–`10` multi-output generation.
- [ ] Exported thumbnail is strictly `1280×720` (`16:9`) or `720×1280` (`9:16`) and `< 2 MB` via atomic save, and cached session video files are deleted automatically post-generation without altering original local videos.

---

## Sprint 5 / M5 — Hardening, Packaging & v1.0 Release (Weeks 12–13)

**Goal**: Cross-hardware stability, 100% `id`/`en` & WCAG AA audit, signed Windows installer (`< 40 MB`), beta test sign-off, and `v1.0.0` tag.

### Backend, Frontend & UX Polish
> **Context**: [model/hardware-and-budgets.md](./model/hardware-and-budgets.md) · [ui/interactions-a11y-i18n.md](./ui/interactions-a11y-i18n.md) · [frontend/i18n-and-theming.md](./frontend/i18n-and-theming.md)
- [ ] **`M5-BE-01`** *(Rust/AI · 2.5d · dep: `M3-QA-01, M4-QA-01`)* — Memory/VRAM profiling, idle session unload tuning, DirectML fallback hardening, and Recent History (`P1`). `[FR-CORE-08, FR-SET-03]`
- [ ] **`M5-FE-01`** *(Frontend · 2.5d · dep: `M3-FE-02, M4-FE-02`)* — 100% `id`/`en` i18n completion (`check:i18n` & `lint:i18n`), WCAG AA contrast/keyboard audit, and About/Third-Party Licenses view. `[FR-SET-05, FR-SET-06]`
- [ ] **`M5-UX-01`** *(UI/UX · 2.0d · dep: `M5-FE-01`)* — Polish Indonesian & English microcopy, error messages, and onboarding tooltips across all screens. `[FR-SET-05]`

### DevOps & QA Sign-Off
> **Context**: [testing/cicd-pipeline.md](./testing/cicd-pipeline.md) · [testing/qa-checklist.md](./testing/qa-checklist.md) · [testing/testing-strategy.md](./testing/testing-strategy.md) · [product-overview.md](./product-overview.md)
- [ ] **`M5-DEVOPS-01`** *(Full-Stack · 2.5d · dep: `M5-BE-01`)* — Configure `.github/workflows/build.yml` & `release.yml`, Windows Authenticode signing, `< 40 MB` size gate, and optional updater (`P1`). `[FR-SET-07]`
- [ ] **`M5-QA-01`** *(QA · 3.0d · dep: `M5-DEVOPS-01`)* — Execute full Windows 10/11 × Intel/AMD/NVIDIA × DPI × offline manual QA matrix. `[All P0]`
- [ ] **`M5-QA-02`** *(QA · 1.5d · dep: `M5-DEVOPS-01`)* — Run WebdriverIO + `tauri-driver` E2E regression suite on release candidate installer. `[All P0]`
- [ ] **`M5-QA-03`** *(PM/QA · 3.0d · dep: `M5-QA-01`)* — Run beta test with 10–15 target users (Indonesian creators & sellers) and triage P0 defects. `[KPI Targets]`
- [ ] **`M5-QA-04`** *(Whole Team · 1.0d · dep: `M5-QA-02, M5-QA-03`)* — Complete [v1.0 Release Checklist](./testing/qa-checklist.md), promote `[Unreleased]` in [CHANGELOG.md](../../CHANGELOG.md) to `v1.0.0`, and publish release. `[All P0]`

### M5 Exit Criteria
- [ ] All P0 acceptance criteria pass; CI and i18n checks are green.
- [ ] Signed Windows NSIS/MSI base installer is `< 40 MB` and achieves `>= 99%` crash-free sessions in beta.

---

## P0 / P1 Schedule Cut Lines

If `M3` or `M4` slips in Weeks 9–11, defer **P1** items cleanly to `v1.1` without delaying `v1.0`:
- **Deferrable (`P1`)**: `FR-CORE-02` (HEIC), `FR-CORE-08` (Recent History), `FR-RB-04` (Edge Refine), `FR-RB-05` (Manual Remove-BG Brush), `FR-CMP-06` (Target File Size Mode), `FR-UP-02` (`x4plus_anime`), `FR-YT-05` (`whisper.cpp`), `FR-SET-02` (Local Model Import), `FR-SET-07` (App Auto-Updater).
- **Non-Negotiable (`P0`)**: All 6 tool routes working locally, SHA-256 Model Manager, `id`/`en` parity, Light/Dark/System themes, `< 40 MB` signed Windows installer.

---

## Post-v1.0 Roadmap

- [ ] **v1.1 — Cross-Platform & Deferred P1 Polish**: macOS (Apple Silicon CoreML EP + Universal binary), Linux (AppImage / `.deb` + CPU/Vulkan/CUDA), and deferred P1 features.
- [ ] **v1.2 — Power Features**: Click-to-select object masking (`MobileSAM` / `SAM-lite`, `FR-ER-04`), HEIC/HEIF input (`FR-CORE-02`), SVG rasterization via `resvg` (`FR-CORE-03`), `whisper.cpp` transcript context (`FR-YT-05`), `tauri-plugin-updater`, Target File Size mode.
- [ ] **v2.0 — Local Generative AI**: Local prompt-based text-to-image generation & AI-guided editing (quantized SD-Turbo / SDXL-Lightning or FLUX-schnell-class models for 8–16 GB systems) and additional UI languages.

[← Back to index](./README.md)
