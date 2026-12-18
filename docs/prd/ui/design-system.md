# UI: Design System & Visual Tokens

| Field | Value |
| :--- | :--- |
| **Domain** | `ui/` · [PRD Index](../README.md) |
| **Scope** | Tailwind CSS v4 light/dark tokens, font-size scale (`FR-SET-04`), typography, tool card palette, feedback surfaces, and canvas backdrop rules |
| **Source of Truth** | [src/app.css](../../../src/app.css) · [tool-catalog.ts](../../../src/lib/components/home/tool-catalog.ts) |

**Related docs**: [Navigation & Layouts](./navigation-and-layouts.md) · [Interactions, A11y & Copy](./interactions-a11y-i18n.md) · [Paper MCP Workflow](./paper-mcp-workflow.md) · [Frontend i18n & Theming](../frontend/i18n-and-theming.md)

---

## 1. Visual System Alignment

- **Framework & Primitives**: Tailwind CSS v4 (`@import "tailwindcss"`, `@theme inline`, `@custom-variant dark (&:is(.dark *))`) + `shadcn-svelte` / `bits-ui` primitives (`Button`, `Card`, `Select`, `Separator`, `Sheet`, `Tabs`, `Pagination`).
- **Typography**: `@fontsource-variable/inter` (`--font-sans: 'Inter Variable', sans-serif`) with `tabular-nums` for byte sizes, percentages, dimensions, and progress counters.
- **Iconography**: `@lucide/svelte` (`1.91.0`) consistent 1.5–2px stroke icons.
- **Theme Mechanism (`FR-SET-04`)**: Driven by `.dark` class on `<html>` (`ThemeSwitcher` modes: `light`, `dark`, `system`), paired with `color-scheme: light` (`:root`) and `color-scheme: dark` (`.dark`) so native scrollbars and inputs stay synchronized.
- **Layout Primitives Rule**: Prefer `flex` + `gap-*` (not `space-y-*` / `space-x-*`), `size-*` for square elements, and semantic Tailwind tokens instead of raw hex or `bg-white` / `text-black`.

---

## 2. Core Surface & Semantic Feedback Tokens

All CSS custom properties live in [src/app.css](../../../src/app.css) (`:root` for Light, `.dark` for Dark) and are mapped in `@theme inline` so components consume them via standard Tailwind classes (`bg-*`, `text-*`, `border-*`).

### Base Surfaces & Chrome
| Token Group | Light (`:root`) | Dark (`.dark`) | Usage |
| :--- | :--- | :--- | :--- |
| `--background` / `--foreground` | `oklch(1 0 0)` / `oklch(0.145 0 0)` | `oklch(0.145 0 0)` / `oklch(0.985 0 0)` | App shell, main canvas page background |
| `--card` / `--card-foreground` | `oklch(1 0 0)` / `oklch(0.145 0 0)` | `oklch(0.205 0 0)` / `oklch(0.985 0 0)` | Elevated panels, `OptionsSidebar` cards, settings cards |
| `--popover` / `--popover-foreground` | `oklch(1 0 0)` / `oklch(0.145 0 0)` | `oklch(0.205 0 0)` / `oklch(0.985 0 0)` | Select menus, tooltips, floating overlays |
| `--primary` / `--primary-foreground` | `oklch(0.205 0 0)` / `oklch(0.985 0 0)` | `oklch(0.922 0 0)` / `oklch(0.205 0 0)` | Primary CTA buttons (Process / Export) |
| `--secondary` / `--secondary-foreground` | `oklch(0.97 0 0)` / `oklch(0.205 0 0)` | `oklch(0.269 0 0)` / `oklch(0.985 0 0)` | Secondary actions, pills, toggles |
| `--muted` / `--muted-foreground` | `oklch(0.97 0 0)` / `oklch(0.556 0 0)` | `oklch(0.269 0 0)` / `oklch(0.708 0 0)` | Helper text, disabled surfaces, inactive tabs |
| `--border` / `--input` / `--ring` | `oklch(0.922 0 0)` / `oklch(0.922 0 0)` / `oklch(0.708 0 0)` | `oklch(1 0 0 / 10%)` / `oklch(1 0 0 / 15%)` / `oklch(0.556 0 0)` | Hairline dividers, inputs, `:focus-visible` ring |
| `--sidebar*` | `oklch(0.985 0 0)` surface / `0.922` border | `oklch(0.205 0 0)` surface / `10%` white border | Right `OptionsSidebar` & drawer chrome |

