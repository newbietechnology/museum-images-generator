# Frontend: Tech Stack, Folder Structure, Performance & Conventions

| Field | Value |
| :--- | :--- |
| **Domain** | `frontend/` · [PRD Index](../README.md) |
| **Scope** | Svelte 5 / SvelteKit SPA stack, target `src/` folder tree, webview performance rules, and coding conventions |

**Related docs**: [Components Inventory](./components-inventory.md) · [State & IPC](./state-and-ipc.md) · [i18n & Theming](./i18n-and-theming.md) · [Paper MCP Workflow](../ui/paper-mcp-workflow.md) · [Architecture Plan](../../ARCHITECTURE.md)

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

Building directly on the existing `src/` directories (`lib/{components,hooks,ipc,stores,types,utils,paraglide}`, `lib/utils.ts`, `routes/{+page,settings}`):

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
    │   ├── home/                   # Route-scoped home blocks: HomeHero, HomeToolCatalog, ToolCard, etc.
    │   ├── ui/                     # Existing shadcn-svelte primitives
    │   ├── workspace/              # ToolLayout, Dropzone, BeforeAfterSlider, OptionsSidebar,
    │   │                           # JobProgress, BatchQueueList, ModelRequiredBanner
    │   ├── editor/                 # MaskEditor (Konva brush/eraser/zoom/pan/undo)
    │   ├── thumbnail/              # Route-scoped /thumbnail blocks (Paper order): ThumbnailStepper, StepUrlInput,
    │   │                           # StepCustomFace, StepInstructions, StepAnalyzing, ThumbnailResultGrid, ThumbnailComposer
    │   ├── settings/               # Route-scoped /settings blocks: ModelCard, ThemeSwitcher, LanguageSwitcher, HardwareStatus
    │   └── <route-name>/           # Focused, reusable UI section blocks decomposed from src/routes/<route-name>/+page.svelte
    ├── hooks/                      # Reusable route UI hooks/composables (*.svelte.ts Runes; never inline in src/routes/)
    │   ├── useShortcuts.svelte.ts  # Global/route keyboard shortcuts (Ctrl+O, Ctrl+S, Ctrl+Z/Y, Esc)
    │   ├── useDropzone.svelte.ts   # Tauri native file-drop reactive hook
    │   └── useSystemTheme.svelte.ts # OS prefers-color-scheme reactive listener
    ├── ipc/
    │   ├── client.ts               # Safe invoke() wrapper mapping Rust AppError -> typed error
    │   ├── jobs.ts                 # enqueueJob, cancelJob, listJobs, getImageInfo
    │   ├── models.ts               # listModels, downloadModel, cancelDownload, deleteModel, etc.
    │   └── events.ts               # Typed Tauri listen() helpers (job://progress, model://download-progress)
    ├── stores/
    │   ├── settings.svelte.ts      # Theme, locale, output prefs (synced with Rust config)
    │   ├── jobs.svelte.ts          # Active/recent job map updated from job://progress events
    │   └── models.svelte.ts        # Model catalog status + active download percentages
    ├── types/                      # Mandatory centralized TS interfaces, domain types & Rust-mirroring DTOs
    │   ├── ipc.ts                  # DTOs mirroring src-tauri/src/model/*.rs & features/*/dto.rs (never duplicated inline)
    │   ├── models.ts               # Model & runtime catalog types
    │   ├── settings.ts             # Settings & hardware info types
    │   └── editor.ts               # Mask stroke, history stack, thumbnail layer types
    ├── utils.ts                    # shadcn-svelte cn() & element-type shim only (do not add domain helpers)
    ├── utils/                      # Pure stateless helpers reused by 2+ files (explicit imports; no index.ts)
    │   ├── format.ts               # Byte size, duration, percent & dimension formatting
    │   └── mask.ts                 # DPI/coordinate & canvas mask helper math
    └── paraglide/                  # Generated Paraglide output (do not edit manually)
└── tests/                          # Dedicated Vitest unit/component tests & Tauri mocks (mirrors src/)
    ├── setup.ts                    # Vitest jsdom & Tauri IPC mock bootstrap
    ├── tauri-mocks.ts              # Shared invoke/listen mock helpers
    └── lib/                        # Mirrors src/lib/** (e.g., lib/utils/*.test.ts, lib/hooks/*.test.ts, lib/components/home/*.test.ts)
