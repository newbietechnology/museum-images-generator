# Thumbnail `Edit` Selection Tools & Actions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add `Brush` / `Eraser` object selection and adjacent `Delete Object` / `Remove BG` quick actions to `/thumbnail` `Edit` (`ThumbnailComposer`) purely by reusing existing frontend mask utilities and dispatching `enqueue_job` (`JobKind::Inpaint` and `JobKind::RemoveBg`).

**Architecture:** Zero new Rust code, zero new IPC commands, and zero cross-feature imports in `src-tauri/src/features/thumbnail/`. The frontend reuses `MaskEditorToolbar` (via an optional snippet slot right beside `Brush`/`Eraser`), `exportBinaryMaskFromStrokes` + `buildInpaintJobOptions` + `parseEraseItemResult` from `src/lib/utils/maskEditor.ts`, `createDefaultRemoveBgOptions` + `buildRemoveBgJobOptions` + `parseRemoveBgBatchResult` from `src/lib/utils/removeBg.ts`, and `jobsStore.enqueue("inpaint" | "remove_bg", ...)` directly.

**Tech Stack:** Svelte 5 (Runes), TypeScript, Konva (`konva`), Paraglide i18n (`languages/{en,id}/tools.json`), Vitest (`pnpm test`), existing Tauri `enqueue_job` IPC (`inpaint`, `remove_bg`).

**Spec:**
- `docs/prd/features/youtube-thumbnail.md` (`FR-YT-07`)
- `docs/prd/ui/canvas-konva-specs.md` (§1 `MaskEditor` invariants, §2 `ThumbnailComposer`)
- `docs/prd/ui/screen-specs.md` (`/thumbnail` row)
- `docs/prd/frontend/components-inventory.md` (`MaskEditorToolbar`, `ThumbnailComposer`)
- `docs/prd/ui/interactions-a11y-i18n.md` (§1 shortcuts, §2 a11y, §4.3 `tools_thumbnail_*`)

## Global Constraints

- **Zero backend duplication:** Do **not** add new backend removal/inpainting logic, duplicate ONNX inference code, or import `features/remove_bg/` or `features/erase_object/` inside `src-tauri/src/features/thumbnail/`.
- **Existing pipeline dispatch only:** `Delete Object` dispatches `jobsStore.enqueue("inpaint", ...)` using the existing `MaskEditor` binary PNG mask payload (`mask_png_base64`); `Remove BG` dispatches `jobsStore.enqueue("remove_bg", ...)`.
- **`MaskEditor` invariants:** 1:1 logical coordinate mask export (`1280×720` for `16:9` or `720×1280` for `9:16`, `pixelRatio: 1`), Konva `opacity: 1` + CSS `<canvas>` `opacity: 0.5` (`source-over` Brush / `destination-out` Eraser), in-place `requestAnimationFrame`-throttled `ResizeObserver` `stage.size(...)` (no Stage teardown on resize), and no mask visibility eye toggle.
- **Disabled & fallback states:** Disable `Delete Object` when mask coverage is `0`; disable `Delete Object` (missing `erase_object` model such as `lama-onnx`/`migan`) or `Remove BG` (missing `remove_bg` model such as `birefnet-lite`) with a clear hint/prompt without breaking core `Edit` controls.
- **i18n & static access:** Add every key to both `languages/en/tools.json` and `languages/id/tools.json`; access via static `m.<key>()` calls only (`pnpm check:i18n` and `pnpm lint:i18n` must pass).

## Review Focus

