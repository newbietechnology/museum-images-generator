# UI: Design System & Visual Tokens

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` · [PRD Index](../README.md) |
| **Scope** | Tailwind CSS v4, `shadcn-svelte` primitives, typography, icons, tool card palette, and light/dark theme visual rules |

**Related docs**: [Navigation & Layouts](./navigation-and-layouts.md) · [Interactions, A11y & Copy](./interactions-a11y-i18n.md) · [Frontend i18n & Theming](../frontend/i18n-and-theming.md)

---

## Visual System Alignment

Aligning with the existing frontend codebase (`package.json` & `src/lib/components/home/tool-catalog.ts`):

- **Framework & Primitives**: Tailwind CSS v4 + `shadcn-svelte` / `bits-ui` components (`Button`, `Card`, `Select`, `Separator`, `Sheet`, `Tabs`, `Pagination`).
- **Typography**: `@fontsource-variable/inter` (already installed) with tabular numerals (`tabular-nums`) for byte sizes, percentages, dimensions, and progress counters.
- **Iconography**: `@lucide/svelte` (`1.91.0`) consistent 1.5–2px stroke icons.
- **Existing Tool Card Palette**: Preserve and formalize the six pastel/accent tokens defined in `tool-catalog.ts`:
  - `lavender` (`/compress` — Compress)
  - `peach` (`/remove-bg` — Remove Background)
  - `blue` (`/convert` — Convert Format)
  - `pink` (`/thumbnail` — Thumbnail Generator)
  - `green` (`/enhance` — Upscale / Enhance)
  - `yellow` (`/remove-object` — Erase Object)
- **Light & Dark Theme Rules**:
  - Controlled via CSS custom properties / Tailwind `.dark` class driven by `ThemeSwitcher` (`light`, `dark`, `system`).
  - Image preview viewports and Konva canvases use a neutral mid-gray/checkerboard backdrop in both themes so perceived brightness/contrast of edited photos stays accurate.

[← Back to PRD Index](../README.md)
