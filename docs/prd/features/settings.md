# Feature: Settings & Model Manager (`FR-SET` — `/settings`)

| Field | Value |
| :--- | :--- |
| **Domain** | `features/` · [PRD Index](../README.md) |
| **Requirement Scope** | `FR-SET-01` – `FR-SET-09` |
| **Route** | `/settings` |
| **Category** | System |
| **Batch Support** | N/A (supports concurrent/queued model downloads) |

**Related docs**: [Screen Specs](../ui/screen-specs.md) · [Frontend i18n & Theming](../frontend/i18n-and-theming.md) · [Sidecars, Storage & Security](../backend/sidecars-storage-security.md) · [Model Catalog & Licensing](../model/catalog-and-licensing.md) · [ROADMAP](../ROADMAP.md)

---

## Summary
Central 5-tab configuration hub (`General`, `Hardware`, `Runtime`, `Model`, `About`) for inspecting host CPU/Memory/GPU hardware capabilities, downloading and managing SHA-256-verified third-party local AI runtime extension packs (`CPU`/`ROCm`/`Vulkan`/`CUDA` `llama.cpp`), browsing and downloading local AI models into the canonical `model_storage_dir`, switching themes (`Light`/`Dark`/`System`) and languages (`id`/`en`), and configuring general output/cache preferences.

## Core Functionality
- **Tab 1 — `General`**: Persists theme (`Light`/`Dark`/`System`), language (`id`/`en`), font size (`sm`/`md`/`lg`), default output folder, naming suffixes, and `yt-dlp` sidecar updates.
- **Tab 2 — `Hardware`**: Displays live host hardware diagnostics — CPU card (compatibility badge `✓ Compatible`, processor `Name`, `Architecture` + SIMD badges `x86_64`, `AVX`, `AVX2`), Memory Capacity card (total `RAM` and `VRAM`), GPU card (detected GPU name(s) and hardware acceleration status), and ONNX **Execution Provider** selector (`Auto`, `DirectML (GPU)`, `CPU Only`) with default reset.
- **Tab 3 — `Runtime`**: Configures execution concurrency (`Max Concurrent Jobs`, `1–4`), temporary storage cleanup (`Temporary Cache` / `Clear Cache & Temp Files`), active local AI runtime selection (e.g., `GGUF` → `ROCm llama.cpp (Windows)`), `Auto-update selected Runtime Extension Packs` toggle, `Runtime updates channel` (`Stable` / `Beta` + `Check for updates`), and searchable/filterable (`Compatible only`, `All types`) third-party downloadable runtime cards (`CPU llama.cpp`, `ROCm llama.cpp`, `Vulkan llama.cpp`, `CUDA llama.cpp`) showing version (`old → new`), description, release notes, compatibility status (`Latest version` / `Non Compatible`), size, and `Download` / `Update` actions.
- **Tab 4 — `Model`**: Upgrades **AI Provider / Local Models** with: (1) a **Model Storage Directory** selector showing the active path and a **Change Folder** button (locking `model_storage_dir` in `settings.json` as the single canonical base path for storing and loading AI models during rendering); (2) **Model Performance (`Quality Tier`)** preset selection (`Eco`, `Balanced`, `Ultra High`); and (3) a searchable, category-filtered, **5-per-page paginated** catalog of app-provided `.onnx` and `.gguf` models (showing a `Showing X–Y of Z models` summary, resetting to page 1 on search/category changes, and hiding pagination when `<= 5` models match) where each card displays installed status, size, license, active default, live download progress, and a **hardware recommendation** (`Recommended: GPU ({vram}+ GB VRAM)` or `Recommended: CPU only ({cores}+ cores)` derived from model feature, size, and `min_ram_mb`).
- **Tab 5 — `About`**: Displays app version, third-party open-source/model/LGPL license disclosures, and optional auto-updater (`P1`).

## Inputs & Outputs
- **Inputs**: User preferences, runtime extension pack downloads/updates, model downloads, custom `model_storage_dir` folder selection, optional local model imports (`P1`)
- **Outputs**: Persisted `$APPCONFIG/settings.json` (with canonical `model_storage_dir` and active runtime config), SHA-256-verified runtime packs in `$APPDATA/runtimes/`, and SHA-256-verified models in `model_storage_dir`

