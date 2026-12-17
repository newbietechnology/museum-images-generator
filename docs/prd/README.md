# Museum Image Generator — Modular PRD Index

> **One-liner**: A fast, lightweight, 100% local/offline desktop application built with **Tauri 2 (Rust)** and **Svelte 5 (SvelteKit)** for image management, compression, conversion, AI background removal, upscaling, object erasing, and local AI-assisted YouTube thumbnail creation.

| Field | Value |
| :--- | :--- |
| **Module** | `README` (Index & Scope Summary) |
| **Version** | 0.2 |
| **Status** | Draft — Ready for Team Alignment & Review |
| **Owner Role** | Product Lead / Engineering Lead |
| **Last Updated** | 2026-12-17 |
| **Target Release** | v1.0 (Windows 10/11 x64) |

**Purpose & Audience**: Entry point and navigation map for the entire Museum Image Generator PRD. Designed for all project contributors—Product Management, UI/UX Design, Frontend (Svelte), Backend (Rust), AI/ML, and QA/DevOps—to jump directly to their domain specification.

**Related documents**: [Architecture Plan](../ARCHITECTURE.md) · [01 Product Overview](./01-product-overview.md) · [02 Features](./02-features.md) · [03 UI/UX](./03-ui-ux.md) · [04 Frontend (Svelte)](./04-frontend-svelte.md) · [05 Backend (Rust)](./05-backend-rust.md) · [06 AI Models](./06-ai-models.md) · [07 Testing, QA & CI/CD](./07-testing-qa-cicd.md) · [ROADMAP](./ROADMAP.md) · [09 Risks & Dependencies](./09-risks-dependencies.md)

---

## Change Log

| Version | Date | Author | Summary of Changes |
| :--- | :--- | :--- | :--- |
| 0.1 | 2026-12-17 | Product / AI Architecture | Initial monolithic PRD covering v1.0 scope, offline local AI architecture, 13-week team milestones, and post-v1.0 roadmap. |
| 0.2 | 2026-12-17 | Product / Engineering | Split PRD into modules, added task breakdown, FE/BE/testing specs. |

---

## How to Read This PRD

| Module | What It Covers | Primary Audience |
| :--- | :--- | :--- |
| [01-product-overview.md](./01-product-overview.md) | Problem statement, repository baseline, goals/non-goals, user personas, user stories (`US-01`–`US-13`), and v1.0 KPIs. | PM, Engineering Leads, Stakeholders |
| [02-features.md](./02-features.md) | Detailed functional catalog (`FR-CORE`, `FR-RB`, `FR-CMP`, `FR-CNV`, `FR-UP`, `FR-ER`, `FR-YT`, `FR-SET`), user flows, acceptance criteria, and edge cases. | PM, FE, BE, QA |
| [03-ui-ux.md](./03-ui-ux.md) | Information architecture, 3-zone tool wireframe, per-screen specs, standard states, design tokens, keyboard shortcuts, WCAG AA, and i18n copy rules. | UI/UX Design, Frontend, QA |
| [04-frontend-svelte.md](./04-frontend-svelte.md) | Svelte 5 + SvelteKit SPA architecture, target folder layout, component inventory, Runes stores, typed IPC client, Konva canvas, Paraglide i18n, and theme setup. | Frontend (Svelte) Engineers |
| [05-backend-rust.md](./05-backend-rust.md) | Tauri 2 Rust architecture, module layout, command catalog, Tokio/Rayon job queue, IPC events, image codecs, sidecars, config, errors, and security capabilities. | Backend (Rust) Engineers |
| [06-ai-models.md](./06-ai-models.md) | Local model catalog, pre/post-processing specs, DirectML/CPU fallback flow, VLM prompting, performance budgets, licensing guardrails, and manifest schema. | AI/ML & Rust Engineers |
| [07-testing-qa-cicd.md](./07-testing-qa-cicd.md) | Test pyramid (unit, golden-image integration, WebdriverIO E2E, Criterion benchmarks), manual QA matrix, GitHub Actions CI/CD, DoD, and release checklist. | QA, DevOps, Whole Team |
| [ROADMAP.md](./ROADMAP.md) | Team roles, 13-week timeline (`M0`–`M5`), detailed task backlog (`M<n>-<AREA>-<nn>`), P0/P1 cut lines, and post-v1.0 roadmap. | PM, Engineering Leads, Whole Team |
| [09-risks-dependencies.md](./09-risks-dependencies.md) | Risk register & mitigations, third-party dependencies & licenses, open questions, and project glossary. | PM, Legal/Compliance, Leads |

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

- **User Stories**: `US-<nn>` (e.g., `US-01`..`US-13`) — defined in [01-product-overview.md](./01-product-overview.md).
- **Functional Requirements**: `FR-<AREA>-<nn>` where `<AREA>` is `CORE`, `RB` (Remove BG), `CMP` (Compress), `CNV` (Convert), `UP` (Upscale), `ER` (Erase), `YT` (YouTube Thumbnail), or `SET` (Settings) — defined in [02-features.md](./02-features.md).
- **Priorities**: **P0** (Must-have for v1.0), **P1** (Should-have; cut-line candidate if schedule slips), **P2** (Stretch / post-v1.0).
- **Tasks**: `M<n>-<AREA>-<nn>` where `M<n>` is milestone `M0`–`M5` and `<AREA>` is `UX`, `FE`, `BE`, `AI`, `QA`, or `DEVOPS` — tracked in [ROADMAP.md](./ROADMAP.md).

---

## Tasks

- Cross-team milestone planning and full backlog: [ROADMAP.md](./ROADMAP.md)

[← Back to index](./README.md)
