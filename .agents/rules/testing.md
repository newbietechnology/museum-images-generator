---
trigger: model_decision
description: Mandatory verification commands (pnpm/cargo), strict test placement, and DoD rules.
---

# Testing & Verification Rules
PRD pointers: `docs/prd/testing/{testing-strategy,cicd-pipeline,qa-checklist}.md`.

## Zero Unverified Completion
- **DO** use `pnpm` exclusively (never `npm`/`yarn`; `pnpm-lock.yaml` is authoritative).
- **DO** run targeted single-file/suite tests first during iteration, then all matching checks below (exit `0`) before completion; report exact commands + `PASS`/`FAIL`/`NOT RUN (reason)`.
- **DON'T** suppress warnings/lints (`eslint-disable`, `@ts-ignore`, `#[allow(...)]`) or skip/weaken tests.

## Strict Test Placement
- **FE (`src/tests/`)**: Strictly mirror `src/` (`src/tests/lib/{utils,hooks,components/<route>}/`, setup, mocks). **DON'T** co-locate in `src/lib/`, `src/routes/`, or root `tests/`.
- **BE (`src-tauri/tests/`)**: Import `museum_image_generator_lib`; golden fixtures in `src-tauri/tests/fixtures/`. **DON'T** add inline `#[cfg(test)]` under `src-tauri/src/`.
- **E2E (`e2e/specs/*.e2e.ts`)**: WebdriverIO + `tauri-driver` (`wdio.conf.ts`, `e2e/tsconfig.json`).

## Scope → Mandatory Commands
- **Frontend (`src/**`)**: `pnpm check`, `pnpm lint`, `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm test`, `pnpm build`
- **Translations (`languages/**`, `project.inlang/**`)**: `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm check`
- **Backend (`src-tauri/**`)**: `cargo check --manifest-path src-tauri/Cargo.toml`, `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`, `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, `cargo test --manifest-path src-tauri/Cargo.toml`
- **Full-Stack / IPC (`src/` + `src-tauri/`)**: Both FE + BE sets; `pnpm test:e2e` on Windows (`tauri-driver` + `msedgedriver`) for desktop FE↔BE verification
- **E2E (`e2e/**`, `wdio.conf.ts`)**: `pnpm test:e2e` (after `pnpm tauri build --debug --no-bundle` or `pnpm test:e2e:build`) + `pnpm lint`
- **Packaging / Release**: `pnpm tauri build` (Windows base installer `< 40 MB`) + `pnpm test:e2e`
- **Deps (`package.json`, `Cargo.toml`, lockfiles)**: FE: `pnpm audit --audit-level=high`, `pnpm install --frozen-lockfile` + FE suite. BE: `cargo audit` (`cargo deny check` if configured), `cargo test --manifest-path src-tauri/Cargo.toml --locked` + BE suite. Zero Critical/High CVEs.
- **Docs / Rules Only (`docs/`, `.agents/`, `CHANGELOG.md`)**: Zero broken relative Markdown links + full `git status --short` confirms only intended docs/rules files changed.

## Pending Tooling (Not Yet Configured)
`pnpm format` (Prettier), `cargo bench` (Criterion), CI supply-chain audit job (run audits manually on dep changes).
