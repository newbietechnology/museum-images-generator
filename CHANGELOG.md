# Changelog

All notable changes to **Museum Image Generator** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Initial Tauri 2 (Rust) + SvelteKit / Svelte 5 + Tailwind CSS v4 desktop project scaffold with `shadcn-svelte`, `konva`, and Paraglide i18n.
- Home catalog page (`/`) with hero section, category filter tabs, 6-tool card grid, pagination, navigation, and custom SVG illustrations.
- GitHub Actions CI workflow (`.github/workflows/ci.yml`) and ESLint configuration for frontend and backend verification.
- Modular Product Requirements Document under `docs/prd/` covering product overview, 46 functional requirements (`FR-*`), UI/UX, Svelte frontend, Rust backend, local AI models, QA/CI-CD, and risks/dependencies.
- Actionable sprint/milestone task checklist in `docs/prd/ROADMAP.md` (`M0`–`M5`, 13-week plan).
- Project architecture plan and folder-by-folder guide in `docs/ARCHITECTURE.md`.
- AI coding agent governance ruleset in `.agents/rules/project-rules.md`.

### Changed
- Split monolithic `docs/PRD.md` into modular documents under `docs/prd/` and replaced `docs/PRD.md` with a redirect index.
- Renamed `docs/prd/08-milestones-tasks.md` to `docs/prd/ROADMAP.md` and restructured the task backlog into trackable `- [ ]` checklists by sprint/milestone.

### Fixed
- Removed unnecessary `eslint-disable` and TypeScript suppression comments in `src/lib/utils.ts` and `HomeToolCatalog.svelte`.