1. **Brush painted then fully erased (`strokes.length > 0`, `erasedPixelCount === 0`):** `Delete Object` must disable based on actual exported mask coverage (`!maskExport.isEmpty`), not `strokes.length > 0`, so an empty mask is never sent to `inpaint`.
2. **Stale job completion after aspect-ratio switch (`16:9` ↔ `9:16`) or leaving `Edit`:** Completing a superseded/cancelled `inpaint` or `remove_bg` job must be ignored so it never overwrites the active layer on the wrong stage or thumbnail.
3. **Concurrent selection action clicks:** While either `Delete Object` or `Remove BG` is queued/running, both actions and mask drawing are disabled until terminal job state (`completed` / `failed` / `cancelled`).
4. **Missing local ONNX model (never installed or deleted in Settings):** Only the affected Selection Action disables with `aria-describedby` pointing to `tools_thumbnail_model_missing_hint`; core `Edit` (text, aspect ratio, save) remains functional, and a runtime `ErrModelMissing` response surfaces cleanly without corrupting Undo history.
5. **Empty/skipped backend result (`output_path: null` or empty `items`):** Result extraction returns `null` without pushing a broken layer URL or corrupt Undo snapshot.

---

### Task 1: Add Bilingual `en`/`id` Keys for `/thumbnail` `Edit` Selection Controls

**Files:**
- Modify: `languages/en/tools.json`
- Modify: `languages/id/tools.json`

**Interfaces:**
- Produces: Paraglide static message functions `m.tools_thumbnail_selection_tools_aria()`, `m.tools_thumbnail_brush_label()`, `m.tools_thumbnail_eraser_label()`, `m.tools_thumbnail_selection_actions_aria()`, `m.tools_thumbnail_delete_object_action()`, `m.tools_thumbnail_remove_bg_action()`, `m.tools_thumbnail_delete_empty_hint()`, `m.tools_thumbnail_model_missing_hint({ model })`.

- [ ] **Step 1: Add the 8 keys to `languages/en/tools.json` and `languages/id/tools.json`**

Use exact copy from `docs/prd/ui/interactions-a11y-i18n.md` §4.3:
- `tools_thumbnail_selection_tools_aria`: `"Selection tools"` / `"Alat seleksi"`
- `tools_thumbnail_brush_label`: `"Brush"` / `"Kuas"`
- `tools_thumbnail_eraser_label`: `"Eraser"` / `"Penghapus"`
- `tools_thumbnail_selection_actions_aria`: `"Selection actions"` / `"Aksi seleksi"`
- `tools_thumbnail_delete_object_action`: `"Delete Object"` / `"Hapus Objek"`
- `tools_thumbnail_remove_bg_action`: `"Remove BG"` / `"Hapus Latar"`
- `tools_thumbnail_delete_empty_hint`: `"Paint over an object with the Brush first to enable Delete Object."` / `"Sapukan Kuas pada objek terlebih dahulu untuk mengaktifkan Hapus Objek."`
- `tools_thumbnail_model_missing_hint`: `"Install {model} in Settings to enable this action."` / `"Pasang {model} di Pengaturan untuk mengaktifkan aksi ini."`

- [ ] **Step 2: Run i18n checks to verify key parity and placeholder match**

Run: `pnpm check:i18n; pnpm lint:i18n`
Expected: PASS with 0 missing/mismatched keys or placeholders.

- [ ] **Step 3: Commit**

```powershell
git add -- languages/en/tools.json languages/id/tools.json
git commit -m "feat(i18n): add thumbnail edit selection tool and action keys"
```

---

### Task 2: Add Optional Adjacent `selectionActions` Slot to `MaskEditorToolbar`

**Files:**
- Modify: `src/lib/components/editor/MaskEditorToolbar.svelte:19-115`
- Test: `src/tests/lib/components/editor/MaskEditorToolbar.test.ts`

**Interfaces:**
- Consumes: Existing `MaskEditorToolbar.svelte` props (`mode`, `brushSize`, `disabled`, callbacks).
- Produces: Optional `selectionActions?: Snippet` prop rendered immediately after the `Brush`/`Eraser` `role="group"` (separated by a vertical `Separator`), plus optional `selectionGroupLabel?: string` (`role="group"` `aria-label` around Brush/Eraser). Existing callers (`/remove-object`) require zero changes.

