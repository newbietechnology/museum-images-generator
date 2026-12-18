---
trigger: model_decision
description: Mandatory verification commands (pnpm and cargo), testing gates, and Definition of Done rules before claiming any task complete.
---

# Testing & Verification Rules

Apply these rules before declaring any code, configuration, or i18n task complete.

**PRD Context**: [testing/testing-strategy.md](../../docs/prd/testing/testing-strategy.md) · [testing/cicd-pipeline.md](../../docs/prd/testing/cicd-pipeline.md) · [testing/qa-checklist.md](../../docs/prd/testing/qa-checklist.md)

---

## 1. Zero Unverified Completion

- **ALWAYS** use `pnpm` as the sole package manager (**NEVER** run `npm` or `yarn`; `pnpm-lock.yaml` is authoritative).
- **NEVER** declare a task complete without running all applicable verification commands below and observing exit code `0`.
- **ALWAYS** report exact commands executed and actual pass/fail results. If a command cannot run in the environment, report `NOT RUN` with the exact reason.
- **NEVER** suppress warnings, disable lints (`eslint-disable`, `@ts-ignore`, `#[allow(...)]`), or weaken/skip tests to force a passing check.

---

## 2. Change Scope → Required Verification Matrix

| What You Changed | Mandatory Commands to Run |
| :--- | :--- |
| **Frontend (`src/**`)** | `pnpm check`, `pnpm lint`, `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm build` |
| **Translations (`languages/**`, `project.inlang/**`)** | `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm check` |
| **Backend (`src-tauri/**`)** | `cargo check --manifest-path src-tauri/Cargo.toml`, `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`, `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, `cargo test --manifest-path src-tauri/Cargo.toml` |
| **Full-Stack / IPC Contracts (`src/` + `src-tauri/`)** | Run **both** Frontend and Backend command sets above |
| **Packaging / Installer / Release** | `pnpm tauri build` (and verify base Windows installer `< 40 MB`) |
| **Docs / Rules Only (`docs/`, `.agents/`, `CHANGELOG.md`)** | Verify zero broken relative Markdown links and confirm `git status --short src src-tauri` is clean |

---

## 3. Not Yet Configured (`TODO` — Do Not Assume Present)

- `TODO`: Frontend unit tests (`pnpm test` via Vitest + `@testing-library/svelte` — tracked in `M0-QA-01`).
- `TODO`: Frontend auto-formatter (`pnpm format` via Prettier — pending team adoption).
- `TODO`: Windows E2E tests (`WebdriverIO` + `tauri-driver` — tracked in `M5-QA-02`).
- `TODO`: Rust benchmarks (`cargo bench --manifest-path src-tauri/Cargo.toml` via Criterion).

**Related rules**: [core-workflow.md](./core-workflow.md) · [git.md](./git.md)
