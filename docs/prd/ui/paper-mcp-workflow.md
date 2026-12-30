# UI: Paper (`paper.design`) MCP Design-to-Code & Sync Workflow

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` & `frontend/` · [PRD Index](../README.md) |
| **Scope** | Canonical `paper.design` workspace map, Paper MCP read/export/authoring protocols, Tailwind v4 token sync, and mandatory component linking (`set_component_link`) |
| **Paper Source** | `Musseum Image Generator` (`Page 1`) — `https://app.paper.design/file/01MA1SAJMJE7J11P8VVG6K7MNE/01K4GP58P8JRM8PGBP0586VKYV` |

**Related docs**: [Design System](./design-system.md) · [Navigation & Layouts](./navigation-and-layouts.md) · [Screen Specs](./screen-specs.md) · [Canvas & Konva Specs](./canvas-konva-specs.md) · [Frontend Architecture](../frontend/architecture-and-folders.md) · [Components Inventory](../frontend/components-inventory.md)

---

## 1. Role & Runtime Boundary

- **Primary Visual Design Source**: `paper.design` (`Musseum Image Generator`) is the authoritative visual reference for page layouts, multi-step user flows, visual hierarchy, and screen composition.
- **Strictly Dev-Time Bridge**: The Paper MCP server (`paper`) runs **only** inside the developer IDE / AI coding agent environment during design and frontend implementation. It is **never** imported into `src/`, never bundled into `src-tauri/`, and never called at runtime by the 100% offline Tauri application.
- **Mandatory Page & Component Reference Policy**: Every new SvelteKit route (`src/routes/**`) or shared UI/workspace component (`src/lib/components/**`) created for this project **must** reference its corresponding Paper artboard/frame during implementation and be linked back to its Paper component via `set_component_link` once verified in the codebase.

---

## 2. Canonical Artboard-to-Route Mapping

> Always refer to artboards and frames by their human-readable names below (discovered via `get_basic_info` / `get_children`). **Never** commit raw Paper node IDs into PRD documents, code comments, or user-facing summaries.

