# 07 — Testing, QA Matrix & CI/CD

| Field | Value |
| :--- | :--- |
| **Module** | `07-testing-qa-cicd` |
| **Version** | 0.1 |
| **Status** | Draft |
| **Owner Role** | QA & DevOps Lead |
| **Last Updated** | 2026-12-17 |

**Purpose & Audience**: Establishes the multi-layer testing pyramid, golden-image integration tests, Windows E2E automation, Criterion performance benchmarks, manual hardware/locale QA matrix, GitHub Actions CI/CD pipelines, Definition of Done, and v1.0 release checklist. Intended for QA, DevOps, Frontend, and Rust Engineers.

**Related documents**: [README Index](./README.md) · [02 Features](./02-features.md) · [04 Frontend (Svelte)](./04-frontend-svelte.md) · [05 Backend (Rust)](./05-backend-rust.md) · [06 AI Models](./06-ai-models.md) · [ROADMAP](./ROADMAP.md)

---

## 1. Test Strategy Pyramid

```mermaid
flowchart TD
    E2E["E2E Tests (WebdriverIO + tauri-driver on Windows): Critical User Journeys"]
    INT["Integration Tests (cargo test --test *): Golden-Image Round-Trips & Job Queue"]
    UNIT["Unit Tests: Rust Codecs/Naming/Manifest + Vitest Svelte Stores & Components"]
    STATIC["Static Gates: ESLint, svelte-check, Paraglide check:i18n, cargo fmt & clippy"]

    STATIC --> UNIT
    UNIT --> INT
    INT --> E2E
```

---

## 2. Unit & Integration Testing

### Rust Unit & Integration Tests (`cargo test`)
- **Unit Tests**: Output filename conflict resolution (`Auto-rename (1)`), EXIF stripping verification, model manifest JSON parsing & SHA-256 checksum validation, `CancellationToken` state transitions, and `AppError` serialization.
- **Golden-Image Integration Tests (`src-tauri/tests/fixtures/`)**:
  - Store small canonical test images (`sample_rgb.jpg`, `sample_alpha.png`, `sample_anim.gif`, `sample_cmyk.jpg`, `sample_webp.webp`, `sample_avif.avif`, `sample.bmp`, `sample.tiff`, `sample.ico`).
  - **Format Round-Trip Matrix**: Verify all 8 supported input formats decode and convert cleanly to all 8 target formats (`FR-CNV-01`), including multi-size `.ico` header checks and alpha-to-JPEG fill verification.
  - **AI Pipeline Smoke Tests**: Run `ort_runtime` inference on tiny fixture images (cached in CI or mocked in PRs, full weights in nightly/manual benchmark runs).

### Frontend Unit & Component Tests (`Vitest`)
- **New `devDependencies` to add**: `vitest`, `@testing-library/svelte`, `jsdom` (mocking `@tauri-apps/api/core` `invoke` and `listen`).
- **Coverage Targets**:
  - Runes stores (`settings.svelte.ts`, `jobs.svelte.ts`, `models.svelte.ts`).
  - Pure UI components (`BeforeAfterSlider`, `Dropzone` extension filter, `JobProgress`, `ModelRequiredBanner`, `ThemeSwitcher`, `LanguageSwitcher`).

---

## 3. End-to-End (E2E) & Benchmarks

### E2E Automation (`WebdriverIO` + `tauri-driver`)
- Executed on `windows-latest` / Windows QA runner against built binary for critical P0 flows:
  1. App boots, Home catalog loads, language switches `en ↔ id`, theme switches `light ↔ dark`.
  2. Compress single image → verify output file created + byte reduction displayed.
  3. Batch convert 5 fixture images with subfolder preservation.
  4. Settings → check Model Manager list renders & output folder updates.

### Performance Benchmarks (`criterion`)
- Rust `criterion` benchmarks under `src-tauri/benches/` tracking KPI targets from [01 Product Overview](./01-product-overview.md) and [06 AI Models](./06-ai-models.md):
  - Reference mid-range Windows hardware: **4-core/8-thread CPU, 8–16 GB RAM** (both CPU-only and DirectML GPU runs recorded).

