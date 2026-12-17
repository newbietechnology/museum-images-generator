# Project Rules — Museum Image Generator

Ruleset for AI coding agents on `museum-image-generator` (Tauri 2 + Rust + Svelte 5 / SvelteKit + Tailwind v4 + Konva + Paraglide + local ONNX/GGUF AI).

Specs: `docs/PRD.md` (`docs/prd/`) and `docs/ARCHITECTURE.md`.

---

## 1. Planning & Approval Gates

1. **Require a written plan and explicit user approval before editing** when a task:
   - Creates or modifies `>= 3` files.
   - Changes Tauri IPC commands, event payloads (`job://progress`, `model://download-progress`), or Rust–TS DTO contracts.
   - Adds, removes, or upgrades any dependency (`package.json`, `src-tauri/Cargo.toml`) or sidecar binary.
   - Edits config or security files (`src-tauri/tauri.conf.json`, `src-tauri/capabilities/*.json`, `project.inlang/settings.json`, `svelte.config.js`, `.github/workflows/*`).
   *Reason: Prevents multi-file rework and unintended contract or security regressions.*
2. **Tasks under the threshold** (`< 3` files, no contract/config/dependency changes) may execute directly if unambiguous.
3. **Keep plans <= 15 lines**: list exact files, contract deltas, and verification commands.
4. **Never guess on missing or contradictory requirements.** Ask up to 3 targeted questions first.

---

## 2. Scope Control, Token Efficiency & File Access

1. **Stay strictly within the request.** Never refactor unrelated code, reformat untouched files, or build deferred roadmap items (text-to-image, macOS/Linux, cloud AI) unless asked.
2. **Targeted reads only**: Inspect only files tied to the task, its boundary (`src/lib/ipc/`, `src-tauri/src/model/`), or `docs/ARCHITECTURE.md`. Never recursively scan `node_modules/`, `src-tauri/target/`, `.svelte-kit/`, `build/`, or `.git/`. *Reason: Eliminates wasted tokens and slow scans.*
3. **Never hand-edit generated or lock files**: `src/lib/paraglide/**`, `pnpm-lock.yaml`, `src-tauri/Cargo.lock`, `src-tauri/gen/**`.
4. **Workspace-only writes**: Never create or edit project files outside the repository root.
5. **Respect v1.0 batch scope**: `/compress`, `/convert`, and `/remove-bg` support batch/folder; `/enhance` and `/remove-object` are single-image only unless explicitly re-scoped.

---

## 3. Code Style, Naming & Module Boundaries

### Frontend (`src/`)
1. **Svelte 5 Runes only** (`$state`, `$derived`, `$effect`, `$props`). Do not add legacy Svelte 4 `writable`/`readable` stores.
2. **Strict TypeScript**: Ban `any` in IPC payloads, stores, and props. Mirror Rust DTOs in `src/lib/types/`.
3. **Zero pixel crunching or AI in JS**: All image codecs, resizing, and AI run in Rust. Render local previews via Tauri `convertFileSrc` (asset protocol), never Base64 IPC blobs. *Reason: Keeps UI at 60fps and idle RAM < 200 MB.*
4. **Layer boundaries**:
   - `src/routes/**/+page.svelte`: Thin route views; no raw `invoke()` calls.
   - `src/lib/components/ui/**`: Domain-agnostic `shadcn-svelte` primitives; zero business logic or IPC.
   - `src/lib/ipc/**`: Exclusive gateway calling `@tauri-apps/api/core` (`invoke`) and `@tauri-apps/api/event` (`listen`).
   - `src/lib/stores/*.svelte.ts`: Rune stores synced with Rust config/events.
5. **Naming**: `PascalCase.svelte` (components), `kebab-case` (route folders), `camelCase.ts` (utils), `*.svelte.ts` (Rune stores).
6. **Zero hardcoded UI copy**: Route every label, tooltip, and error through Paraglide keys in `languages/en/*.json` and `languages/id/*.json` (`<namespace>_<feature>_<element>`). *Reason: Enforces `en`/`id` parity in CI.*
7. **DPI-safe Konva exports**: Normalize `devicePixelRatio` in `MaskEditor` and `ThumbnailComposer` so exported masks and `1280x720` thumbnails align 1:1 with source pixels at 125%/150% Windows scaling.

### Backend (`src-tauri/src/`)
8. **3-layer Rust boundaries**:
   - `commands/`: Thin `#[tauri::command]` handlers validating input and delegating to `services/`.
   - `services/`: Pure domain engines (`job_queue`, `compress`, `convert`, `ort_runtime`, `vlm_runtime`, `sidecar_yt`, `model_manager`, `config_store`, `file_ops`) testable without a window.
   - `model/`: `serde` DTOs, model catalog, `ExecutionProvider`, `AppError`.
9. **Off-main-thread execution**: Run image, AI, and sidecar tasks via Tokio `spawn_blocking`/Rayon; poll `CancellationToken` between batch items and upscale tiles.
10. **Atomic writes & overwrite safety**: Write outputs to `.tmp` then rename, honoring conflict policy (`Auto-rename (1)` default). Never silently overwrite source files.

---

## 4. Security, Secrets, AI Boundary & Dependencies

1. **Strictly embedded local AI only**:
   - Run inference exclusively via `ort` (ONNX: DirectML -> CPU fallback) and embedded `llama.cpp` (GGUF).
   - Never add cloud AI SDKs, API keys, or HTTP inference endpoints (including `localhost` OpenAI-compatible servers).
   - Remove `keyring` from `src-tauri/Cargo.toml` during M0 and never re-add it.