| Paper Artboard (`Page 1`) | Inner Screen Frames | Target Route / Scope | Primary Shared Components |
| :--- | :--- | :--- | :--- |
| `Home` | Single desktop frame (`1440×1024`) | `/` | `Navbar`, `LayoutBackground`, `HomeHero`, `ToolCategoryTabs`, `ToolCard`, `ToolPagination` |
| `Standard States` | 6 paired Light (`:root`) & Dark (`.dark`) state sections (`Empty`, `Loading`, `Model-Required`, `Error`, `Result`, `Maintenance`) | Shared across all tools & `/maintenance` (`M0-UX-03` source of truth) | `ToolUploadStep`, `Dropzone`, `ToolLoadingStep`, `JobProgress`, `ModelRequiredBanner`, `ErrorBanner`, `ErrorCard`, `ToolResultStep`, `BeforeAfterSlider`, `/maintenance` |
| `Loading` | Legacy prototype frame (`1440×1024`, superseded by `Standard States`) | Shared Step 3 (all tools) | `ToolLoadingStep`, `JobProgress` |
| `Maintanance Page` | Single desktop frame (`1440×1024`, primary visual source for `/maintenance` & paired in `Standard States` Light/Dark) | `/maintenance` | `LayoutBackground`, `LayoutDecorations`, 3D maintenance illustration cluster, Back to Home CTA |
| `Setting` | `Setting General`, `Setting Hardware`, `Setting Runtime`, `Setting Model`, `Setting About` *(5 tabs; `Setting Hardware`, `Setting Runtime`, and updated `Setting Model` authored in `M2-UX-01`)* | `/settings` | `SettingsGeneralTab`, `SettingsHardwareTab`, `SettingsRuntimeTab`, `RuntimeCard`, `SettingsModelTab`, `ModelStorageSelector`, `ModelCard`, `SettingsAboutTab`, `ThemeSwitcher`, `LanguageSwitcher` |
| `Remove BG` | `Home` (Upload), `Process`, `Result` | `/remove-bg` | `ToolUploadStep`, `ToolProcessLayout`, `OptionsSidebar`, `BeforeAfterSlider`, `BatchThumbnailGrid`, `ToolResultStep`, `ModelRequiredBanner` |
| `Kompress Img` | `Home` (Upload), `Process`, `Result` | `/compress` | `ToolUploadStep`, `ToolProcessLayout`, `OptionsSidebar`, `BeforeAfterSlider`, `BatchThumbnailGrid`, `ToolResultStep` |
| `Konversi Format` | `Home` (Upload), `Process`, `Result` | `/convert` | `ToolUploadStep`, `ToolProcessLayout`, `OptionsSidebar`, `BatchThumbnailGrid`, `ToolResultStep` |
| `Echanced Img` | `Home` (Upload), `Process`, `Result`, plus paired `Process + Size Guard — Light (M3-UX-01)` & `Process + Size Guard — Dark (M3-UX-01)` | `/enhance` | `ToolUploadStep`, `ToolProcessLayout`, `OptionsSidebar`, `BeforeAfterSlider`, `UpscaleSizeGuardModal`, `ToolResultStep`, `ModelRequiredBanner` |
| `Hapus Object` | `Home` (Upload), `Process`, `Result`, plus paired `Process — Light (M3-UX-01)` & `Process — Dark (M3-UX-01)` | `/remove-object` | `ToolUploadStep`, `ToolProcessLayout`, `MaskEditor`, `MaskEditorToolbar`, `OptionsSidebar`, `ToolResultStep`, `ModelRequiredBanner` |
| `Generate Thumbnail` | Legacy prototype (`process 1`–`4`, `result`, `Edit`) + finalized paired `Generate Thumbnail — Light (M4-UX-01)` & `Generate Thumbnail — Dark (M4-UX-01)` (`Process 1–4`, `Result Grid`, `Edit 16:9 & 9:16 Composer`) | `/thumbnail` | `ThumbnailStepperHeader`, `ThumbnailTosNotice`, `ThumbnailTemplatePicker`, `ThumbnailEditSelectionBar`, `ThumbnailStepper`, `ThumbnailResultGrid`, `ThumbnailComposer` |

---

## 3. Source-of-Truth & Prototype Reconciliation Rules

Where the raw Paper prototype differs from finalized engineering or security specifications, apply these deterministic overrides:

| Concern | Authoritative Source | Reconciliation Rule |
| :--- | :--- | :--- |
| **Layout, visual hierarchy, multi-step flow** | Paper artboards (via `export_jsx`, `get_computed_styles`) | Match visual composition and step sequence from Paper; enforce `w-workspace-sidebar` (`21rem`) responsive drawer behavior from [Navigation & Layouts](./navigation-and-layouts.md) over the wider legacy prototype sidebar. |
| **Color, spacing, radius, dark theme, font scale** | [src/app.css](../../../src/app.css) & [Design System](./design-system.md) | Sync Tailwind v4 semantic tokens into Paper via `create_tokens` / `set_tokens`; detect drift via `contentHash.tokens` and `get_tokens({ format: "tailwind" })`. Never hardcode raw Light-only hex values from prototype layers. |
| **Typography** | `@fontsource-variable/inter` (`--font-sans`) | Normalize mixed prototype fonts (`Open Sans`, `Poppins`, `Roboto`, `Mulish`, etc.) to `Inter Variable` across all app chrome. Display fonts are permitted only inside user-editable thumbnail canvas layers (`/thumbnail`). |
| **Copy & Localization (`en` / `id`)** | `languages/{en,id}/*.json` (Paraglide) | Treat Paper text layers as copy intent only; extract every user-facing label into Paraglide `m.*()` keys with bilingual `en`/`id` parity. |
| **Interactive Canvas (`Konva`)** | [Canvas & Konva Specs](./canvas-konva-specs.md) | Paper defines surrounding toolbar/chrome layout (`Edit` sidebar with `Edit With AI` + `Aspect Ratio` `16:9`/`9:16`, bottom `Save File` + `Generate Video Title`); drawing layers, harmonized face layer, DPI-normalized 1:1 export, and undo/redo follow `canvas-konva-specs.md`. |
| **Thumbnail Upload & ToS Reconciliation** | [YouTube Thumbnail Feature](../features/youtube-thumbnail.md) | Reconcile `process 2` prototype placeholder text (`MP4, PDF, PSD…`) to image-only formats (`JPEG, PNG, WebP`); surface the creator-use ToS notice and secondary official-thumbnail quick-download inside `process 1`. |
| **Local AI & Settings → Model** | [Settings Feature](../features/settings.md) & [Sidecars & Security](../backend/sidecars-storage-security.md) | Reconcile any prototype controls implying external/localhost inference servers (e.g., LM Studio URLs) to the 100% embedded ONNX (`ort`) + `llama.cpp` Model Manager. |

