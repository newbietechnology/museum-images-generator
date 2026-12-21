# Testing & DevOps: CI/CD Pipelines, PR Conventions & Definition of Done

| Field | Value |
| :--- | :--- |
| **Domain** | `testing/` · [PRD Index](../README.md) |
| **Scope** | GitHub Actions workflows (`ci.yml`, `build.yml`, `release.yml`), branching/commit conventions, and PR Definition of Done |

**Related docs**: [Testing Strategy](./testing-strategy.md) · [QA Matrix & Release Checklist](./qa-checklist.md) · [ROADMAP](../ROADMAP.md) · [Backend Architecture & Cargo](../backend/architecture-and-modules.md)

---

## 1. CI/CD Pipelines (GitHub Actions)

| Workflow File | Trigger | Jobs & Checks |
| :--- | :--- | :--- |
| `.github/workflows/ci.yml` | Pull Request & push to `main` | `pnpm install --frozen-lockfile`, `pnpm audit --audit-level=high`, `pnpm lint`, `pnpm check`, `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm test` (Vitest), `cargo fmt --check`, `cargo clippy --locked -- -D warnings`, `cargo test --locked`, plus `cargo audit` / `cargo deny` supply-chain checks |
| `.github/workflows/build.yml` | Merge to `main` / nightly | `windows-latest` full `pnpm tauri build` (`NSIS` & `MSI`), uploads build artifacts, **asserts installer size `< 40 MB`**, and runs `pnpm test:e2e` (WebdriverIO + `tauri-driver`) |
| `.github/workflows/release.yml` | Git tag `v*.*.*` | Uses `tauri-apps/tauri-action` on `windows-latest`, signs installer (Authenticode / Trusted Signing), generates updater JSON (`P1`), creates draft GitHub Release |

### Example `ci.yml`

```yaml
name: CI
on:
  pull_request:
  push:
    branches: [main]

jobs:
  frontend:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v4
      - uses: pnpm/action-setup@v4
      - uses: actions/setup-node@v4
        with:
          node-version: 22
          cache: pnpm
      - run: pnpm install --frozen-lockfile
      - run: pnpm audit --audit-level=high
      - run: pnpm lint
      - run: pnpm check
      - run: pnpm check:i18n
      - run: pnpm lint:i18n
      - run: pnpm test

  rust:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
      - uses: Swatinem/rust-cache@v2
        with:
          workspaces: src-tauri
      - run: cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
      - run: cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings
      - run: cargo test --manifest-path src-tauri/Cargo.toml --locked
      - run: cargo audit --file src-tauri/Cargo.lock
```

---

## 2. Branching, PR Conventions & Definition of Done

- **Branching**: Trunk-based (`main` always releasable; short-lived feature branches `feat/<topic>`, `fix/<topic>`).
- **Commits**: Conventional Commits (`feat(compress): add mozjpeg quality preset`, `fix(erase): align high-dpi mask export`).
- **PR Reviews**: Minimum 1 peer approval; all CI gates green before merge.
- **Definition of Done (DoD)**:
  - Acceptance criteria for linked `FR-*` verified.
  - Unit/integration tests added or updated.
  - Both `en` and `id` translation keys added (`check:i18n` passes).
  - Works in Light and Dark themes with keyboard navigation.
  - Zero `clippy` warnings or `svelte-check` errors.
  - Any added/updated Rust or Frontend dependency passed the Dependency Security & Supply-Chain Integrity gate (verified official registry source, anti-typosquatting check, committed `Cargo.lock`/`pnpm-lock.yaml`, explicit approval, and clean `cargo audit`/`cargo deny` + `pnpm audit --audit-level=high` with zero Critical/High CVEs).

---

## Tasks

- DevOps tasks across `M0` & `M5`: [ROADMAP.md](../ROADMAP.md) (filter `DEVOPS` tasks: `M0-DEVOPS-01`, `M5-DEVOPS-01`).

[← Back to PRD Index](../README.md)
