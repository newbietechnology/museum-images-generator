---
trigger: model_decision
description: Frontend and UI engineering rules for Svelte 5, SvelteKit routes, Tailwind CSS v4, shadcn-svelte, Konva canvas editors, Paraglide i18n, frontend IPC/stores, and Paper (paper.design) MCP design-to-code workflows in src/ and languages/.
---

# UI & Frontend Rules (Svelte 5, Tailwind v4, shadcn-svelte, Konva)

Apply these rules whenever creating, editing, or reviewing files under `src/`, `languages/`, `project.inlang/`, or `static/`.

**PRD Context**: [frontend/architecture-and-folders.md](../../docs/prd/frontend/architecture-and-folders.md) · [frontend/components-inventory.md](../../docs/prd/frontend/components-inventory.md) · [frontend/state-and-ipc.md](../../docs/prd/frontend/state-and-ipc.md) · [frontend/i18n-and-theming.md](../../docs/prd/frontend/i18n-and-theming.md) · [ui/design-system.md](../../docs/prd/ui/design-system.md) · [ui/canvas-konva-specs.md](../../docs/prd/ui/canvas-konva-specs.md) · [ui/paper-mcp-workflow.md](../../docs/prd/ui/paper-mcp-workflow.md)

---

## 1. Svelte 5, TypeScript & Naming

- **ALWAYS** use Svelte 5 Runes exclusively (`$state`, `$derived`, `$effect`, `$props`) and strict TypeScript.
- **NEVER** introduce legacy Svelte 4 `writable`/`readable` stores or use TypeScript `any` in IPC payloads, store state, or component props.
- **ALWAYS** apply modular **Route Component Decomposition (Component Blocking)** inside `src/routes/`: keep `+page.svelte` files thin and focused on route orchestration — **NEVER** hold large monolithic UI blocks in a single `+page.svelte`. Whenever a route grows large or contains distinct UI sections, split them into focused, reusable `.svelte` components under `src/lib/components/<route-name>/<ComponentName>.svelte` (e.g., `src/lib/components/home/`, `src/lib/components/settings/`).
- **ALWAYS** extract reusable UI hook/composable logic used within a route into `src/lib/hooks/` (using `*.svelte.ts` for Svelte 5 Runes, e.g., `use*.svelte.ts`) — **NEVER** write reusable hook/composable logic inline inside `src/routes/`.
- **ALWAYS** centralize all shared TypeScript interfaces, types, enums, and Rust-mirroring `serde` DTOs in `src/lib/types/` — **NEVER** redefine shared DTOs or domain types inline across `.svelte`, `stores/`, `hooks/`, or `ipc/` files.
- **ALWAYS** extract pure, stateless helper functions reused by **2 or more files** into `src/lib/utils/<domain>.ts` (e.g., `format.ts`, `mask.ts`, `validation.ts`) imported by explicit module path (`$lib/utils/format`). Keep `src/lib/utils.ts` strictly as the `shadcn-svelte` shim (`cn` + `WithoutChild*`/`WithElementRef`) so `"$lib/utils.js"` imports never break, and **NEVER** create `src/lib/utils/index.ts` (avoids bundler resolution shadowing against `src/lib/utils.ts`).
- **ALWAYS** follow filename conventions: `PascalCase.svelte` (components), `kebab-case` (route folders & route component folders), `camelCase.ts` (utilities & types), `*.svelte.ts` (Rune stores & hooks, e.g., `use*.svelte.ts`).

---

## 2. Frontend Layer Boundaries (Decision Table)

| Folder | Allowed Responsibilities | Forbidden |
| :--- | :--- | :--- |
| `src/routes/**/+page.svelte` | Thin route composition (component-blocking orchestration), layout wiring, minimal local transient UI state | Large monolithic UI blocks, inline reusable hook/composable logic, raw `invoke()` / `listen()` calls, heavy business logic |
| `src/lib/components/<route-name>/**` | Focused, reusable route-scoped UI section components decomposed from `src/routes/<route-name>/+page.svelte` (e.g., `home/`, `settings/`, `thumbnail/`) | Direct raw `invoke()` / `listen()` calls bypassing `src/lib/ipc/`, duplicated inline shared DTOs |
| `src/lib/components/ui/**` | Domain-agnostic `shadcn-svelte` / `bits-ui` primitives | Feature business logic, store mutations, Tauri IPC |
| `src/lib/hooks/*.svelte.ts` | Reusable reactive UI hooks/composables (Svelte 5 Runes) extracted from routes (e.g., shortcuts, dropzone, media queries, reusable route UI controllers) | UI markup rendering, direct raw `invoke()` / `listen()` calls bypassing `src/lib/ipc/`, duplicated inline shared DTOs |
| `src/lib/stores/*.svelte.ts` | Global reactive Rune state (`settings`, `jobs`, `models`, `runtimes`) synced via `src/lib/ipc/` | Direct raw `invoke()` calls bypassing `src/lib/ipc/client.ts` |
| `src/lib/ipc/**` | **Sole gateway** calling `@tauri-apps/api/core` (`invoke`) and `@tauri-apps/api/event` (`listen`); catches & maps Rust `AppError.code` | UI rendering, DOM manipulation, or inline DTO redefinitions |
| `src/lib/types/**` | **Sole home** for shared TypeScript interfaces, enums, domain types, and IPC DTOs mirroring `src-tauri/src/model/*.rs` and `src-tauri/src/features/*/dto.rs` | Runtime logic, side effects, or duplicated inline types elsewhere |
| `src/lib/utils.ts` | `shadcn-svelte` compatibility shim (`cn` + element ref/child helper types) for `"$lib/utils.js"` imports | Project domain helpers or business logic |
| `src/lib/utils/*.ts` | Pure, stateless reusable helpers used by **2+ files** (formatting, mask math, path/extension parsing, validation) | `index.ts` barrel (shadowed by `utils.ts`), IPC calls, Svelte stores, DOM mutations, or heavy pixel/AI work |
| `src/lib/paraglide/**` | Auto-generated i18n runtime (read-only import `m.*()`) | Manual edits of any kind |
| `src/tests/**` | **Sole location** for all frontend unit/component tests (`*.test.ts`, `*.spec.ts`, including `src/tests/lib/utils/` and `src/tests/lib/hooks/`), Vitest setup, and Tauri mocks | Production app code; co-locating tests in `src/lib/` or `src/routes/` |