---

## 4. Design-to-Code Protocol (Implementing `FE` Tasks from Paper)

Follow this exact sequence whenever building or updating a page or component from Paper:

1. **Bootstrap Session**: Call `get_guide({ topic: "paper-mcp-instructions" })` once per session, then call `get_basic_info` (and `get_selection` if the user selected a specific frame).
2. **Inspect Structure & Tokens**: Use `get_tree_summary` / `get_children` to locate the target artboard/frame. Check `contentHash.tokens` and `get_tokens({ format: "tailwind" })` if tokens exist.
3. **Extract Exact Values (No Eyeballing)**: Call `export_jsx({ styles: "tailwind" })`, `get_computed_styles`, and `get_fill_image` (for asset fills) to retrieve exact layout, typography, spacing, and radii. **Never** read sizes or colors from screenshots.
4. **Translate to Project Conventions**:
   - Convert React/JSX output into **Svelte 5 Runes** (`$props`, `$state`, `$derived`, `{@render children()}`).
   - Follow **Route Component Decomposition (Component Blocking)**: keep `src/routes/**/+page.svelte` thin by splitting distinct or growing Paper screen sections into focused, reusable `.svelte` components under `src/lib/components/<route-name>/<ComponentName>.svelte` (e.g., `home/`, `settings/`, `thumbnail/`), and extract reusable route UI hooks/composables into `src/lib/hooks/*.svelte.ts` rather than writing them inline in `src/routes/`.
   - Reuse existing `shadcn-svelte` primitives in `src/lib/components/ui/` before authoring new markup.
   - Replace raw hex/px values with semantic Tailwind v4 tokens (`bg-background`, `text-muted-foreground`, `bg-viewport`, `h-workspace-header`, `w-workspace-sidebar`) and `flex` + `gap-*` / `size-*`.
   - Replace static strings with Paraglide `m.*()` functions and local image fills with Tauri `convertFileSrc` or `static/img/` assets.
   - If `export_jsx` reports a linked component, verify that component's Svelte source and props first before reusing or adapting it.
5. **Visual Verification & Linking**: Use `get_screenshot` strictly to compare rendered structure against the Paper frame. Once the Svelte component is verified in the codebase, link it to its Paper component via `set_component_link` (Section 6).

---

## 5. Design Authoring & Token Sync Protocol (Writing to Paper for `UX` Tasks)

When designing new states/screens (`M0-UX-03`, `M3-UX-01`, `M4-UX-01`, Dark Mode frames) or syncing tokens (`M0-UX-04`) into Paper:

1. **Token Namespace & Light/Dark Parity (`M0-UX-04`)**:
   - Mirror [src/app.css](../../../src/app.css) into Paper via `create_tokens` / `set_tokens` under Tailwind v4 namespaces (`--color-*`, `--spacing-*`, `--radius-*`, `--font-*`, `--font-weight-*`, `--text-*`, `--leading-*`, `--tracking-*`, `--breakpoint-*`, `--container-*`, `--opacity-*`).
   - **Light (`:root` / `@theme inline`)** uses the canonical token names directly (e.g., `--color-background`, `--color-primary`, `--color-tool-lavender-bg`, `--spacing-workspace-sidebar`, `--radius-lg`).
   - **Dark (`.dark`)** uses `--color-dark-*` companion tokens (e.g., `--color-dark-background`, `--color-dark-primary`, `--color-dark-tool-lavender-bg`) because Paper design tokens are single-mode. Components expose a `theme?: 'light' | 'dark'` preview prop mapping cleanly between the two sets.
   - **Static Binding Rule**: Inside `write_jsx_component`, always write complete CSS variable literals (`"var(--color-primary)"`, `"var(--color-dark-primary)"`) — never dynamic template interpolation — so Paper binds each token statically.
   - **Drift Check**: Before authoring or exporting, compare `contentHash.tokens` and `get_tokens({ format: "tailwind" })` against [src/app.css](../../../src/app.css). Update drifted values with `set_tokens` rather than creating duplicates.