## User Flow
1. User navigates to `/settings` from Navbar (or via "Open Model Settings" deep link `/settings#models` from any AI tool).
2. User switches between the **5 tabs** (`General`, `Hardware`, `Runtime`, `Model`, `About`).
3. In `Hardware`, user reviews CPU compatibility/SIMD badges, RAM/VRAM capacity, and detected GPU acceleration status.
4. In `Runtime`, user picks an active runtime pack, selects `Stable`/`Beta` update channel, checks for updates, and downloads/updates compatible third-party runtime packs (verified by SHA-256 before execution).
5. In `Model`, user configures `model_storage_dir` via **Change Folder**, chooses a **Model Performance (`Quality Tier`)** preset (`Eco`/`Balanced`/`Ultra High`), and browses the paginated local AI model catalog (checking each card's GPU VRAM or CPU core recommendation) to download/select models; changes persist immediately.

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-SET-01` | P0 | **AI Model Manager (`Model` Tab)**: Upgrade **AI Provider / Local Models** so users can search, filter by feature category, and browse a **5-per-page paginated** list of app-provided models showing name, description, disk size, license, hardware recommendation (`GPU ({vram}+ GB VRAM)` or `CPU only ({cores}+ cores)`), status (`Not Installed`, `Downloading (XX%)`, `Verifying SHA-256…`, `Installed`, `Update Available`), and active default slot. | User can browse across pages (with `Showing X–Y of Z models` summary, auto-reset to page 1 on filter/search change, and pagination hidden when `<= 5` matches), inspect GPU/CPU hardware recommendations per card, download (with pause/resume, cancel & progress readout), verify **SHA-256** checksum automatically upon completion, delete to reclaim disk space, and set active default per feature. |
| `FR-SET-02` | P1 | **Import Local Model File**: Allow offline/air-gapped users to import a compatible `.onnx` or `.gguf` file from disk into `model_storage_dir`. | Validates file extension/header and registers model under the chosen feature slot inside `model_storage_dir`. |
| `FR-SET-03` | P0 | **Canonical Model Storage Directory, Execution Provider & Performance Profile**: Display the active **Model Storage Directory** path with a **Change Folder** button and total model disk usage in the `Model` tab, configure ONNX Execution Provider (`Auto`, `DirectML (GPU)`, `CPU Only`) in the `Hardware` tab, and configure **Model Performance (`Quality Tier`)** (`eco` / `balanced` [default] / `ultra`) in the `Model` tab. Lock `model_storage_dir` in `$APPCONFIG/settings.json` as the single canonical base path used for both storing downloaded models and loading models during AI rendering. | Changing folder migrates or re-indexes models safely and updates `model_storage_dir` atomically in `settings.json`; all AI pipelines (`ort_runtime`, `vlm_runtime`, `model_manager`) resolve model files strictly relative to `model_storage_dir`; switching to `CPU Only` or changing `performance_profile` unloads stale sessions, resets DirectML health state, and applies profile thread/cache/tile budgets on the next inference job. |
| `FR-SET-04` | P0 | **Theme Switcher**: Switch between `Light`, `Dark`, and `System` (OS preference) themes, persisted across restarts. | Theme applies instantaneously without page reload across all pages and Konva canvas chrome. |
| `FR-SET-05` | P0 | **Language Switcher (`id` / `en`)**: Switch UI language between Bahasa Indonesia (`id`) and English (`en`) via Paraglide i18n. Default on first launch matches OS locale (if `id`, else `en`), persisted across restarts. | Replacing `es` with `id` in `project.inlang/settings.json`; 100% of UI labels, errors, and dialogs translate without reload. |
| `FR-SET-06` | P0 | **General App Preferences (`General` & `About` Tabs)**: Configure default output directory, default filename suffix pattern, `yt-dlp` sidecar updater, and About/Version + Third-Party Licenses viewer. | Settings persist via atomic JSON config in Tauri `app_config_dir` (`$APPCONFIG/settings.json`). |
| `FR-SET-07` | P1 | **App Auto-Updater**: Check for application updates from Settings using `tauri-plugin-updater`. | Displays release notes and downloads/installs signed updates cleanly. |
| `FR-SET-08` | P0 | **Hardware Diagnostics (`Hardware` Tab)**: Render three dedicated diagnostic cards powered by Rust host inspection & `GPU survey`: (1) **CPU** card showing compatibility badge (`✓ Compatible`), processor `Name`, `Architecture`, and SIMD badges (`x86_64`, `AVX`, `AVX2`); (2) **Memory Capacity** card showing total `RAM` and `VRAM`; (3) **GPU** card showing detected GPU name(s) and hardware acceleration status. | `get_hardware_info` accurately reports CPU name, architecture, SIMD feature flags, total RAM/VRAM, and GPU acceleration readiness offline without external telemetry; incompatible CPUs/GPUs display clear non-blocking guidance. |
| `FR-SET-09` | P0 | **Runtime Controls, Extension Packs & Update Channels (`Runtime` Tab)**: Provide **Max Concurrent Jobs** (`1–4`, persisted in `$APPCONFIG/settings.json`), **Temporary Cache** cleanup (`Clear Cache & Temp Files` via `clear_cache`), **Runtime Selections** (active runtime dropdown e.g. `GGUF` → `ROCm llama.cpp (Windows)`, `Auto-update selected Runtime Extension Packs` toggle, and `Runtime updates channel` selector `Stable` / `Beta` + `Check for updates`), and **Engines & Frameworks** catalog with search bar, filters (`Compatible only`, `All types`), and downloadable third-party engine cards (`CPU llama.cpp`, `ROCm llama.cpp`, `Vulkan llama.cpp`, `CUDA llama.cpp`) showing version transition (`old → new`), description, release notes, compatibility status (`Latest version` / `Non Compatible`), archive size, and `Download` / `Update` action. | Concurrency persists atomically in `settings.json`, cache cleanup frees `$APPCACHE` files and reports freed size; downloads stream resumably to `.part`, pass mandatory **SHA-256** verification against the signed/pinned runtime manifest before extraction or execution, reject incompatible packs clearly (`Non Compatible`), and persist active runtime + channel choices in `$APPCONFIG/settings.json`. |

## Edge Cases & Error Handling
- **SHA-256 checksum mismatch after model or runtime download**: Deletes corrupted partial/downloaded file immediately, marks failed (`ErrModelChecksum`), never executes unverified runtime binaries, and offers Retry.
- **Insufficient disk space before model or runtime download**: Checks available space on target drive before starting download and warns (`ErrDiskSpace`) if free space `< 1.2x` artifact size.
- **Deleting a model or runtime while a job is using it**: Prevents deletion with clear warning ("Currently in use by an active job").
- **Moving `model_storage_dir` across drives**: Copies and verifies files before removing old directory; updates `model_storage_dir` in `settings.json` atomically so rendering lookups never read a stale path.
- **Incompatible GPU runtime selected (e.g., CUDA on AMD or ROCm on NVIDIA)**: `GPU survey` flags the engine card as `Non Compatible`, hides it when `Compatible only` filter is active, and falls back safely to `CPU llama.cpp` / `DirectML` → `CPU` if activation fails.

## Dependencies
- **Frontend**: `routes/settings/+page.svelte` (5 tabs: `General`, `Hardware`, `Runtime`, `Model`, `About`), `SettingsHardwareTab`, `SettingsRuntimeTab`, `SettingsModelTab`, `RuntimeCard`, `ModelStorageSelector`, `ModelCard`, `ThemeSwitcher`, `LanguageSwitcher` ([Components Inventory](../frontend/components-inventory.md), [i18n & Theming](../frontend/i18n-and-theming.md))
- **Backend & AI**: `services/model_manager/{mod.rs, manifest.rs, download.rs}` (shared platform layer using 3-tier manifest resolution: embedded `src-tauri/resources/model_manifest.json` fallback → `$APPDATA/models/manifest_cache.json` → public raw GitHub `main` sync), `services/runtime_manager.rs`, `services/config_store.rs` ([Sidecars, Storage & Security](../backend/sidecars-storage-security.md)), Model Manifest Schema ([Model Catalog & Licensing](../model/catalog-and-licensing.md))

[← Back to PRD Index](../README.md)
