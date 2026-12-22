---
trigger: model_decision
description: Frontend/UI rules for src/, languages/, project.inlang/, static/: Svelte 5, Tailwind v4, shadcn-svelte, Konva, Paraglide i18n, IPC/stores, Paper MCP.
---

# UI & Frontend Rules
PRD pointers (load only what matches): `docs/prd/frontend/{architecture-and-folders,components-inventory,state-and-ipc,i18n-and-theming}.md` · `docs/prd/ui/{design-system,canvas-konva-specs,paper-mcp-workflow}.md`.

## Svelte 5, TS & Structure
- **DO** use Svelte 5 Runes (`$state`, `$derived`, `$effect`, `$props`) + strict TS. **DON'T** use Svelte 4 stores (`writable`/`readable`) or `any` in IPC/stores/props.
- **DO** component-block routes: thin `src/routes/**/+page.svelte`; sections in `src/lib/components/<route>/`; reusable hooks in `src/lib/hooks/use*.svelte.ts` (never inline in routes).
- **DO** centralize shared TS types/DTOs in `src/lib/types/` (no inline duplicates) and 2+-file stateless helpers in `src/lib/utils/<domain>.ts` (import `$lib/utils/<domain>`). Keep `src/lib/utils.ts` strictly as `shadcn-svelte` `cn` shim; **DON'T** create `src/lib/utils/index.ts`.
- **Naming**: `PascalCase.svelte`, `kebab-case` dirs, `camelCase.ts`, `*.svelte.ts` (stores/hooks).

## Layer Boundaries (`src/`)
- `routes/**/+page.svelte`: Thin orchestration + transient UI state; no monolithic blocks, inline hooks, raw `invoke`/`listen`, or heavy logic.
- `lib/components/<route>/`: Route sections; no raw `invoke`/`listen` or inline shared DTOs.
- `lib/components/ui/`: Domain-agnostic `shadcn-svelte`/`bits-ui` primitives only; no business logic/stores/IPC.
- `lib/hooks/*.svelte.ts` & `lib/stores/*.svelte.ts`: Reactive composables & global stores (`settings`, `jobs`, `models`, `runtimes`) via `lib/ipc/` only; no markup or raw `invoke`/`listen`.
- `lib/ipc/`: **Sole gateway** for `@tauri-apps/api/core` (`invoke`) & `event` (`listen`) + `AppError.code` mapping; no UI/DOM or inline DTOs.
- `lib/types/`: **Sole home** for shared TS/IPC DTOs mirroring Rust `model/` & `features/*/dto.rs`; no runtime logic.
- `lib/paraglide/`: Generated read-only (`m.*()`); **DON'T** hand-edit.
- `tests/`: **Sole location** for all Vitest tests (`*.test.ts`/`*.spec.ts`), setup, mocks; never co-locate in `src/lib/` or `src/routes/`.

## Styling, A11y & Settings
- **DO** reuse `lib/components/ui/` + `cn()`, `flex`+`gap-*` (not `space-*`), `size-*`, semantic Tailwind v4 tokens, neutral/checkerboard image backdrops (Light & Dark).
- **DO** maintain WCAG AA (`>= 4.5:1`), keyboard (`Tab`, `Esc`, `Ctrl+O/S/Z/Y`), ARIA (`aria-label` on icon buttons, `role="progressbar"`, `Sheet.Title`/`Dialog.Title`).
- **DO** keep `/settings` at canonical **5 tabs**: `General`, `Hardware` (CPU SIMD/compat, RAM/VRAM, GPUs), `Runtime` (active selector, auto-update, `Stable`/`Beta`, searchable/filterable packs), `Model` (browsable models + canonical `model_storage_dir` picker), `About`.

## Performance, Konva, i18n & Logging
- **DON'T** run pixel decode/compress/resize or ONNX/WASM in webview (keep in Rust); render previews via `convertFileSrc` (no multi-MB Base64 over IPC).
- **DO** normalize `devicePixelRatio` on Konva `MaskEditor` & `1280×720` `ThumbnailComposer` exports (1:1 at 125%/150% DPI).
- **DON'T** hardcode UI copy/tooltips/errors. Add paired keys in `languages/{en,id}/*.json` (`<ns>_<feature>_<element>` across `common`, `home`, `settings`, `tools`, `errors`); map every `AppError.code` in `src/lib/ipc/client.ts` with recovery action.
- **DO** route `safeInvoke()` failures & `window` `error`/`unhandledrejection` (`+layout.svelte`) to `log_frontend_error` (`[FE]`) via raw `invoke()` in `try/catch` with `isLogging` re-entrancy guard.

## Paper (`paper.design`) MCP
- **DO** use `paper.design` (`Musseum Image Generator`) as visual source: call `get_guide({ topic: "paper-mcp-instructions" })` + `get_basic_info`; extract via `export_jsx({ styles: "tailwind" })`, `get_computed_styles`, `get_fill_image` (never eyeball).
- **DO** translate to Svelte 5 + `shadcn-svelte` + semantic Tailwind v4 (`src/app.css`) + `m.*()` + `Inter Variable` (no React JSX, inline `style={{}}`, raw hex, hardcoded copy); link via `set_component_link` (`importSource: "$lib/components/..."`).
- **DO** verify via `get_screenshot` + `finish_working_on_nodes`; **DON'T** expose/commit raw Paper node IDs (`docs/prd/ui/paper-mcp-workflow.md`).