---

## 4. i18n Validation Gates

Run automatically on every PR:
- `pnpm check:i18n` (`inlang check --project ./project.inlang`): Fails if any key exists in `en` without a matching `id` translation or vice versa.
- `pnpm lint:i18n` (`eslint --config ./eslint.paraglide.config.mjs .`): Catches hardcoded UI strings in `.svelte` files.

---

## 5. Manual QA Matrix (Pre-Release M5)

| Dimension | Coverage Matrix |
| :--- | :--- |
| **OS Versions** | Windows 10 (22H2 x64), Windows 11 (23H2/24H2 x64) |
| **GPU / Hardware** | Intel Integrated (Iris Xe/UHD), AMD Radeon, NVIDIA GeForce (DirectML), + forced CPU-only on 8 GB RAM |
| **DPI Scaling** | `100%`, `125%`, `150%` (specifically verifying Konva `MaskEditor` & `ThumbnailComposer` 1:1 exports) |
| **Network States** | Airplane mode / Offline (all tools except `/thumbnail` + Model downloads); mid-download disconnect & resume |
| **Locales & Themes** | `en` + Light, `en` + Dark, `id` + Light, `id` + Dark (check layout overflow on longer Indonesian strings) |

---

## 6. CI/CD Pipelines (GitHub Actions)

| Workflow File | Trigger | Jobs & Checks |
| :--- | :--- | :--- |
| `.github/workflows/ci.yml` | Pull Request & push to `main` | `pnpm install --frozen-lockfile`, `pnpm lint`, `pnpm check`, `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm test` (Vitest), `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` |
| `.github/workflows/build.yml` | Merge to `main` / nightly | `windows-latest` full `pnpm tauri build` (`NSIS` & `MSI`), uploads build artifacts, **asserts installer size `< 40 MB`** |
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
      - run: cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
      - run: cargo test --manifest-path src-tauri/Cargo.toml
```

---

## 7. Branching, PR Conventions & Definition of Done

- **Branching**: Trunk-based (`main` always releasable; short-lived feature branches `feat/<topic>`, `fix/<topic>`).
- **Commits**: Conventional Commits (`feat(compress): add mozjpeg quality preset`, `fix(erase): align high-dpi mask export`).
- **PR Reviews**: Minimum 1 peer approval; all CI gates green before merge.
- **Definition of Done (DoD)**:
  - Acceptance criteria for linked `FR-*` verified.
  - Unit/integration tests added or updated.
  - Both `en` and `id` translation keys added (`check:i18n` passes).
  - Works in Light and Dark themes with keyboard navigation.
  - Zero `clippy` warnings or `svelte-check` errors.

---

## 8. v1.0 Release Checklist

- [ ] All P0 `FR-*` acceptance criteria verified in M5 QA pass.
- [ ] Windows `.msi` and `.exe` (NSIS) installers build cleanly and size `< 40 MB`.
- [ ] Installer signed with valid Windows code-signing certificate (SmartScreen check passed).
- [ ] Offline test passed for Compress, Convert, Remove BG, Upscale, Erase, and Settings.
- [ ] `BiRefNet-lite`, `realesr-general-x4v3`, `MI-GAN`, `YuNet`, `SmolVLM-500M` download & SHA-256 verification tested against live CDN/HuggingFace URLs.
- [ ] LGPL `ffmpeg` notice & third-party licenses visible in Settings → About.
- [ ] Crash-free rate `>= 99%` across 10–15 beta testers.

---

## Tasks

- QA & DevOps tasks across `M0`–`M5`: [ROADMAP.md](./ROADMAP.md) (filter `QA` and `DEVOPS` tasks: `M0-DEVOPS-01`, `M0-QA-01`, `M1-QA-01`..`M1-QA-02`, `M2-QA-01`, `M3-QA-01`, `M4-QA-01`, `M5-DEVOPS-01`, `M5-QA-01`..`M5-QA-04`).

[← Back to index](./README.md)
