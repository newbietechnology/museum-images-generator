# Frontend: State Management (Svelte 5 Runes) & Typed IPC Client

| Field | Value |
| :--- | :--- |
| **Domain** | `frontend/` · [PRD Index](../README.md) |
| **Scope** | Runes store architecture (`settings`, `jobs`, `models`, local route state) and TypeScript IPC client / `job://progress` contracts |

**Related docs**: [Backend IPC Commands & Events](../backend/ipc-commands-and-events.md) · [Backend Job Queue & Errors](../backend/job-queue-and-errors.md) · [Frontend Architecture](./architecture-and-folders.md)

---

## 1. State Management (Svelte 5 Runes)

- **Settings Store (`settings.svelte.ts`)**: Hydrated on app startup via `get_settings` IPC command. Mutations optimistically update reactive `$state` and persist via `update_settings`.
- **Jobs Store (`jobs.svelte.ts`)**: Subscribes once at root `+layout.svelte` to `job://progress` events, updating an internal `$state<Record<string, JobProgressEvent>>` map and exposing `$derived` selectors per tool route.
- **Models Store (`models.svelte.ts`)**: Caches `list_models` and listens to `model://download-progress`. Provides helper `isFeatureReady(feature)` so tools know immediately whether to render `ModelRequiredBanner`.
- **Local Route State**: Minimal, non-reusable transient UI state (such as canvas zoom, selected presets, and undo/redo stacks) lives inside the tool page or its decomposed component block (`src/lib/components/<route-name>/<ComponentName>.svelte`) rather than global stores.
- **Route Hooks (`src/lib/hooks/*.svelte.ts`)**: Any reusable reactive UI hook or composable logic used within a route (e.g., keyboard shortcuts, file dropzones, media queries, shared route interaction controllers) **must** be extracted into `src/lib/hooks/` using `.svelte.ts` (Svelte 5 Runes) instead of being written inline inside `src/routes/`.

---

## 2. Typed IPC Client Layer & Event Payloads

`src/lib/ipc/client.ts` wraps `@tauri-apps/api/core`'s `invoke` so every Rust `AppError` deserializes into a predictable `{ code, messageKey, message, recovery, details }` object mapped to Paraglide error messages, plus `extractIpcErrorDetail(details)` for surfacing optional sanitized backend error details in UI alerts (e.g., `ThumbnailComposerSidebar`).

### TypeScript Event Contract (`src/lib/types/ipc.ts`)

All shared IPC DTOs, command payloads, and store contracts **must** be centralized in `src/lib/types/` (never redefined inline across `.svelte`, `stores/`, `hooks/`, or `ipc/` files). Mirrors the Rust `job://progress` event payload:

```ts
export type JobKind =
  | 'upscale'
  | 'remove_bg'
  | 'compress'
  | 'convert'
  | 'inpaint'
  | 'yt_analyze';

export type JobStatus = 'queued' | 'running' | 'completed' | 'failed' | 'cancelled';

export interface JobProgressEvent {
  job_id: string;
  kind: JobKind;
  status: JobStatus;
  progress: number; // 0.0 to 1.0
  message_key: string;
  message_params?: Record<string, string | number>;
  item_index: number;
  item_total: number;
  result?: Record<string, unknown> | null;
  error_code?: string | null;
  error_message?: string | null;
}
```

[← Back to PRD Index](../README.md)
