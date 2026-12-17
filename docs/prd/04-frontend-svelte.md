# 04 — Frontend Architecture (Svelte 5 & SvelteKit)

| Field | Value |
| :--- | :--- |
| **Module** | `04-frontend-svelte` |
| **Version** | 0.1 |
| **Status** | Draft |
| **Owner Role** | Frontend Lead |
| **Last Updated** | 2026-12-17 |

**Purpose & Audience**: Technical blueprint for the Svelte 5 / SvelteKit SPA layer, folder organization, shared UI component contracts, Runes state management, typed Tauri IPC client, Konva canvas architecture, Paraglide i18n, and frontend performance rules. Intended for Frontend Engineers and Full-Stack Engineers.

**Related documents**: [README Index](./README.md) · [02 Features](./02-features.md) · [03 UI/UX](./03-ui-ux.md) · [05 Backend (Rust)](./05-backend-rust.md) · [07 Testing, QA & CI/CD](./07-testing-qa-cicd.md) · [ROADMAP](./ROADMAP.md)

---

## 1. Frontend Tech Stack

- **Framework**: Svelte `^5.60.2` (Runes mode: `$state`, `$derived`, `$effect`, `$props`) + SvelteKit `^2.70.4` configured as a static SPA (`@sveltejs/adapter-static`, SSR disabled).
- **Language**: TypeScript `~6.0.3` with strict `svelte-check`.
- **Styling & UI**: Tailwind CSS v4 (`@tailwindcss/vite`), `shadcn-svelte`, `bits-ui`, `tailwind-variants`, `@lucide/svelte`, `@fontsource-variable/inter`.
- **Canvas**: `konva` (`^10.14.0`) + `svelte-konva` (`^1.0.1`) for Erase Object masking and YouTube Thumbnail composition.
- **i18n**: `@inlang/paraglide-js` + `@inlang/cli`.
- **Desktop Bridge**: `@tauri-apps/api` (`^2.13.0`), `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-fs`, `@tauri-apps/plugin-opener`.

---

## 2. Target Folder Structure

Building directly on the existing `src/` directories (`lib/{components,hooks,ipc,stores,paraglide}`, `routes/{+page,settings}`):

```text
src/
├── routes/
│   ├── +layout.svelte              # App shell, theme class sync, global job event listener
│   ├── +layout.ts                  # prerender = true, ssr = false (SPA mode)
│   ├── +page.svelte                # Home catalog (existing)
│   ├── compress/+page.svelte       # Compress Image (/compress)
│   ├── remove-bg/+page.svelte      # Remove Background (/remove-bg)
│   ├── convert/+page.svelte        # Convert Format (/convert)
│   ├── enhance/+page.svelte        # Upscale Image (/enhance)
│   ├── remove-object/+page.svelte  # Erase / Remove Object (/remove-object)
│   ├── thumbnail/+page.svelte      # YouTube Thumbnail Generator (/thumbnail)
│   └── settings/+page.svelte       # Settings & Model Manager (/settings)
└── lib/
    ├── components/
    │   ├── home/                   # Existing HomeHero, HomeToolCatalog, ToolCard, etc.
    │   ├── ui/                     # Existing shadcn-svelte primitives
    │   ├── workspace/              # ToolLayout, Dropzone, BeforeAfterSlider, OptionsSidebar,
    │   │                           # JobProgress, BatchQueueList, ModelRequiredBanner
    │   ├── editor/                 # MaskEditor (Konva brush/eraser/zoom/pan/undo)
    │   ├── thumbnail/              # YouTubeUrlForm, OfficialThumbGrid, FrameCandidateStrip,
    │   │                           # ThumbnailComposer (Konva 1280x720)
    │   └── settings/               # ModelCard, ThemeSwitcher, LanguageSwitcher, HardwareStatus
    ├── ipc/
    │   ├── client.ts               # Safe invoke() wrapper mapping Rust AppError -> typed error
    │   ├── jobs.ts                 # enqueueJob, cancelJob, listJobs, getImageInfo
    │   ├── models.ts               # listModels, downloadModel, cancelDownload, deleteModel, etc.
    │   └── events.ts               # Typed Tauri listen() helpers (job://progress, model://download-progress)
    ├── stores/
    │   ├── settings.svelte.ts      # Theme, locale, output prefs (synced with Rust config)
    │   ├── jobs.svelte.ts          # Active/recent job map updated from job://progress events
    │   └── models.svelte.ts        # Model catalog status + active download percentages
    ├── types/
    │   ├── ipc.ts                  # DTOs mirroring src-tauri/src/model/*.rs
    │   └── editor.ts               # Mask stroke, history stack, thumbnail layer types
    └── paraglide/                  # Generated Paraglide output (do not edit manually)
```