---

## 3. UI Styling, shadcn-svelte & Accessibility

- **ALWAYS** inspect `src/lib/components/ui/` first and reuse installed `shadcn-svelte` primitives (`Button`, `Card`, `Select`, `Separator`, `Sheet`, `Tabs`, `Pagination`, etc.) with built-in variants and `cn()` before writing custom markup.
- **ALWAYS** use `flex` + `gap-*` (not `space-y-*`/`space-x-*`), `size-*` for square elements, semantic Tailwind tokens (`bg-background`, `text-muted-foreground`), and neutral mid-gray/checkerboard backdrops for image preview/canvas viewports across both Light and Dark themes.
- **ALWAYS** preserve WCAG AA contrast (`>= 4.5:1` text), full keyboard reachability (`Tab`, `Esc`, `Ctrl+O/S/Z/Y`), and ARIA semantics (`aria-label` on icon buttons, `role="progressbar"`, `Sheet.Title`/`Dialog.Title`).
- **ALWAYS** structure `/settings` around the canonical **5-tab Settings architecture** (`General`, `Hardware`, `Runtime`, `Model`, `About`): `Hardware` displays live CPU SIMD/compatibility, RAM/VRAM, and GPU cards; `Runtime` manages active runtime selection, auto-update, `Stable`/`Beta` update channels, and searchable/filterable third-party engine packs; `Model` manages browsable downloadable models and the canonical `model_storage_dir` folder picker (`settings.json`).

---

## 4. Webview Performance & Konva Canvas Rules

- **NEVER** run pixel decoding, compression, resizing, or ONNX/WASM AI inference inside the Svelte webview. All heavy computation stays in Rust.
- **ALWAYS** render local input/output image previews via Tauri `convertFileSrc` (asset protocol) — **NEVER** pass multi-megabyte Base64 image strings across IPC.
- **ALWAYS** normalize `devicePixelRatio` when exporting Konva masks (`MaskEditor`) or `1280×720` thumbnails (`ThumbnailComposer`) so outputs align 1:1 with source pixels at 125%/150% Windows DPI scaling.

---

## 5. i18n & Error Mapping (`en` & `id`)

- **NEVER** hardcode user-facing UI text, tooltips, or error strings in `.svelte` files.
- **ALWAYS** add matching keys to **both** `languages/en/*.json` and `languages/id/*.json` using `<namespace>_<feature>_<element>` naming (`common`, `home`, `settings`, `tools`, `errors`), and map every backend `AppError.code` in `src/lib/ipc/client.ts` to localized error copy with a recovery action.
- **ALWAYS** route `safeInvoke()` failures and global `window` `error` / `unhandledrejection` listeners (in `src/routes/+layout.svelte`) to `log_frontend_error` (`[FE]` tag in `app.log`), calling raw `invoke()` inside `try/catch` with an `isLogging` re-entrancy guard to prevent infinite error loops.

---

## 6. Paper (`paper.design`) MCP Design-to-Code Rules

- **ALWAYS** treat `paper.design` (`Musseum Image Generator`) as the primary visual design source: every new SvelteKit route (`src/routes/**`) or shared component (`src/lib/components/**`) must reference its mapped Paper artboard/frame and be linked back to its Paper component via `set_component_link` (`importSource: "$lib/components/..."`) after verifying the Svelte source and props.
- **ALWAYS** start a Paper MCP session by calling `get_guide({ topic: "paper-mcp-instructions" })` and `get_basic_info`, and extract exact specs via `export_jsx({ styles: "tailwind" })`, `get_computed_styles`, and `get_fill_image` — **NEVER** eyeball sizes or hex colors from screenshots.
- **ALWAYS** translate Paper `export_jsx` output into Svelte 5 Runes, existing `shadcn-svelte` primitives, semantic Tailwind v4 tokens (`src/app.css`), Paraglide `m.*()` keys, and `Inter Variable` (`--font-sans`) — **NEVER** copy raw React JSX, inline `style={{}}`, raw hex colors, or hardcoded prototype copy into `.svelte` files.
- **ALWAYS** run `get_screenshot` visual checkpoints and call `finish_working_on_nodes` when creating or editing nodes in Paper; **NEVER** output raw Paper node IDs to the user or commit them into docs/code.

**Related rules**: [core-workflow.md](./core-workflow.md) · [testing.md](./testing.md)