```

---

## 3. Frontend Performance Rules

1. **Zero Pixel Crunching in JS**: Never decode, compress, resize, or run ONNX/WASM inference inside the Svelte webview. All heavy computation stays in Rust.
2. **Asset Protocol Previews**: Display local input/output images via Tauri `convertFileSrc(path)` rather than serializing multi-megabyte Base64 strings across IPC.
3. **Downscaled Interactive Previews**: For very large images (`> 4K`), Rust generates a lightweight temp preview (max `1920px` longest edge) for the UI slider while processing runs on full-res files on disk.
4. **Throttled Progress Updates**: Batch rapid Rust `job://progress` events or throttle slider drags via `requestAnimationFrame`.

---

## 4. Coding Conventions

- Use TypeScript strict typing; avoid `any` in IPC payloads.
- **Route Component Decomposition (Component Blocking)**: Keep files inside `src/routes/` thin and modular rather than holding large monolithic blocks of code in a single `+page.svelte` file. Whenever a route grows large or contains distinct UI sections, split them into focused, reusable `.svelte` components under `src/lib/components/<route-name>/<ComponentName>.svelte` (e.g., `home` components inside `src/lib/components/home/`, `settings` components inside `src/lib/components/settings/`).
- **Route Hooks Placement (`src/lib/hooks/`)**: Extract any reusable UI hook/composable logic used within a route into `src/lib/hooks/` (using `*.svelte.ts` for Svelte 5 Runes, e.g., `use*.svelte.ts`) instead of writing it inline inside `src/routes/`.
- **Centralized Types (`src/lib/types/`)**: Define all shared TypeScript interfaces, enums, domain types, and Rust-mirroring DTOs in `src/lib/types/` — never duplicate shared types inline across `.svelte`, `stores/`, `hooks/`, or `ipc/` files.
- **Pure Reusable Helpers (`src/lib/utils/`)**: Whenever a pure, stateless helper is reused by **2 or more files**, extract it into `src/lib/utils/<domain>.ts` (imported explicitly as `$lib/utils/<domain>`). Keep `src/lib/utils.ts` strictly as the `shadcn-svelte` shim (`cn` + `WithoutChild*`/`WithElementRef`) so `"$lib/utils.js"` imports remain intact, and **never** create `src/lib/utils/index.ts`. Keep `utils/` free of IPC calls, Svelte stores, and DOM side effects.
- Use Svelte 5 Runes (`$state`, `$derived`, `$props`) consistently—do not mix legacy Svelte 4 `writable` stores with new Runes modules.
- Filename conventions: `PascalCase.svelte` for components, `kebab-case` for route folders and route component folders, `camelCase.ts` / `*.svelte.ts` for utilities, types, Rune stores, and hooks (`use*.svelte.ts`).
- Place all frontend test files (`*.test.ts`, `*.spec.ts` — including unit tests for `src/lib/utils/` under `src/tests/lib/utils/` and `src/lib/hooks/` under `src/tests/lib/hooks/`) and test helpers inside `src/tests/` mirroring source paths—never co-locate tests in `src/lib/` or `src/routes/`.
- Every PR must pass `pnpm lint`, `pnpm check` (`svelte-check`), `pnpm check:i18n`, `pnpm lint:i18n`, and `pnpm test`.

---

## 5. Paper (`paper.design`) MCP Design-to-Code Integration

- **Dev-Time Only**: Paper MCP is used strictly inside the IDE/agent workflow to inspect artboards, export exact styles (`export_jsx({ styles: "tailwind" })`, `get_computed_styles`, `get_fill_image`), and sync design tokens/component links. Never add Paper runtime dependencies to `package.json` or `src/`.
- **Mandatory Page & Component Reference**: Every new route (`src/routes/**`) and shared component (`src/lib/components/**`) must reference its corresponding Paper artboard/frame and be linked back to its Paper component via `set_component_link` (`importSource: "$lib/components/..."`) once verified.
- **Svelte 5 Translation Rules**: Never copy raw React JSX, inline `style={{}}`, raw hex colors, or hardcoded copy from `export_jsx` into `.svelte` files. Translate into Svelte 5 Runes (`$props`, `{@render children()}`), existing `shadcn-svelte` primitives (`src/lib/components/ui/`), semantic Tailwind v4 tokens (`src/app.css`), Paraglide `m.*()` calls, and `convertFileSrc` image previews. Full protocol: [Paper MCP Workflow](../ui/paper-mcp-workflow.md).

[← Back to PRD Index](../README.md)