---

## 3. Component Inventory

| Component | Purpose | Key Props | Used By |
| :--- | :--- | :--- | :--- |
| `ToolLayout` | Shared 3-zone workspace shell (header bar, viewport slot, options sidebar slot) | `title`, `toolRoute`, `batchCount?`, `onBack?` | All 6 tool pages |
| `Dropzone` | OS drag-and-drop & file/folder picker with extension filtering | `accept`, `multiple`, `allowFolder`, `onFilesSelected` | All 6 tool pages |
| `BeforeAfterSlider` | Split-view comparison canvas with zoom/pan & checkerboard alpha option | `beforeSrc`, `afterSrc`, `checkerboard?`, `zoom?` | Compress, Remove BG, Upscale |
| `OptionsSidebar` | Scrollable right control panel + standardized Output Folder/Suffix/Conflict & Export CTA | `outputConfig`, `disabled`, `onProcess`, `children` | All 6 tool pages |
| `JobProgress` | Non-blocking progress bar, tile/item counter, and Cancel button | `job`, `onCancel` | All 6 tool pages |
| `BatchQueueList` | Scrollable file list with per-item status badges, byte-savings diff, & Explorer reveal | `items`, `onRemoveItem`, `onReveal` | Compress, Convert, Remove BG |
| `ModelRequiredBanner` | Prompts user when a required `.onnx`/`.gguf` model is missing; 1-click download/deep link | `feature`, `requiredModelId`, `onDownloadComplete` | Remove BG, Upscale, Erase, Thumbnail |
| `MaskEditor` | Konva canvas for painting erase masks, zoom/pan, and undo/redo | `imageSrc`, `brushSize`, `mode`, `onMaskExport` | Erase Object (`/remove-object`), Remove BG (`P1`) |
| `ThumbnailComposer` | Konva `1280×720` editor for frames, templates, headlines, and subject cutout | `frameSrc`, `suggestions`, `onExport` | YouTube Thumbnail (`/thumbnail`) |
| `ModelCard` | Displays model name, size, license badge, status, Download/Delete/Set Default controls | `model`, `isDownloading`, `progress`, `onAction` | Settings (`/settings`) |
| `ThemeSwitcher` | Segmented control for `Light`, `Dark`, and `System` theme | `value`, `onChange` | Settings, Navbar quick toggle |
| `LanguageSwitcher` | Switcher for Bahasa Indonesia (`id`) and English (`en`) | `value`, `onChange` | Settings |

---

## 4. State Management (Svelte 5 Runes)

- **Settings Store (`settings.svelte.ts`)**: Hydrated on app startup via `get_settings` IPC command. Mutations optimistically update reactive `$state` and persist via `update_settings`.
- **Jobs Store (`jobs.svelte.ts`)**: Subscribes once at root `+layout.svelte` to `job://progress` events, updating an internal `$state<Record<string, JobProgressEvent>>` map and exposing `$derived` selectors per tool route.
- **Models Store (`models.svelte.ts`)**: Caches `list_models` and listens to `model://download-progress`. Provides helper `isFeatureReady(feature)` so tools know immediately whether to render `ModelRequiredBanner`.
- **Local Route State**: Transient canvas zoom, selected presets, and undo/redo stacks live inside the tool page or editor component rather than global stores.

---

## 5. Typed IPC Client Layer & Event Payloads

`src/lib/ipc/client.ts` wraps `@tauri-apps/api/core`'s `invoke` so every Rust `AppError` deserializes into a predictable `{ code, messageKey, details }` object mapped to Paraglide error messages.

### TypeScript Event Contract (`src/lib/types/ipc.ts`)

Mirrors the Rust `job://progress` event payload:

```ts
export type JobKind =
  | 'upscale'
  | 'remove_bg'
  | 'compress'
  | 'convert'
  | 'inpaint'
  | 'yt_analyze';

export type JobStatus = 'queued' | 'running' | 'completed' | 'failed' | 'cancelled';

export interface JobProgressEvent {
  job_id: string;
  kind: JobKind;
  status: JobStatus;
  progress: number; // 0.0 to 1.0
  message_key: string;
  message_params?: Record<string, string | number>;
  item_index: number;
  item_total: number;
  result?: Record<string, unknown> | null;
  error_code?: string | null;
}
```

---

## 6. Konva Editor Architecture (`MaskEditor` & `ThumbnailComposer`)

