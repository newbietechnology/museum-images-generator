# Changelog

All notable changes to **Museum Image Generator** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **[2026-12-19] [`M0-BE-02`](./docs/prd/ROADMAP.md)** — Added `tokio`, `tokio-util`, `rayon`, and `uuid`, implemented bounded Tokio/Rayon background `JobQueue` with `CancellationToken` and `job://progress` events (`src-tauri/src/services/job_queue.rs`), added job DTOs (`src-tauri/src/model/job.rs`), and wired `enqueue_job`, `cancel_job`, and `list_jobs` Tauri IPC commands (`src-tauri/src/commands/jobs.rs`, `src-tauri/src/lib.rs`) with unit tests.
- **[2026-12-19] [`M0-BE-01`](./docs/prd/ROADMAP.md)** — Added `thiserror = "2"`, implemented typed `AppError` (`src-tauri/src/model/error.rs` with 11 variants, `code()`, serde tagged serialization, and unit tests), and added `ExecutionProvider` & camelCase `HardwareInfo` DTOs (`src-tauri/src/model/provider.rs`) exported via `src-tauri/src/model/mod.rs` and `src-tauri/src/lib.rs`.
- **[2026-12-19] `DOCS`** — Documented Unified Error Logging (`app_local_data_dir()/logs/app.log` with `[BE]`/`[FE]` tags, sanitization, 2 MB / 5,000-line rotation, and tail reader) and the Global Help / CS Reporting Widget (`log_frontend_error`, `submit_support_ticket`, `SupportTransport` live/mock contract, `HelpFab.svelte`, `HelpModal.svelte`, minimal `bits-ui` `Dialog` primitive, and canonical `common_help_*` / `errors_validation_*` / `errors_support_submit_*` i18n keys) across `docs/prd/backend/job-queue-and-errors.md`, `docs/prd/ui/interactions-a11y-i18n.md`, `docs/prd/frontend/components-inventory.md`, `docs/prd/ROADMAP.md` (`M0-BE-07`, `M0-FE-06`), and `.agents/rules/` (`backend.md`, `ui-frontend.md`, `security-ai.md`).
- **[2026-12-19] [`M0-UX-04`](./docs/prd/ROADMAP.md)** — Synced all 181 Tailwind v4 design tokens (Light `:root` `--color-*`, Dark `.dark` `--color-dark-*`, workspace dimensions, spacing, radii, breakpoints, containers, opacity, and `Inter` typography/`FR-SET-04` font-size scale) from `src/app.css` into Paper (`paper.design`), authored and linked three verified baseline components (`Button`, `ToolCard`, `Navbar`) via `set_component_link`, and finalized the Paper token-sync and component-linking registry in `docs/prd/ui/paper-mcp-workflow.md` and `docs/prd/frontend/components-inventory.md`.
- **[2026-12-19] [`M0-UX-03`](./docs/prd/ROADMAP.md)** — Finalized all 6 standard UI states (Empty, Loading, Model-Required, Error, Result, and Maintenance utilizing the Paper `Maintanance Page` design) with state transitions, Tailwind v4 tokens, ARIA/keyboard contracts, and 1:1 `AppError` recovery actions in `docs/prd/ui/navigation-and-layouts.md`, added paired Light/Dark `Standard States` artboard frames in Paper (`paper.design`), synced 9 canonical `common_*` i18n keys in `docs/prd/ui/interactions-a11y-i18n.md`, and updated `docs/prd/ui/paper-mcp-workflow.md`.
- **[2026-12-18] [`M0-UX-02`](./docs/prd/ROADMAP.md)** — Defined the canonical 168-key bilingual (`en` & `id`) copy glossary (Home, shared 4-step workspace, all 6 tools, Settings/Model Manager, and 1:1 `AppError` messages/recovery CTAs) and Paraglide message key naming guide (`common_*`, `home_*`, `settings_*`, `tools_*`, `errors_*` with static `m.*()` lookup rules) in `docs/prd/ui/interactions-a11y-i18n.md`, and synced the frontend i18n handoff contract in `docs/prd/frontend/i18n-and-theming.md`.
- **[2026-12-18] `DOCS`** — Added atomic Paper (`paper.design`) MCP workflow specification in `docs/prd/ui/paper-mcp-workflow.md` (10-artboard route mapping, Tailwind v4 token sync, Design-to-Code & authoring protocols, and mandatory `set_component_link` component linking) and added Sprint 0 task `M0-UX-04` to `docs/prd/ROADMAP.md`.
- Initial Tauri 2 (Rust) + SvelteKit / Svelte 5 + Tailwind CSS v4 desktop project scaffold with `shadcn-svelte`, `konva`, and Paraglide i18n.
- Home catalog page (`/`) with hero section, category filter tabs, 6-tool card grid, pagination, navigation, and custom SVG illustrations.
- GitHub Actions CI workflow (`.github/workflows/ci.yml`) and ESLint configuration for frontend and backend verification.
- **[2026-12-17] `DOCS`** — Initial monolithic PRD covering v1.0 scope, offline local AI architecture, 13-week team milestones, and post-v1.0 roadmap.
- Context-scoped modular PRD under `docs/prd/` with 28 atomic specification files organized across `features/`, `ui/`, `frontend/`, `backend/`, `model/`, and `testing/`.
- AI Agent Context Routing table and directory index in `docs/prd/README.md` (`v0.5`) so agents load only task-specific specification files.
- Actionable sprint/milestone task checklist in `docs/prd/ROADMAP.md` (`M0`–`M5`, 13-week plan) and synced Notion Sprint Task List (`57` tasks).
- Project architecture plan and folder-by-folder guide in `docs/ARCHITECTURE.md`.
- **[2026-12-18] [`M0-UX-01`](./docs/prd/ROADMAP.md)** — Finalized Tailwind CSS v4 Light/Dark semantic tokens (6 WCAG AA tool card palettes, `success`/`warning`/`info`/`destructive` solid & subtle feedback surfaces, neutral image viewport & `@utility bg-checkerboard`, workspace dimension tokens, `color-scheme`) and root `html[data-font-size="sm" | "md" | "lg"]` scale in `src/app.css`.
- **[2026-12-18] [`M0-QA-01`](./docs/prd/ROADMAP.md)** — Added Vitest + `@testing-library/svelte` + `jsdom` frontend test harness (`vitest.config.ts` with `@lucide/svelte` direct-import plugin and typed Tauri IPC mocks in `src/test/`), baseline frontend unit/component tests (`tool-catalog.test.ts`, `HomeToolCatalog.test.ts`), and baseline Rust unit tests in `src-tauri/src/lib.rs`.
- Context-scoped AI coding agent rulebook under `.agents/rules/` (`core-workflow.md`, `git.md`, `ui-frontend.md`, `backend.md`, `security-ai.md`, `testing.md`) with Antigravity activation triggers and mandatory Git Branch Guard.

