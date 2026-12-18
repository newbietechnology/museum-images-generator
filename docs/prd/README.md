# Museum Image Generator — Modular PRD Index

> **One-liner**: A fast, lightweight, 100% local/offline desktop application built with **Tauri 2 (Rust)** and **Svelte 5 (SvelteKit)** for image management, compression, conversion, AI background removal, upscaling, object erasing, and local AI-assisted YouTube thumbnail creation.

| Field | Value |
| :--- | :--- |
| **Module** | `README` (Master Index & AI Context Router) |
| **Version** | 0.9 |
| **Status** | Draft — Context-Scoped Modular PRD |
| **Owner Role** | Product Lead / Engineering Lead |
| **Last Updated** | 2026-12-18 |
| **Target Release** | v1.0 (Windows 10/11 x64) |

**Purpose & Audience**: Entry point, directory index, and **AI Agent Context Router** for the Museum Image Generator PRD. Designed so humans and AI coding agents load only the exact atomic specification files required for a task without wasting tokens.

**Related documents**: [Master PRD Stub](../PRD.md) · [Architecture Plan](../ARCHITECTURE.md) · [Core Rules](../../.agents/rules/core-workflow.md) · [Git Rules](../../.agents/rules/git.md) · [ROADMAP](./ROADMAP.md) · [CHANGELOG](../../CHANGELOG.md)

---

## Change Log

| Version | Date | Author | Summary of Changes |
| :--- | :--- | :--- | :--- |
| 0.1 | 2026-12-17 | Product / AI Architecture | Initial monolithic PRD covering v1.0 scope, offline local AI architecture, 13-week team milestones, and post-v1.0 roadmap. |
| 0.2 | 2026-12-17 | Product / Engineering | Split PRD into numbered modules, added task breakdown (`ROADMAP.md`), FE/BE/testing specs. |
| 0.3 | 2026-12-18 | Architecture / Context Mgr | Refactored `02`–`06` into lightweight hubs backed by context-scoped atomic specs (`features/`, `ui/`, `frontend/`, `backend/`, `model/`) and added AI Agent Context Routing. |
| 0.4 | 2026-12-18 | Architecture / Context Mgr | Removed redundant `02`–`06` wrapper files; updated all internal cross-links to point directly to atomic subfolder specs. |
| 0.5 | 2026-12-18 | Architecture / Context Mgr | Removed remaining numeric prefixes (`product-overview.md`, `risks-dependencies.md`), split testing/QA/CI-CD into `testing/`, and updated all cross-links. |
| 0.6 | 2026-12-18 | Engineering / DevOps | Completed `M0-DEVOPS-01` in `ROADMAP.md` (updated `.github/workflows/ci.yml` to `windows-latest` with discrete frontend checks and Rust `fmt`/`clippy`/`test` gates) and synced `CHANGELOG.md`. |
| 0.7 | 2026-12-18 | Architecture / Context Mgr | Updated agent rulebook references from monolithic `project-rules.md` to context-scoped `.agents/rules/` files (`core-workflow.md`, `git.md`, `ui-frontend.md`, `backend.md`, `security-ai.md`, `testing.md`). |
| 0.8 | 2026-12-18 | Architecture / Context Mgr | Enforced strict `ROADMAP.md` Task-ID branch naming (`<type>/<task-id-lowercase>`) with category prefix mapping and hard-stop mismatch checks in `.agents/rules/git.md` and `.agents/workflows/start-task.md`. |
| 0.9 | 2026-12-18 | Engineering / QA | Completed `M0-QA-01` in `ROADMAP.md` (added Vitest + `@testing-library/svelte` + `jsdom` harness with typed Tauri IPC mocks, baseline frontend & Rust unit tests, wired `pnpm run test` into `.github/workflows/ci.yml`, and synced `CHANGELOG.md`). |

---

## AI Agent Context Routing

> **Vibe-Coding Rule**: Before implementing a task, load **only** the minimal set of files in the matching row below (plus [core-workflow.md](../../.agents/rules/core-workflow.md), [git.md](../../.agents/rules/git.md), and the matching domain rule in `.agents/rules/`). Do not load unrelated folders.

