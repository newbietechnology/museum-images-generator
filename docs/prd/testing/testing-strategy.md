# Testing: Strategy, Automated Suites, Benchmarks & i18n Gates

| Field | Value |
| :--- | :--- |
| **Domain** | `testing/` · [PRD Index](../README.md) |
| **Scope** | Test pyramid, Rust unit & golden-image integration tests, Vitest component tests, WebdriverIO E2E, Criterion benchmarks, and Paraglide i18n checks |

**Related docs**: [QA Matrix & Release Checklist](./qa-checklist.md) · [CI/CD Pipeline & DoD](./cicd-pipeline.md) · [Product Overview](../product-overview.md) · [Backend Image Pipeline](../backend/image-pipeline.md) · [AI Hardware & Budgets](../model/hardware-and-budgets.md)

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

> **Dedicated Test Directory Rule**: Never co-locate tests with production code. All frontend tests live in `src/tests/` (never in `src/lib/`, `src/routes/`, or a repository-root `tests/`), and all Rust unit & integration tests live in `src-tauri/tests/` (zero inline `#[cfg(test)]` modules inside `src-tauri/src/`).

### Rust Unit & Integration Tests (`src-tauri/tests/`, `cargo test`)
- **Dedicated Test Suites (`src-tauri/tests/*.rs`)**: Pure helpers in `src-tauri/src/utils/`, output filename conflict resolution (`Auto-rename (1)`), EXIF stripping verification, model manifest JSON parsing & SHA-256 checksum validation, `CancellationToken` state transitions, `JobQueue` concurrency/progress, and `AppError`/`HardwareInfo` serialization—importing the library crate (`museum_image_generator_lib`).
- **Golden-Image Integration Tests (`src-tauri/tests/fixtures/`)**:
  - Store small canonical test images (`sample_rgb.jpg`, `sample_alpha.png`, `sample_anim.gif`, `sample_cmyk.jpg`, `sample_webp.webp`, `sample_avif.avif`, `sample.bmp`, `sample.tiff`, `sample.ico`).
  - **Format Round-Trip Matrix**: Verify all 8 supported input formats decode and convert cleanly to all 8 target formats (`FR-CNV-01`), including multi-size `.ico` header checks and alpha-to-JPEG fill verification.
  - **AI Pipeline Smoke Tests**: Run `ort_runtime` inference on tiny fixture images (cached in CI or mocked in PRs, full weights in nightly/manual benchmark runs).

### Frontend Unit & Component Tests (`src/tests/`, `Vitest`)
- **Test Harness (`src/tests/setup.ts`, `src/tests/tauri-mocks.ts`)**: `vitest`, `@testing-library/svelte`, and `jsdom` mocking `@tauri-apps/api/core` (`invoke`) and `@tauri-apps/api/event` (`listen`).
- **Structure**: Mirror `src/` paths inside `src/tests/` (e.g., `src/tests/lib/utils/format.test.ts`, `src/tests/lib/hooks/useShortcuts.test.ts`, `src/tests/lib/components/home/HomeToolCatalog.test.ts`).
- **Coverage Targets**:
  - Pure reusable helpers (`src/lib/utils/*.ts` tested under `src/tests/lib/utils/`).
  - Reusable route UI hooks/composables (`src/lib/hooks/*.svelte.ts` tested under `src/tests/lib/hooks/`).
  - Runes stores (`settings.svelte.ts`, `jobs.svelte.ts`, `models.svelte.ts`).
  - Shared UI and route-scoped component blocks (`src/lib/components/<route-name>/<ComponentName>.svelte`, plus `BeforeAfterSlider`, `Dropzone` extension filter, `JobProgress`, `ModelRequiredBanner`, `ThemeSwitcher`, `LanguageSwitcher`).

---

## 3. End-to-End (E2E) & Benchmarks

### E2E & FE↔BE Integration Automation (`WebdriverIO` + `tauri-driver`)
- **Location & Commands**: Specs live in `e2e/specs/*.e2e.ts` with configuration in root `wdio.conf.ts` and `e2e/tsconfig.json`. Run via `pnpm test:e2e` (or `pnpm test:e2e:build` to rebuild the debug Tauri binary first).
- **Windows Prerequisites**: `tauri-driver` (`cargo install tauri-driver --locked`) and `msedgedriver.exe` matching the installed Edge WebView2 version on `PATH` (or via `MSEDGEDRIVER_PATH`).
- Executed on `windows-latest` / Windows QA runner against the compiled desktop binary for critical P0 flows:
  1. **M0 Baseline (`e2e/specs/m0-exit-criteria.e2e.ts`)**: App boots, Home catalog loads, language switches `en ↔ id`, theme switches `light ↔ dark ↔ system` with true restart persistence (`browser.reloadSession()`), and mock background job runs end-to-end with live `job://progress` updates and instant cancellation.
  2. **M1–M5 Regression (`M5-QA-02`)**: Compress single image → verify output file created + byte reduction displayed; batch convert 5 fixture images with subfolder preservation; Settings → check Model Manager list renders & output folder updates.

### Performance Benchmarks (`criterion`)
- Rust `criterion` benchmarks under `src-tauri/benches/` tracking KPI targets from [Product Overview](../product-overview.md) and [AI Hardware & Budgets](../model/hardware-and-budgets.md):
  - Reference mid-range Windows hardware: **4-core/8-thread CPU, 8–16 GB RAM** (both CPU-only and DirectML GPU runs recorded).

---

## 4. i18n Validation Gates

Run automatically on every PR:
- `pnpm check:i18n` (`inlang check --project ./project.inlang`): Fails if any key exists in `en` without a matching `id` translation or vice versa.
- `pnpm lint:i18n` (`eslint --config ./eslint.paraglide.config.mjs .`): Catches hardcoded UI strings in `.svelte` files.

[← Back to PRD Index](../README.md)