- [ ] **Step 1: Write failing test in `src/tests/lib/components/editor/MaskEditorToolbar.test.ts`**

Add tests asserting:
- `renders Brush and Eraser inside a role="group" with aria-pressed`
- `renders optional selectionActions snippet directly beside the Brush/Eraser group when provided`
- `omits extra separator and preserves existing layout when selectionActions is omitted`

- [ ] **Step 2: Run targeted test to verify it fails**

Run: `pnpm test src/tests/lib/components/editor/MaskEditorToolbar.test.ts`
Expected: FAIL (`selectionActions` snippet not rendered / missing `role="group"`).

- [ ] **Step 3: Update `src/lib/components/editor/MaskEditorToolbar.svelte`**

Add `import type { Snippet } from "svelte";`, wrap the existing Brush/Eraser toggle `<div>` with `role="group"` + `aria-label={selectionGroupLabel ?? m.tools_erase_toolbar_aria()}`, and render `{#if selectionActions}<Separator orientation="vertical" class="h-5" />{@render selectionActions()}{/if}` directly beside it.

- [ ] **Step 4: Run test and typecheck to verify pass**

Run: `pnpm test src/tests/lib/components/editor/MaskEditorToolbar.test.ts; pnpm check`
Expected: PASS, 0 errors.

- [ ] **Step 5: Commit**

```powershell
git add -- src/lib/components/editor/MaskEditorToolbar.svelte src/tests/lib/components/editor/MaskEditorToolbar.test.ts
git commit -m "feat(editor): add optional selectionActions slot to MaskEditorToolbar"
```

---

### Task 3: Add Stateless `thumbnailEditActions.ts` Helper Reusing Existing Job Builders & Parsers

**Files:**
- Create: `src/lib/utils/thumbnailEditActions.ts`
- Test: `src/tests/lib/utils/thumbnailEditActions.test.ts`

**Interfaces:**
- Consumes:
  - `isModelInstalled` (`$lib/utils/models`)
  - `buildInpaintJobOptions`, `parseEraseItemResult` (`$lib/utils/maskEditor`)
  - `createDefaultRemoveBgOptions`, `buildRemoveBgJobOptions`, `parseRemoveBgBatchResult` (`$lib/utils/removeBg`)
  - `ModelInfo`, `JobPayload` (`$lib/types/ipc`), `MaskExportResult` (`$lib/types/erase`), `OutputConfig` (`$lib/types/settings`)
- Produces:
  - `type SelectionActionDisabledReason = "empty_mask" | "model_missing" | "busy" | null`
  - `interface ThumbnailSelectionActionState { deleteObjectDisabled: boolean; deleteObjectReason: SelectionActionDisabledReason; removeBgDisabled: boolean; removeBgReason: SelectionActionDisabledReason }`
  - `resolveInstalledFeatureModel(models: readonly ModelInfo[], feature: "erase_object" | "remove_bg"): ModelInfo | null`
  - `getThumbnailSelectionActionState(params: { hasMask: boolean; busy: boolean; inpaintModel: ModelInfo | null; removeBgModel: ModelInfo | null }): ThumbnailSelectionActionState`
  - `buildThumbnailDeleteObjectPayload(imagePath: string, maskExport: MaskExportResult, modelId: string): JobPayload | null`
  - `buildThumbnailRemoveBgPayload(imagePath: string, outputConfig: OutputConfig, modelId: string): JobPayload`
  - `extractThumbnailActionOutputPath(kind: "inpaint" | "remove_bg", result: Record<string, unknown> | null | undefined): string | null`

- [ ] **Step 1: Write failing unit tests in `src/tests/lib/utils/thumbnailEditActions.test.ts`**