### Changed
- **[2026-12-18] `DOCS`** — Integrated Paper (`paper.design`) MCP design-to-code and component-linking rules across `docs/prd/ui/`, `docs/prd/frontend/`, `docs/prd/README.md`, `docs/PRD.md`, `docs/prd/ROADMAP.md`, `docs/ARCHITECTURE.md` (also reconciling legacy `517px` sidebar, `01..09` PRD references, and `localhost` LM Studio drift), `.agents/rules/` (`ui-frontend.md`, `core-workflow.md`, `security-ai.md`), and `.agents/workflows/start-task.md`.
- **[2026-12-18] [`M0-UX-01`](./docs/prd/ROADMAP.md)** — Adopted semantic Light/Dark tokens in `ToolCard.svelte` and `LayoutBackground.svelte`, and finalized token/font-scale and shared 3-zone/4-step workspace layout specifications in `docs/prd/ui/design-system.md` and `docs/prd/ui/navigation-and-layouts.md`.
- **[2026-12-18] [`M0-QA-01`](./docs/prd/ROADMAP.md)** — Wired `pnpm run test` into `.github/workflows/ci.yml` (`verify-frontend`), registered `vitest.config.ts` in `eslint.config.js`, and added `pnpm test` to `.agents/rules/testing.md`.
- **[2026-12-18] [`M0-DEVOPS-01`](./docs/prd/ROADMAP.md)** — Updated `.github/workflows/ci.yml` to run on `windows-latest` with discrete frontend checks (`build`, `lint`, `lint:i18n`, `check`, `check:i18n`) and Rust quality gates (`cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`).
- Split monolithic `docs/PRD.md` into modular context-scoped specifications under `docs/prd/` and updated `docs/PRD.md` to a direct index.
- Renamed `docs/prd/08-milestones-tasks.md` → `docs/prd/ROADMAP.md`, `docs/prd/01-product-overview.md` → `docs/prd/product-overview.md`, and `docs/prd/09-risks-dependencies.md` → `docs/prd/risks-dependencies.md` for a clean, numberless structure.
- Updated and verified all internal relative Markdown links across `docs/` and `.agents/` (zero broken paths).
- Split monolithic `.agents/rules/project-rules.md` into 6 decision-oriented rule files (`core-workflow.md`, `git.md`, `ui-frontend.md`, `backend.md`, `security-ai.md`, `testing.md`) and updated `.agents/workflows/start-task.md`, `docs/prd/README.md`, and `docs/prd/ROADMAP.md`.
- Enforced strict `ROADMAP.md` Task-ID branch naming (`<type>/<task-id-lowercase>`) with category-to-prefix mapping (`chore/`, `test/`, `feat/`, `ui/`, `fix/`) and hard-stop mismatch verification in `.agents/rules/git.md` and `.agents/workflows/start-task.md`.

### Removed
- **[2026-12-19] [`M0-BE-01`](./docs/prd/ROADMAP.md)** — Removed unused `keyring = "4.2.0"` dependency from `src-tauri/Cargo.toml` (no cloud AI API keys in v1.0).
- Removed redundant numbered PRD files (`02-features.md`, `03-ui-ux.md`, `04-frontend-svelte.md`, `05-backend-rust.md`, `06-ai-models.md`, `07-testing-qa-cicd.md`) after migrating 100% of their content into dedicated subfolders.
- Removed monolithic `.agents/rules/project-rules.md` after splitting into context-scoped `.agents/rules/*.md` modules.

### Fixed
- Removed unnecessary `eslint-disable` and TypeScript suppression comments in `src/lib/utils.ts` and `HomeToolCatalog.svelte`.