### `MaskEditor` (`/remove-object`)
- **Layer Stack**:
  1. `ImageLayer` (bottom): Active working image (original or latest inpaint pass), fitted cleanly into viewport.
  2. `MaskLayer` (middle, `opacity: 0.5`): Offscreen/Konva vector `Konva.Line` strokes drawn in magenta/red (`globalCompositeOperation: 'source-over'` for Brush, `'destination-out'` for Eraser).
  3. `UiLayer` (top): Custom brush cursor ring reflecting current scaled radius (`brushSize * stageScale`).
- **Source-Resolution Mask Export**: To guarantee 1:1 pixel alignment regardless of viewport zoom or Windows DPI scaling (`devicePixelRatio`), `exportMask()` clones `MaskLayer` onto an offscreen canvas sized to `(sourceWidth, sourceHeight)` with `pixelRatio: 1` and exports a clean binary PNG mask (`0` = keep, `255` = erase) via IPC/temp file.
- **Undo / Redo Stack**: Stores immutable snapshots of stroke arrays AND completed inpaint pass image paths so `Ctrl+Z` / `Ctrl+Y` spans both drawing and multi-pass AI erasures.

### `ThumbnailComposer` (`/thumbnail`)
- Fixed logical stage dimensions `1280×720` scaled visually to fit the viewport (`scaleX = scaleY`).
- Supports background frame layer, optional cutout subject layer (via Remove BG), text/pill layers with stroke + shadow, and exports at `pixelRatio = 1280 / stageDisplayWidth` so output is always exact `1280×720`.

---

## 7. i18n with Paraglide (`en` & `id`)

- **Config Update**: Update `project.inlang/settings.json` from `locales: ["en", "es"]` to `locales: ["en", "id"]` (with `baseLocale: "en"`). Remove legacy `es` message artifacts.
- **Message Namespaces** (`pathPattern` in `project.inlang/settings.json`):
  - `./languages/{locale}/home.json` *(existing)*
  - `./languages/{locale}/settings.json` *(existing)*
  - `./languages/{locale}/common.json` *(shared buttons, dropzone, output settings, units)*
  - `./languages/{locale}/tools.json` *(all 6 tool pages & options)*
  - `./languages/{locale}/errors.json` *(mapped backend `error_code` messages)*
- **Runtime Switching**: Store user locale in Rust config; on first launch check OS locale (`id*` → `id`, else `en`). Call Paraglide `setLocale(locale)` cleanly without full page reload.
- **Validation**: CI runs `pnpm check:i18n` and `pnpm lint:i18n` to block missing keys or hardcoded strings.

---

## 8. Theme Implementation

- Supports `'light' | 'dark' | 'system'`.
- On startup and on `Settings` change, a helper resolves `'system'` via `window.matchMedia('(prefers-color-scheme: dark)')` and toggles the `dark` class on `document.documentElement` (and synchronizes Tauri window theme if supported).
- Subscribe to `matchMedia` `change` events while mode is `'system'`.

---

## 9. Frontend Performance Rules

1. **Zero Pixel Crunching in JS**: Never decode, compress, resize, or run ONNX/WASM inference inside the Svelte webview. All heavy computation stays in Rust.
2. **Asset Protocol Previews**: Display local input/output images via Tauri `convertFileSrc(path)` rather than serializing multi-megabyte Base64 strings across IPC.
3. **Downscaled Interactive Previews**: For very large images (`> 4K`), Rust generates a lightweight temp preview (max `1920px` longest edge) for the UI slider while processing runs on full-res files on disk.
4. **Throttled Progress Updates**: Batch rapid Rust `job://progress` events or throttle slider drags via `requestAnimationFrame`.

---

## 10. Coding Conventions

- Use TypeScript strict typing; avoid `any` in IPC payloads.
- Use Svelte 5 Runes (`$state`, `$derived`, `$props`) consistently—do not mix legacy Svelte 4 `writable` stores with new Runes modules.
- Filename conventions: `PascalCase.svelte` for components, `kebab-case` for route folders, `camelCase.ts` / `*.svelte.ts` for utilities and Rune stores.
- Every PR must pass `pnpm lint`, `pnpm check` (`svelte-check`), `pnpm check:i18n`, and `pnpm lint:i18n`.

---

## Tasks

- Frontend tasks across `M0`–`M5`: [ROADMAP.md](./ROADMAP.md) (filter `FE` area tasks: `M0-FE-01`..`M0-FE-05`, `M1-FE-01`..`M1-FE-02`, `M2-FE-01`..`M2-FE-02`, `M3-FE-01`..`M3-FE-02`, `M4-FE-01`..`M4-FE-02`, `M5-FE-01`).

[← Back to index](./README.md)
