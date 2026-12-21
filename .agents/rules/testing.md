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

## 2. Dedicated Test Directories (Strict Placement Rule)

- **Frontend Unit & Component (`src/tests/`)**: **ALL** frontend Vitest unit/component tests (`*.test.ts`, `*.spec.ts`) and shared test utilities (`setup.ts`, `tauri-mocks.ts`) **MUST** live inside `src/tests/` mirroring source paths — including pure helper tests under `src/tests/lib/utils/`, route hook tests under `src/tests/lib/hooks/`, and route-scoped component block tests under `src/tests/lib/components/<route-name>/` (e.g., `src/tests/lib/utils/format.test.ts`, `src/tests/lib/hooks/useShortcuts.test.ts`, `src/tests/lib/components/home/HomeToolCatalog.test.ts`). **NEVER** co-locate `*.test.*` or `*.spec.*` files inside `src/lib/` or `src/routes/`, and do **NOT** put Vitest unit tests in a repository-root `tests/` folder.
- **Backend Unit & Integration (`src-tauri/tests/`)**: **ALL** Rust unit and integration tests — including unit tests for `src-tauri/src/utils/` helpers — **MUST** live inside `src-tauri/tests/` (importing `museum_image_generator_lib`), with golden image fixtures in `src-tauri/tests/fixtures/`. **NEVER** add inline `#[cfg(test)]` modules inside production files under `src-tauri/src/`.
- **Full-Stack E2E / FE↔BE Integration (`e2e/`)**: **ALL** WebdriverIO + `tauri-driver` desktop integration specs (`*.e2e.ts`) **MUST** live inside `e2e/specs/` with configuration in root `wdio.conf.ts` and `e2e/tsconfig.json`, keeping `src/tests/` strictly for fast Vitest `jsdom` tests.

---

## 3. Change Scope → Required Verification Matrix

| What You Changed | Mandatory Commands to Run |
| :--- | :--- |
| **Frontend (`src/**`)** | `pnpm check`, `pnpm lint`, `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm test`, `pnpm build` |
| **Translations (`languages/**`, `project.inlang/**`)** | `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm check` |
| **Backend (`src-tauri/**`)** | `cargo check --manifest-path src-tauri/Cargo.toml`, `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`, `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, `cargo test --manifest-path src-tauri/Cargo.toml` |
| **Full-Stack / IPC Contracts (`src/` + `src-tauri/`)** | Run **both** Frontend and Backend command sets above; run `pnpm test:e2e` when verifying desktop FE↔BE flows on Windows (`tauri-driver` + `msedgedriver`) |
| **E2E / WebDriver Specs (`e2e/**`, `wdio.conf.ts`)** | `pnpm test:e2e` (after `pnpm tauri build --debug --no-bundle`, or `pnpm test:e2e:build`) + `pnpm lint` |
| **Packaging / Installer / Release** | `pnpm tauri build` (and verify base Windows installer `< 40 MB`) + `pnpm test:e2e` |
| **Dependencies (`package.json`, `Cargo.toml`, lockfiles)** | **Frontend**: `pnpm audit --audit-level=high`, `pnpm install --frozen-lockfile`, plus Frontend suite above. **Backend**: `cargo audit` (and `cargo deny check` when configured), `cargo test --manifest-path src-tauri/Cargo.toml --locked`, plus Backend suite above. Zero Critical/High CVEs allowed (see [security-ai.md](./security-ai.md)). |
| **Docs / Rules Only (`docs/`, `.agents/`, `CHANGELOG.md`)** | Verify zero broken relative Markdown links and confirm `git status --short src src-tauri` is clean |

---

## 4. Not Yet Configured (`TODO` — Do Not Assume Present)

- `TODO`: Frontend auto-formatter (`pnpm format` via Prettier — pending team adoption).
- `TODO`: Rust benchmarks (`cargo bench --manifest-path src-tauri/Cargo.toml` via Criterion).
- `TODO`: Automated CI supply-chain audit step (`cargo audit` / `cargo deny` & `pnpm audit --audit-level=high` job in `.github/workflows/ci.yml` — run manually on every dependency change until wired into CI).

**Related rules**: [core-workflow.md](./core-workflow.md) · [git.md](./git.md)
