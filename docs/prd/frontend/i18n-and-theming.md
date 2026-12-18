# Frontend: i18n (Paraglide) & Theme Implementation

| Field | Value |
| :--- | :--- |
| **Domain** | `frontend/` · [PRD Index](../README.md) |
| **Scope** | Paraglide `en`/`id` locale configuration, JSON message namespaces, runtime switching, and Light/Dark/System theme sync |

**Related docs**: [UI Design System](../ui/design-system.md) · [UI Copy & i18n Guidelines](../ui/interactions-a11y-i18n.md) · [Settings Feature](../features/settings.md) · [i18n Validation Gates](../testing/testing-strategy.md)

---

## 1. i18n with Paraglide (`en` & `id`)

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

## 2. Theme Implementation

- Supports `'light' | 'dark' | 'system'`.
- On startup and on `Settings` change, a helper resolves `'system'` via `window.matchMedia('(prefers-color-scheme: dark)')` and toggles the `dark` class on `document.documentElement` (and synchronizes Tauri window theme if supported).
- Subscribe to `matchMedia` `change` events while mode is `'system'`.

[← Back to PRD Index](../README.md)
