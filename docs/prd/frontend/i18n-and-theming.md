# Frontend: i18n (Paraglide) & Theme Implementation

| Field | Value |
| :--- | :--- |
| **Domain** | `frontend/` · [PRD Index](../README.md) |
| **Scope** | Paraglide `en`/`id` locale configuration, JSON message namespaces, runtime switching, and Light/Dark/System theme sync |

**Related docs**: [UI Design System](../ui/design-system.md) · [UI Copy & i18n Guidelines](../ui/interactions-a11y-i18n.md) · [Settings Feature](../features/settings.md) · [i18n Validation Gates](../testing/testing-strategy.md)

---

## 1. i18n with Paraglide (`en` & `id`)

- **Config Update**: Update `project.inlang/settings.json` from `locales: ["en", "es"]` to `locales: ["en", "id"]` (with `baseLocale: "en"`). Remove legacy `es` message artifacts.
- **Message Namespaces & Key Prefixes** (`pathPattern` in `project.inlang/settings.json`):
  - `./languages/{locale}/home.json` → `home_*` *(existing — navbar, hero, categories, tool catalog, pagination)*
  - `./languages/{locale}/settings.json` → `settings_*` *(existing — tabs, theme, language, font size, models, about)*
  - `./languages/{locale}/common.json` → `common_*` *(shared actions, dropzone, batch queue, output settings, viewer, standard states, maintenance)*
  - `./languages/{locale}/tools.json` → `tools_*` *(all 6 tool pages, options, warnings, and disclaimers)*
  - `./languages/{locale}/errors.json` → `errors_*` *(1:1 mapped backend `AppError.code` messages + recovery CTAs)*
- **Key Naming & Static Access Contract**: Every key follows `<namespace>_<scope>_<element>[_<variant>]` (`^[a-z][a-z0-9_]*$`), with canonical `id`/`en` copy and placeholder rules defined in [UI Copy Glossary & Paraglide Naming Guide](../ui/interactions-a11y-i18n.md#4-canonical-id--en-copy-glossary-fr-set-05). Never index `m[dynamicKey]()` — use static `m.*()` calls (typed `switch` / getter maps) in `src/lib/ipc/client.ts` and `tool-catalog.ts` so `paraglide/no-dynamic-message-access` passes.
- **Runtime Switching**: Store user locale in Rust config; on first launch check OS locale (`id*` → `id`, else `en`). Call Paraglide `setLocale(locale)` cleanly without full page reload.
- **Validation**: CI runs `pnpm check:i18n` (dual-locale key & `{param}` parity) and `pnpm lint:i18n` (`eslint.paraglide.config.mjs`) to block missing keys or dynamic message access.

---

## 2. Theme Implementation

- Supports `'light' | 'dark' | 'system'`.
- On startup and on `Settings` change, a helper resolves `'system'` via `window.matchMedia('(prefers-color-scheme: dark)')` and toggles the `dark` class on `document.documentElement` (and synchronizes Tauri window theme if supported).
- Subscribe to `matchMedia` `change` events while mode is `'system'`.

[← Back to PRD Index](../README.md)
