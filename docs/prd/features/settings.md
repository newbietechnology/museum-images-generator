# Feature: Settings & Model Manager (`FR-SET` — `/settings`)

| Field | Value |
| :--- | :--- |
| **Domain** | `features/` · [PRD Index](../README.md) |
| **Requirement Scope** | `FR-SET-01` – `FR-SET-07` |
| **Route** | `/settings` |
| **Category** | System |
| **Batch Support** | N/A (supports concurrent/queued model downloads) |

**Related docs**: [Screen Specs](../ui/screen-specs.md) · [Frontend i18n & Theming](../frontend/i18n-and-theming.md) · [Sidecars, Storage & Security](../backend/sidecars-storage-security.md) · [Model Catalog & Licensing](../model/catalog-and-licensing.md) · [ROADMAP](../ROADMAP.md)

---

## Summary
Central configuration hub for downloading, verifying, and managing local AI models, selecting hardware execution providers (DirectML/CPU), switching themes (`Light`/`Dark`/`System`), switching languages (`id`/`en`), and configuring output/cache preferences.

## Core Functionality
- Manages the full lifecycle of local `.onnx` and `.gguf` models (download with resume, SHA-256 verification, delete, set active default).
- Detects CPU/GPU capabilities and configures ONNX Runtime Execution Provider (`Auto`, `DirectML`, `CPU`).
- Persists theme (`Light`/`Dark`/`System`), language (`id`/`en`), default output folder, naming suffixes, and max concurrent jobs.
- Provides cache/temp cleanup, `yt-dlp` sidecar updates, and third-party license disclosures.

## Inputs & Outputs
- **Inputs**: User preferences, model downloads, optional local model imports (`P1`)
- **Outputs**: Persisted `settings.json` in `app_config_dir`, verified models in model storage directory

## User Flow
1. User navigates to `/settings` from Navbar (or via "Download Model" deep link from any AI tool).
2. User browses tabs (`Models`, `Appearance`, `Language`, `General`, `About`).
3. In `Models`, user downloads/deletes models or switches Execution Provider; changes save immediately to Rust config store.

## Functional Requirements

| ID | Priority | Requirement | Acceptance Criteria |
| :--- | :--- | :--- | :--- |
| `FR-SET-01` | P0 | **AI Model Manager**: List all supported models grouped by feature showing name, description, disk size, license, status (`Not Installed`, `Downloading (XX%)`, `Installed`, `Update Available`), and whether it is the active default for that feature. | User can download (with pause/resume & cancel), verify **SHA-256** checksum automatically upon completion, delete to reclaim disk space, and set active default per feature. |
| `FR-SET-02` | P1 | **Import Local Model File**: Allow offline/air-gapped users to import a compatible `.onnx` or `.gguf` file from disk into the Model Manager directory. | Validates file extension/header and registers model under the chosen feature slot. |
| `FR-SET-03` | P0 | **Storage & Hardware Execution Settings**: Show total model disk usage, custom model storage folder selector, detected CPU/GPU info, and Execution Provider selector (`Auto`, `DirectML (GPU)`, `CPU Only`). | Changing storage folder moves or re-indexes models safely; switching to `CPU Only` bypasses GPU driver issues on the next inference job. |
| `FR-SET-04` | P0 | **Theme Switcher**: Switch between `Light`, `Dark`, and `System` (OS preference) themes, persisted across restarts. | Theme applies instantaneously without page reload across all pages and Konva canvas chrome. |
| `FR-SET-05` | P0 | **Language Switcher (`id` / `en`)**: Switch UI language between Bahasa Indonesia (`id`) and English (`en`) via Paraglide i18n. Default on first launch matches OS locale (if `id`, else `en`), persisted across restarts. | Replacing `es` with `id` in `project.inlang/settings.json`; 100% of UI labels, errors, and dialogs translate without reload. |
| `FR-SET-06` | P0 | **General App Preferences**: Configure default output directory, default filename suffix pattern, max concurrent jobs (1–4), Clear Temp/Cache button, `yt-dlp` sidecar updater, and About/Version + Third-Party Licenses viewer. | Settings persist via JSON config in Tauri `app_config_dir`. |
| `FR-SET-07` | P1 | **App Auto-Updater**: Check for application updates from Settings using `tauri-plugin-updater`. | Displays release notes and downloads/installs signed updates cleanly. |

## Edge Cases & Error Handling
- **SHA-256 checksum mismatch after download**: Deletes corrupted partial/downloaded file immediately, marks failed (`ERR_MODEL_CHECKSUM`), and offers Retry.
- **Insufficient disk space before model download**: Checks available space on target drive before starting download and warns if free space `< 1.2x model_size`.
- **Deleting a model while a job is using it**: Prevents deletion with clear warning ("Model is currently in use by an active job").
- **Moving model folder across drives**: Copies and verifies files before removing old directory; preserves config atomically.

## Dependencies
- **Frontend**: `routes/settings/+page.svelte`, `ModelCard`, `ThemeSwitcher`, `LanguageSwitcher` ([Components Inventory](../frontend/components-inventory.md), [i18n & Theming](../frontend/i18n-and-theming.md))
- **Backend & AI**: `services/model_manager.rs`, `services/config_store.rs` ([Sidecars, Storage & Security](../backend/sidecars-storage-security.md)), Model Manifest Schema ([Model Catalog & Licensing](../model/catalog-and-licensing.md))

[← Back to PRD Index](../README.md)
