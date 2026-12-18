# UI: Interactions, Keyboard Shortcuts, Accessibility & Copy Guidelines

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` · [PRD Index](../README.md) |
| **Scope** | Desktop keyboard shortcuts, WCAG AA accessibility standards, and bilingual (`id`/`en`) copywriting & key conventions |

**Related docs**: [Design System](./design-system.md) · [Canvas & Konva Specs](./canvas-konva-specs.md) · [Frontend i18n & Theming](../frontend/i18n-and-theming.md)

---

## 1. Interaction & Keyboard Shortcuts

| Shortcut | Scope | Action |
| :--- | :--- | :--- |
| `Ctrl + O` | Any Tool Page | Open native file picker dialog |
| `Ctrl + S` | Any Tool Page (Result Ready) | Export / Save processed output |
| `Ctrl + Enter` | Any Tool Page (Input Loaded) | Start processing job |
| `Esc` | Active Job / Modal | Cancel running job or close modal/drawer |
| `Ctrl + Z` / `Ctrl + Y` (`Ctrl+Shift+Z`) | Erase (`MaskEditor`) & Thumbnail Composer | Undo / Redo stroke, text edit, or inpaint pass |
| `Space + Drag` (or Middle Mouse) | Preview Slider & Konva Editors | Pan zoomed canvas |
| `Mouse Wheel` (or `+` / `-`) | Preview Slider & Konva Editors | Zoom in / out (`25%–400%`) |
| `0` | Preview Slider & Konva Editors | Reset zoom to Fit-to-Screen |
| `[` / `]` | Erase (`MaskEditor`) | Decrease / Increase brush size (`5px–200px`) |
| `B` / `E` | Erase (`MaskEditor`) | Switch between Brush and Eraser modes |

---

## 2. Accessibility (WCAG AA)

- **Contrast**: Minimum `4.5:1` text contrast and `3:1` UI component/focus-ring contrast across both Light and Dark themes (verified specifically on pastel tool cards).
- **Keyboard Navigation**: Every interactive control (category tabs, tool cards, sliders, dropzone buttons, modal actions, settings tabs) reachable via `Tab` / `Shift+Tab` with clear `:focus-visible` rings.
- **Screen Reader & Semantics**: Proper `aria-label` on icon-only buttons, `role="progressbar"` with `aria-valuenow` on active jobs, and `aria-live="polite"` announcements for job completion or errors.

---

## 3. Copywriting & i18n Guidelines (`id` / `en`)

- **Zero Hardcoded UI Strings**: Every label, tooltip, error, and button must go through Paraglide message functions.
- **Tone & Clarity**:
  - **English (`en`)**: Concise, action-oriented desktop terminology (e.g., *"Remove Background"*, *"Reveal in Explorer"*).
  - **Bahasa Indonesia (`id`)**: Natural, familiar Indonesian creator/UMKM phrasing matching existing `tool-catalog.ts` labels (e.g., *"Kompres Gambar"*, *"Hapus Latar Belakang"*, *"Konversi Format"*, *"Tingkatkan Gambar"*, *"Hapus Objek"*). Avoid overly literal machine-translated jargon; keep technical terms like `PNG`, `JPEG`, `DirectML`, `ONNX` untranslated.
- **Message Key Naming Convention**: `<namespace>_<component_or_tool>_<element>` — e.g.:
  - `tool_compress_title`, `tool_compress_quality_label`, `tool_compress_saved_summary`
  - `common_action_export`, `common_action_cancel`, `common_reveal_in_explorer`
  - `err_model_missing`, `err_image_decode`, `err_yt_unavailable`

[← Back to PRD Index](../README.md)