2. **Restricted outbound network**: `reqwest` and sidecars may access the network **only** to (a) download verified models in `model_manager.rs` and (b) fetch YouTube metadata/streams or update `yt-dlp`. Never upload user images or send telemetry.
3. **Mandatory SHA-256 check**: Verify every downloaded `.onnx`/`.gguf` against `manifest.json` before moving from `.part`; delete mismatches immediately.
4. **Least-privilege Tauri config**:
   - Never widen `src-tauri/capabilities/default.json` to unrestricted `fs` (`**`) or arbitrary shell commands. Scope `fs` to `$APPDATA`, `$APPCACHE`, `$APPCONFIG`, and dialog-selected paths; scope `shell` solely to `yt-dlp` and `ffmpeg`.
   - Replace `"csp": null` in `src-tauri/tauri.conf.json` with a strict CSP allowing only `self`, `ipc:`, and `asset:`/`http://asset.localhost`.
5. **Secrets hygiene**: Never hardcode tokens, signing passwords, or keys. Never read or print `.env*` files unless explicitly asked.
6. **Dependency & licensing gate**:
   - Require approval before adding any npm package (`pnpm add`) or crate (`Cargo.toml`).
   - **Banned licenses**: Never add non-commercial AI models (e.g., **RMBG-1.4/2.0**) or GPL binaries. Use **LGPL-only** `ffmpeg` (no `--enable-gpl`) and permissive models (`MIT`, `Apache-2.0`, `BSD-3-Clause`). *Reason: Preserves open-source and commercial distribution options.*
   - Never bundle AI weights in the installer (base Windows installer target `< 40 MB`).

---

## 5. Error Handling & Logging

1. **Typed Rust errors**: Every Tauri command returns `Result<T, AppError>` (`thiserror` + `serde::Serialize`) with a stable `code` (`ErrImageDecode`, `ErrModelMissing`, `ErrModelChecksum`, `ErrGpuExecution`, `ErrYtUnavailable`, `ErrCancelled`).
2. **No panics in runtime code**: Ban `.unwrap()`, `.expect()`, `panic!()`, and `todo!()` under `src-tauri/src/**` (permitted only in `#[cfg(test)]`). *Reason: A Rust panic terminates the entire desktop app.*
3. **Graceful GPU fallback**: Catch DirectML errors in `ort_runtime.rs`, log a warning, and fall back to CPU EP.
4. **Frontend error mapping**: `src/lib/ipc/client.ts` catches all IPC rejections and maps `error.code` to `languages/{locale}/errors.json` with a recovery action (Retry, Download Model, Switch to CPU).
5. **Clean logs**: Remove `console.log` before completion. Never log image contents, personal directory listings, or cookies; log only error codes, job IDs, durations, and sanitized paths.

---

## 6. Testing & Verification Commands

**Never claim completion without running applicable checks below and confirming exit code `0`.** Report exact commands and results; if a command cannot run, state why.

### Existing Commands
- **Package manager**: Use `pnpm` only (never `npm`/`yarn`).
- **Frontend typecheck**: `pnpm check`
- **Frontend lint**: `pnpm lint`
- **Frontend build**: `pnpm build`
- **i18n completeness**: `pnpm check:i18n`
- **i18n string lint**: `pnpm lint:i18n`
- **Rust check**: `cargo check --manifest-path src-tauri/Cargo.toml`
- **Rust format check**: `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`
- **Rust clippy**: `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`
- **Rust tests**: `cargo test --manifest-path src-tauri/Cargo.toml`
- **Desktop bundle**: `pnpm tauri build` (only for packaging/release checks)

### Not Yet Configured (`TODO`)
- `TODO`: Frontend unit tests (`pnpm test` via Vitest + `@testing-library/svelte` — M0 `M0-QA-01`).
- `TODO`: Frontend formatter (`pnpm format` via Prettier — decide if adopted).
- `TODO`: Windows E2E tests (`WebdriverIO` + `tauri-driver` — M5 `M5-QA-02`).
- `TODO`: Rust benchmarks (`cargo bench --manifest-path src-tauri/Cargo.toml` via Criterion).

---

## 7. Destructive Actions (Files, Storage & Git)

1. **All Git write commands require explicit user approval.** Read-only commands (`git status`, `git diff`, `git log`) are allowed. Never run `git commit`, `git branch`, `git checkout`, `git switch`, `git merge`, `git rebase`, `git reset`, `git push`, `git tag`, or `git clean` unless explicitly requested in the current turn.
2. **File deletion**: Never delete user-authored source, docs, `languages/`, or `static/` files without confirmation. Never run recursive force-deletes on workspace roots or parent paths.
3. **Storage & database hygiene**:
   - No SQL/external database exists in v1.0; local state lives in `$APPCONFIG/settings.json` (write atomically via `.tmp` + rename).
   - Auto-delete YouTube temp videos in `$APPCACHE/yt_sessions/<uuid>/` on completion, cancel, error, or exit.
   - Block `delete_model` while an active job uses that model.

---

## 8. After Two Failed Attempts

If a fix, build, test, or check fails **twice** for the same root cause:
1. **Stop immediately.** Do not attempt a third blind edit, add lint suppressions (`eslint-disable`, `#[allow(...)]`), weaken tests, or bypass checks.
2. **Report concisely** with:
   - Exact error output from both attempts.
   - Root-cause hypothesis with exact file paths and line numbers.
   - 2–3 concrete options with trade-offs for the user to choose from.

---

## 9. Final Report Format

Keep final responses concise and factual (never paste whole files or restate unchanged specs). Use this structure:

```markdown
### Summary
- 1–3 bullets stating what changed and why.

### Files Changed
- `path/to/file` — brief description (clickable link).

### Verification
- `<exact command>` — PASS / FAIL / NOT RUN (reason).

### Risks / Follow-ups (omit if none)
- Blockers, TODOs, or next step.
```