| Feature / Task Type | Minimal Files to Load |
| :--- | :--- |
| **App Shell, Workspace, Drag-Drop, Job Queue** | [features/core-workspace.md](./features/core-workspace.md), [ui/navigation-and-layouts.md](./ui/navigation-and-layouts.md), [frontend/state-and-ipc.md](./frontend/state-and-ipc.md), [backend/job-queue-and-errors.md](./backend/job-queue-and-errors.md) |
| **Compress (`/compress`)** | [features/compress.md](./features/compress.md), [ui/screen-specs.md](./ui/screen-specs.md), [backend/image-pipeline.md](./backend/image-pipeline.md) |
| **Convert (`/convert`)** | [features/convert.md](./features/convert.md), [ui/screen-specs.md](./ui/screen-specs.md), [backend/image-pipeline.md](./backend/image-pipeline.md) |
| **Remove Background (`/remove-bg`)** | [features/remove-bg.md](./features/remove-bg.md), [model/inference-pipelines.md](./model/inference-pipelines.md), [model/hardware-and-budgets.md](./model/hardware-and-budgets.md) |
| **Upscale (`/enhance`)** | [features/upscale.md](./features/upscale.md), [model/inference-pipelines.md](./model/inference-pipelines.md), [model/hardware-and-budgets.md](./model/hardware-and-budgets.md) |
| **Erase Object (`/remove-object`)** | [features/erase-object.md](./features/erase-object.md), [ui/canvas-konva-specs.md](./ui/canvas-konva-specs.md), [model/inference-pipelines.md](./model/inference-pipelines.md) |
| **YouTube Thumbnail (`/thumbnail`)** | [features/youtube-thumbnail.md](./features/youtube-thumbnail.md), [ui/canvas-konva-specs.md](./ui/canvas-konva-specs.md), [backend/sidecars-storage-security.md](./backend/sidecars-storage-security.md), [model/inference-pipelines.md](./model/inference-pipelines.md) |
| **Settings & Model Manager (`/settings`)** | [features/settings.md](./features/settings.md), [frontend/i18n-and-theming.md](./frontend/i18n-and-theming.md), [backend/sidecars-storage-security.md](./backend/sidecars-storage-security.md), [model/catalog-and-licensing.md](./model/catalog-and-licensing.md) |
| **Tauri IPC / Rust–TS Contracts** | [backend/ipc-commands-and-events.md](./backend/ipc-commands-and-events.md), [backend/job-queue-and-errors.md](./backend/job-queue-and-errors.md), [frontend/state-and-ipc.md](./frontend/state-and-ipc.md) |
| **UI Styling, Shortcuts, A11y, i18n Copy** | [ui/design-system.md](./ui/design-system.md), [ui/interactions-a11y-i18n.md](./ui/interactions-a11y-i18n.md), [frontend/i18n-and-theming.md](./frontend/i18n-and-theming.md) |
| **Security, Capabilities, Cargo Cleanup** | [backend/architecture-and-modules.md](./backend/architecture-and-modules.md), [backend/sidecars-storage-security.md](./backend/sidecars-storage-security.md) |
| **Unit, Integration, E2E & Benchmarks** | [testing/testing-strategy.md](./testing/testing-strategy.md) |
| **Manual QA Matrix & Release Sign-Off** | [testing/qa-checklist.md](./testing/qa-checklist.md), [ROADMAP.md](./ROADMAP.md) |
| **CI/CD Pipelines, PR Rules & DoD** | [testing/cicd-pipeline.md](./testing/cicd-pipeline.md) |

---

## Directory Index

### Top-Level Core Docs
| File | Role | What It Covers |
| :--- | :--- | :--- |
| [product-overview.md](./product-overview.md) | Core Spec | Problem statement, repo baseline, goals/non-goals, personas, `US-01`–`US-13`, KPIs. |
| [ROADMAP.md](./ROADMAP.md) | Tracker | Team roles, 13-week timeline (`M0`–`M5`), 73 actionable `- [ ]` tasks, P0/P1 cut lines, post-v1.0 roadmap. |
| [risks-dependencies.md](./risks-dependencies.md) | Core Spec | Risk register & mitigations, third-party licenses, open questions, glossary. |

### Context-Scoped Subfolders (`28` Atomic Specs)