2. **Verify Fonts**: Call `get_font_family_info` before the first typographic edit in a session; `--font-sans` resolves to `"Inter"` in Paper (mapping to `'Inter Variable', sans-serif` via `@fontsource-variable/inter` in [src/app.css](../../../src/app.css)), using `px` font sizes, `em` letter-spacing, and `px` line-height.
3. **Incremental Authoring**: Add one visual group per `write_jsx` call; prefer `duplicate_nodes` + `update_styles` / `set_text_content` over rewriting repeated blocks. Keep existing instance overrides unless explicitly changing them.
4. **Mandatory Visual Checkpoints**: Call `get_screenshot` after meaningful sections to check spacing, typography, WCAG AA contrast, vertical lane alignment, and artboard fit (use `height: "fit-content"` via `update_styles` if clipped). For new components, verify defaults and Light/Dark variants on a temporary preview instance, then remove the temp instance.
5. **Finalize Cleanly**: Always call `finish_working_on_nodes` when finished editing. Never include raw Paper node IDs in chat summaries or documentation.

---

## 6. Mandatory Component Linking (`set_component_link`)

Every shared Svelte component extracted in Paper (`write_jsx_component` — read `get_guide({ topic: "components/creating" })` first) must be linked to its verified repository implementation using `set_component_link`:

| Field | Project Convention | Standalone `.svelte` Example | `shadcn-svelte` Barrel Example |
| :--- | :--- | :--- | :--- |
| `filePath` | Repo-relative path to the implementation file or barrel | `src/lib/components/home/ToolCard.svelte` | `src/lib/components/ui/button/index.ts` |
| `exportName` | `"default"` for `.svelte` components; named export for barrels | `"default"` | `"Button"` |
| `importSource` | SvelteKit `$lib` alias usable from any file in `src/` | `$lib/components/home/ToolCard.svelte` | `$lib/components/ui/button` |
| `repoUrl` | SSH Git remote URL normalized from `git remote get-url origin` | `git@github.com:newbietechnology/museum-images-generator.git` | `git@github.com:newbietechnology/museum-images-generator.git` |
| `commit` | Short 8-char hash (`git rev-parse --short=8 HEAD`); **omit** while file has uncommitted changes | `b70e1c8d` | `b70e1c8d` |

### Linking & Verification Checklist (For Every `UX` / `FE` Task)
1. **Verify Code & Call Site First**: Read the target Svelte file (and its `index.ts` barrel if applicable) plus at least one live call site in `src/` to confirm `$props()`, variants, slots/snippets, and semantic Tailwind tokens reproduce the Paper component's states.
2. **Author Token-Backed Paper Component**: Use synced `var(--color-*)` / `var(--color-dark-*)`, `var(--radius-*)`, and `var(--font-sans)` tokens; expose text labels via explicit props (or typed slots) so contrast stays WCAG AA across Light and Dark variants.
3. **Link & Record**: Call `set_component_link` with the fields above, confirm via `get_jsx_component`, and update the component's status to `Linked` in [Components Inventory](../frontend/components-inventory.md) (never commit raw Paper component/node IDs).
4. **Refresh on Breaking Changes**: When a linked Svelte component's path, export name, or prop contract changes in a later milestone, re-verify both sides, update the Paper component (`write_jsx_component` preserving `$id`s), and re-submit the full `set_component_link` payload with the new short commit hash.

[← Back to PRD Index](../README.md)