### Semantic Feedback Tokens (WCAG AA `>= 4.5:1`)
| Role | Solid (`bg-*` / `text-*-foreground`) | Subtle Banner (`bg-*-subtle` / `text-*-subtle-foreground`) | Usage |
| :--- | :--- | :--- | :--- |
| **`success`** | Light `oklch(0.52 0.145 152)` / `0.985`<br>Dark `oklch(0.68 0.15 152)` / `0.15` | Light `oklch(0.955 0.035 152)` / `0.36`<br>Dark `oklch(0.24 0.05 152)` / `0.87` | Completed job banner, byte-savings badges, installed model badge |
| **`warning`** | Light `oklch(0.62 0.155 72)` / `0.18`<br>Dark `oklch(0.76 0.15 80)` / `0.18` | Light `oklch(0.96 0.045 85)` / `0.41`<br>Dark `oklch(0.25 0.05 78)` / `0.89` | `ModelRequiredBanner`, high-res upscale guard, low disk space alert |
| **`info`** | Light `oklch(0.52 0.165 252)` / `0.985`<br>Dark `oklch(0.68 0.15 252)` / `0.15` | Light `oklch(0.955 0.035 252)` / `0.38`<br>Dark `oklch(0.24 0.05 252)` / `0.87` | Active job progress hints, DirectML/CPU status chips, YouTube disclaimer |
| **`destructive`** | Light `oklch(0.577 0.245 27.325)` / `0.985`<br>Dark `oklch(0.704 0.191 22.216)` / `0.985` | Light `oklch(0.955 0.03 25)` / `0.43`<br>Dark `oklch(0.24 0.055 25)` / `0.88` | Error alerts (`AppError`), cancel/delete confirmation actions |

---

## 3. Tool Card Semantic Palette

Formalizes the 6 pastel/accent tool identities defined in [tool-catalog.ts](../../../src/lib/components/home/tool-catalog.ts). Every foreground/background pair meets WCAG AA (`>= 6.4:1` in Light mode; `>= 7.5:1` in Dark mode).

| Palette Key | Tool Route | Light (`bg` / `border` / `fg`) | Dark (`bg` / `border` / `fg`) | Tailwind Utilities |
| :--- | :--- | :--- | :--- | :--- |
| `lavender` | `/compress` | `#f5efff` / `#eadbff` / `#493271` | `oklch(0.23 0.045 292)` / `0.36 0.08 292` / `0.89 0.075 292` | `bg-tool-lavender-bg`, `border-tool-lavender-border`, `text-tool-lavender-fg` |
| `peach` | `/remove-bg` | `#fff2e8` / `#ffddc6` / `#78452e` | `oklch(0.23 0.04 48)` / `0.36 0.075 48` / `0.89 0.075 48` | `bg-tool-peach-bg`, `border-tool-peach-border`, `text-tool-peach-fg` |
| `blue` | `/convert` | `#ebf4ff` / `#d3e4ff` / `#30517c` | `oklch(0.23 0.045 252)` / `0.36 0.08 252` / `0.89 0.075 252` | `bg-tool-blue-bg`, `border-tool-blue-border`, `text-tool-blue-fg` |
| `pink` | `/thumbnail` | `#fff0f7` / `#f8d7e8` / `#80345e` | `oklch(0.23 0.045 345)` / `0.36 0.08 345` / `0.89 0.075 345` | `bg-tool-pink-bg`, `border-tool-pink-border`, `text-tool-pink-fg` |
| `green` | `/enhance` | `#edf9f0` / `#d6efdf` / `#326347` | `oklch(0.23 0.04 152)` / `0.36 0.075 152` / `0.89 0.075 152` | `bg-tool-green-bg`, `border-tool-green-border`, `text-tool-green-fg` |
| `yellow` | `/remove-object` | `#fff8e4` / `#f4e5b9` / `#73531b` | `oklch(0.23 0.04 85)` / `0.36 0.075 85` / `0.9 0.08 85` | `bg-tool-yellow-bg`, `border-tool-yellow-border`, `text-tool-yellow-fg` |

Shared card icon accents: `--tool-icon-accent` (`#8270e8` Light / `#a99bff` Dark) and `--tool-sparkle` (`#ffa982` Light / `#ffb896` Dark).

---

## 4. Neutral Image Viewport & Transparency Checkerboard

Image preview containers, `BeforeAfterSlider`, and Konva stages (`MaskEditor`, `ThumbnailComposer`) must use a chroma-free neutral backdrop in both themes so edited photo brightness and color balance are perceived accurately without UI color cast:

| Token / Utility | Light (`:root`) | Dark (`.dark`) | Usage |
| :--- | :--- | :--- | :--- |
| `--viewport` / `--viewport-foreground` | `oklch(0.89 0 0)` / `oklch(0.24 0 0)` | `oklch(0.32 0 0)` / `oklch(0.92 0 0)` | Center image/canvas stage backdrop (`bg-viewport text-viewport-foreground`) |
| `--checkerboard-a` / `--checkerboard-b` | `oklch(0.82 0 0)` / `oklch(0.91 0 0)` | `oklch(0.36 0 0)` / `oklch(0.45 0 0)` | Alpha-transparency tile colors |
| `@utility bg-checkerboard` | `16px × 16px` `repeating-conic-gradient` | `16px × 16px` `repeating-conic-gradient` | Transparent PNG/WebP previews (`/remove-bg`, `/convert`, `/enhance`) |

---

## 5. Typography & Root Font-Size Scale (`FR-SET-04`)

### Root Font-Size Scale Contract (for `M0-FE-02`)
`Settings` persists a `fontSize` preference (`'sm' | 'md' | 'lg'`) synced to `<html data-font-size="...">`. Because all Tailwind text and workspace tokens use `rem`, updating `data-font-size` scales the entire desktop UI smoothly without reload:

| Attribute Value | Root `font-size` | Computed Base (`1rem`) | Target Use |
| :--- | :---: | :---: | :--- |
| `data-font-size="sm"` | `87.5%` | `14px` | High-density / compact desktop workspaces (1366×768) |
| `data-font-size="md"` *(default)* | `100%` | `16px` | Standard Windows 10/11 desktop (`>= 1024×700`) |
| `data-font-size="lg"` | `112.5%` | `18px` | Accessibility / readability preference |

### Semantic Type Roles
| Role | Tailwind Classes | Notes |
| :--- | :--- | :--- |
| **Workspace Tool Title** | `text-base font-semibold tracking-tight` | Single-line truncated in top header (`56px`) |
| **Section / Panel Heading** | `text-sm font-semibold` | `OptionsSidebar` groups, Settings tab headings |
| **Body / Control Label** | `text-sm font-medium` / `text-sm` | Form labels, buttons, select items |
| **Helper / Metadata** | `text-xs text-muted-foreground` | Accepted extensions, model disk size, paths |
| **Numeric Readouts** | `text-xs` or `text-sm` + `tabular-nums` | Byte sizes, `%` savings, `WxH` px, `Tile 4/16`, elapsed timer |

---

## 6. Radius & Workspace Dimension Tokens

- **Border Radius Scale** (`--radius: 0.625rem`): `rounded-sm` (`0.375rem`), `rounded-md` (`0.5rem`), `rounded-lg` (`0.625rem` — cards, dropzone), `rounded-xl` (`0.875rem` — modals/sheets).
- **Shared Workspace Spacing Tokens** (consumed via `h-workspace-*` / `w-workspace-*` in `M0-FE-03`, detailed in [Navigation & Layouts](./navigation-and-layouts.md)):
  - `--workspace-header-h: 3.5rem` (`56px`)
  - `--workspace-sidebar-w: 21rem` (`336px`)
  - `--workspace-toolbar-h: 2.75rem` (`44px`)
  - `--workspace-strip-h: 5.5rem` (`88px`)

---

## 7. Paper (`paper.design`) Token Synchronization

- **Authoritative Runtime Source**: [src/app.css](../../../src/app.css) (`:root`, `.dark`, `@theme inline`, `html[data-font-size]`) is the single source of truth for shipped CSS tokens.
- **Sync to Paper (`M0-UX-04`)**: Mirror the Tailwind v4 token set into the `Musseum Image Generator` Paper file using Paper MCP `create_tokens` / `set_tokens` under standard Tailwind v4 namespaces (`--color-*`, `--spacing-*`, `--radius-*`, `--font-*`) so Paper artboards and code share identical token names.
- **Drift Detection & Typography Normalization**: Check `contentHash.tokens` and `get_tokens({ format: "tailwind" })` before exporting styles from Paper, and normalize legacy prototype fonts (`Open Sans`, `Poppins`, `Roboto`, etc.) to `Inter Variable` (`--font-sans`). Full workflow: [Paper MCP Workflow](./paper-mcp-workflow.md).

[← Back to PRD Index](../README.md)