Cover all normal cases and Review Focus items 1, 3, 4, 5:
- `resolveInstalledFeatureModel` prefers installed `is_default` model, falls back to first installed model for the feature (`lama-onnx`/`migan` or `birefnet-lite`/`isnet-general-use`), and returns `null` if none installed.
- `getThumbnailSelectionActionState` disables `Delete Object` with `"empty_mask"` when `hasMask === false` (even when model installed), `"model_missing"` when `inpaintModel === null`, and `"busy"` when `busy === true`; disables `Remove BG` with `"model_missing"` / `"busy"` while keeping it enabled when `hasMask === false`.
- `buildThumbnailDeleteObjectPayload` returns `null` when `maskExport.isEmpty || !maskExport.dataUrl` (Review Focus #1: brush painted then fully erased), and otherwise returns `{ inputs: [imagePath], options: { output_format: "png", quality: 90, lossless: false, mask_png_base64: maskExport.dataUrl, model_id: modelId } }`.
- `buildThumbnailRemoveBgPayload` returns `{ inputs: [imagePath], options }` with transparent PNG defaults and `model_id: modelId` via `buildRemoveBgJobOptions`.
- `extractThumbnailActionOutputPath` extracts `output_path` via `parseEraseItemResult` (`inpaint`) and `items[0].output_path` via `parseRemoveBgBatchResult` (`remove_bg`), returning `null` for empty/skipped/null results (Review Focus #5).

- [ ] **Step 2: Run targeted test to verify it fails**

Run: `pnpm test src/tests/lib/utils/thumbnailEditActions.test.ts`
Expected: FAIL (module not found).

- [ ] **Step 3: Implement `src/lib/utils/thumbnailEditActions.ts`**

Keep the file stateless and minimal (~60–80 lines), delegating directly to `isModelInstalled`, `buildInpaintJobOptions`, `createDefaultRemoveBgOptions`, `buildRemoveBgJobOptions`, `parseEraseItemResult`, and `parseRemoveBgBatchResult`.

- [ ] **Step 4: Run tests and typecheck to verify pass**

Run: `pnpm test src/tests/lib/utils/thumbnailEditActions.test.ts; pnpm check`
Expected: PASS, 0 errors.

- [ ] **Step 5: Commit**

```powershell
git add -- src/lib/utils/thumbnailEditActions.ts src/tests/lib/utils/thumbnailEditActions.test.ts
git commit -m "feat(thumbnail): add selection action payload and state helpers"
```

---

### Task 4: Wire `Brush`/`Eraser` + `Delete Object`/`Remove BG` into `ThumbnailComposer` (`M4-FE-02`)

**Files:**
- Modify/Create *(part of `M4-FE-02`)*: `src/lib/components/thumbnail/ThumbnailComposer.svelte`
- Test: `src/tests/lib/components/thumbnail/ThumbnailComposer.test.ts`

**Interfaces:**
- Consumes:
  - `MaskEditorToolbar` (`selectionActions` snippet)
  - `exportBinaryMaskFromStrokes`, `getCursorRingSpec`, `stepBrushSize`, `MASK_OVERLAY_COLOR`, `MASK_OVERLAY_OPACITY`, `MASK_BRUSH_DEFAULT_PX` (`$lib/utils/maskEditor`)
  - `resolveInstalledFeatureModel`, `getThumbnailSelectionActionState`, `buildThumbnailDeleteObjectPayload`, `buildThumbnailRemoveBgPayload`, `extractThumbnailActionOutputPath` (`$lib/utils/thumbnailEditActions`)
  - `jobsStore.enqueue("inpaint", payload)`, `jobsStore.enqueue("remove_bg", payload)` (`$lib/stores/jobs.svelte`)
  - `modelsStore.models` (`$lib/stores/models.svelte`), `settingsStore.settings.output` (`$lib/stores/settings.svelte`)
- Produces: Selection mask overlay (`SelectionMaskLayer` + `UiLayer`) and Selection Actions (`Delete Object`, `Remove BG`) inside `/thumbnail` `Edit` updating the active canvas layer and Undo/Redo stack non-destructively.

- [ ] **Step 1: Write failing tests in `src/tests/lib/components/thumbnail/ThumbnailComposer.test.ts`**

Assert:
- Renders `MaskEditorToolbar` with `Brush` (`B`) / `Eraser` (`E`) and an adjacent `role="group"` (`aria-label={m.tools_thumbnail_selection_actions_aria()}`) containing **`Delete Object`** and **`Remove BG`**.
- `Delete Object` is disabled with `aria-describedby` pointing to `tools_thumbnail_delete_empty_hint` when mask coverage is `0` (including after painting and erasing all strokes — Review Focus #1).
- Clicking `Delete Object` with non-empty mask exports a 1:1 logical mask (`1280×720` in `16:9` or `720×1280` in `9:16`) via `exportBinaryMaskFromStrokes` and calls `jobsStore.enqueue("inpaint", ...)` — never a custom thumbnail backend command.
- Clicking `Remove BG` calls `jobsStore.enqueue("remove_bg", ...)` with the active layer image path and transparent PNG defaults.
- Both actions disable while a selection job is running (Review Focus #3); a stale job completing after switching `16:9`↔`9:16` is ignored (Review Focus #2); missing `erase_object` or `remove_bg` model disables only that button with `tools_thumbnail_model_missing_hint` while keeping text/aspect-ratio/save controls enabled (Review Focus #4).

- [ ] **Step 2: Run targeted test to verify it fails**

Run: `pnpm test src/tests/lib/components/thumbnail/ThumbnailComposer.test.ts`
Expected: FAIL.

- [ ] **Step 3: Implement Selection Mask Layer & Actions in `src/lib/components/thumbnail/ThumbnailComposer.svelte`**

- Mount `SelectionMaskLayer` (Konva `opacity: 1`, `<canvas>` CSS `opacity: 0.5`, `'source-over'` Brush / `'destination-out'` Eraser, clipped to logical `1280×720` or `720×1280`, no visibility eye toggle) and `UiLayer` (`getCursorRingSpec`) on the single in-place `ResizeObserver`-managed Konva `Stage`.
- Recompute `hasMask` from `exportBinaryMaskFromStrokes(strokes, logicalWidth, logicalHeight)` after each stroke commit/clear/undo (not `strokes.length > 0`).
- Pass a `selectionActions` snippet to `MaskEditorToolbar` rendering a sibling `role="group"` with `Delete Object` and `Remove BG` buttons + inline hint text (`aria-describedby`) when disabled due to empty mask or missing model.
- Track `activeSelectionJob: { jobId: string; kind: "inpaint" | "remove_bg"; aspectRatio: "16:9" | "9:16"; snapshotId: number } | null`. On terminal `completed` event matching `activeSelectionJob`, call `extractThumbnailActionOutputPath`: if non-null, replace the target layer image (`BackgroundLayer` for `inpaint`, `SubjectLayer` for `remove_bg`), clear `strokes` on `inpaint`, and push an immutable Undo/Redo snapshot. On aspect-ratio switch or unmount, clear `activeSelectionJob` (cancelling via `jobsStore.cancel(jobId)` if still active).

- [ ] **Step 4: Run full frontend verification suite**

Run: `pnpm test src/tests/lib/components/editor/MaskEditorToolbar.test.ts src/tests/lib/utils/thumbnailEditActions.test.ts src/tests/lib/components/thumbnail/ThumbnailComposer.test.ts; pnpm check; pnpm check:i18n; pnpm lint:i18n`
Expected: PASS across all tests, type checks, and i18n checks; `git diff src-tauri/` is empty (0 Rust lines changed).

- [ ] **Step 5: Commit**

```powershell
git add -- src/lib/components/thumbnail/ThumbnailComposer.svelte src/tests/lib/components/thumbnail/ThumbnailComposer.test.ts
git commit -m "feat(thumbnail): wire Brush/Eraser selection and Delete Object/Remove BG actions"
```