- **`features/` (8 files)** — [core-workspace.md](./features/core-workspace.md) · [remove-bg.md](./features/remove-bg.md) · [compress.md](./features/compress.md) · [convert.md](./features/convert.md) · [upscale.md](./features/upscale.md) · [erase-object.md](./features/erase-object.md) · [youtube-thumbnail.md](./features/youtube-thumbnail.md) · [settings.md](./features/settings.md)
- **`ui/` (5 files)** — [navigation-and-layouts.md](./ui/navigation-and-layouts.md) · [screen-specs.md](./ui/screen-specs.md) · [design-system.md](./ui/design-system.md) · [canvas-konva-specs.md](./ui/canvas-konva-specs.md) · [interactions-a11y-i18n.md](./ui/interactions-a11y-i18n.md)
- **`frontend/` (4 files)** — [architecture-and-folders.md](./frontend/architecture-and-folders.md) · [components-inventory.md](./frontend/components-inventory.md) · [state-and-ipc.md](./frontend/state-and-ipc.md) · [i18n-and-theming.md](./frontend/i18n-and-theming.md)
- **`backend/` (5 files)** — [architecture-and-modules.md](./backend/architecture-and-modules.md) · [ipc-commands-and-events.md](./backend/ipc-commands-and-events.md) · [job-queue-and-errors.md](./backend/job-queue-and-errors.md) · [image-pipeline.md](./backend/image-pipeline.md) · [sidecars-storage-security.md](./backend/sidecars-storage-security.md)
- **`model/` (3 files)** — [catalog-and-licensing.md](./model/catalog-and-licensing.md) · [inference-pipelines.md](./model/inference-pipelines.md) · [hardware-and-budgets.md](./model/hardware-and-budgets.md)
- **`testing/` (3 files)** — [testing-strategy.md](./testing/testing-strategy.md) · [qa-checklist.md](./testing/qa-checklist.md) · [cicd-pipeline.md](./testing/cicd-pipeline.md)

---

## Quick-Glance v1.0 Scope Summary

| Feature / Area | Route | Category | Priority (Core) | Target Milestone | Batch Support |
| :--- | :--- | :--- | :---: | :---: | :---: |
| **Common Workspace & Core Pipeline** | Shared (`/`) | Core | P0 | M0 | Yes (shared queue) |
| **Compress Image** | `/compress` | Edit | P0 | M1 | Yes (multi-file & folder) |
| **Convert Image Format** | `/convert` | Convert | P0 | M1 | Yes (multi-file & folder) |
| **Remove Background** | `/remove-bg` | Edit | P0 | M2 | Yes (multi-file & folder) |
| **Upscale Image** | `/enhance` | AI | P0 | M3 | No (single image only) |
| **Erase / Remove Object** | `/remove-object` | AI | P0 | M3 | No (single image only) |
| **YouTube Thumbnail Generator** | `/thumbnail` | Create | P0 | M4 | No (single URL per job) |
| **Settings & Model Manager** | `/settings` | System | P0 | M0 / M2 | N/A |

---

## Key Architectural & Product Decisions

1. **100% Local / Offline AI Inference**: Zero cloud AI providers or API keys. Internet access is strictly limited to (a) downloading open-weight AI models in the Model Manager and (b) fetching YouTube metadata/streams in the Thumbnail Generator.
2. **Windows-First (v1.0)**: Windows 10/11 (x64) is the primary v1.0 target using ONNX Runtime (`ort`) with **DirectML GPU → CPU fallback**. macOS (CoreML) and Linux ship in v1.1.
3. **Text-to-Image Deferred**: Prompt-based text-to-image generation is out of scope for v1.0 and scheduled on the post-v1.0 roadmap (`v2.0`).
4. **Bilingual Parity (`id` & `en`)**: Full localization in Bahasa Indonesia (`id`) and English (`en`) via Paraglide (`es` in `project.inlang/settings.json` will be replaced by `id`).
5. **13-Week Delivery Plan**: Structured into milestones `M0`–`M5` tailored for a **3–5 person team** (Rust/AI, Svelte Frontend, Full-Stack, part-time UI/UX & QA).
6. **Lightweight Installer**: Base installer stays **< 40 MB** by downloading AI model weights on demand with SHA-256 verification.

---

## Requirement & Task ID Conventions

- **User Stories**: `US-<nn>` (e.g., `US-01`..`US-13`) — defined in [product-overview.md](./product-overview.md).
- **Functional Requirements**: `FR-<AREA>-<nn>` where `<AREA>` is `CORE` ([core-workspace.md](./features/core-workspace.md)), `RB` ([remove-bg.md](./features/remove-bg.md)), `CMP` ([compress.md](./features/compress.md)), `CNV` ([convert.md](./features/convert.md)), `UP` ([upscale.md](./features/upscale.md)), `ER` ([erase-object.md](./features/erase-object.md)), `YT` ([youtube-thumbnail.md](./features/youtube-thumbnail.md)), or `SET` ([settings.md](./features/settings.md)).
- **Priorities**: **P0** (Must-have for v1.0), **P1** (Should-have; cut-line candidate if schedule slips), **P2** (Stretch / post-v1.0).
- **Tasks**: `M<n>-<AREA>-<nn>` where `M<n>` is milestone `M0`–`M5` and `<AREA>` is `UX`, `FE`, `BE`, `AI`, `QA`, or `DEVOPS` — tracked in [ROADMAP.md](./ROADMAP.md).

---

## Tasks

- Cross-team milestone planning and full backlog: [ROADMAP.md](./ROADMAP.md)
