# Project Operational Rulebook — Museum Image Generator

Strict operational rules for AI coding agents working on `museum-image-generator` (Tauri 2 + Rust + Svelte 5 / SvelteKit + Tailwind v4 + Konva + Paraglide + embedded local ONNX/GGUF AI).

---

## 1. Minimal Context Loading (Do NOT Read Everything)

- **ALWAYS** read `docs/prd/README.md` **first** before planning or coding, find the matching row in its **AI Agent Context Routing** table, and load **ONLY** those exact atomic `.md` files inside `docs/prd/{features,ui,frontend,backend,model,testing}/`.
- **ALWAYS** consult `docs/ARCHITECTURE.md` only when checking folder placement or cross-layer flows.
- **NEVER** bulk-read unrelated PRD folders, dump multiple specs "just in case", or recursively scan `node_modules/`, `src-tauri/target/`, `.svelte-kit/`, `build/`, or `.git/`.
- **NEVER** load `docs/prd/product-overview.md` or `docs/prd/risks-dependencies.md` unless the task explicitly involves KPIs, licensing, or product scope decisions.

---

## 2. Anti-Slop & Zero Redundancy

- **ALWAYS** inspect existing files in the target folder (`src/lib/`, `src/lib/components/ui/`, `src-tauri/src/`) **before** creating anything new, and reuse existing helpers, `shadcn-svelte` primitives, Rune stores, types, and Rust services.
- **NEVER** write placeholder code, empty stubs, `todo!()`, `TODO` filler implementations, fake/mock functions (unless the user explicitly approves mocking), unused imports, dead variables, or stray `console.log` statements.
- **NEVER** duplicate logic, DTO types, or UI primitives that already exist elsewhere in the repository.
- **NEVER** hand-edit generated or lock files: `src/lib/paraglide/**`, `pnpm-lock.yaml`, `src-tauri/Cargo.lock`, `src-tauri/gen/**`.

---

## 3. Clean Code, Safety, Boundaries & Scoped Refactoring

### Modularity, Types & Error Handling
- **ALWAYS** write clean, modular, strictly typed code with consistent naming (`PascalCase.svelte`, `kebab-case` routes, `camelCase.ts`, `*.svelte.ts` Rune stores, Rust `snake_case`).
- **ALWAYS** use Svelte 5 Runes (`$state`, `$derived`, `$effect`, `$props`) and strict TypeScript (zero `any`); mirror Rust DTOs in `src/lib/types/`.
- **ALWAYS** return typed `Result<T, AppError>` from every Tauri command, catch IPC failures in `src/lib/ipc/client.ts`, and map error codes to `languages/{en,id}/errors.json`.
- **NEVER** swallow errors silently (`catch {}`, ignored `Result`), use `.unwrap()` / `.expect()` / `panic!()` in `src-tauri/src/**` runtime paths (tests only), or bypass lint/type checks (`@ts-ignore`, `eslint-disable`, `#[allow(...)]`).

### Scoped Refactoring Only
- **ALWAYS** keep changes minimal and behavior-preserving: refactor messy, duplicated, or overly long code **ONLY** inside the files directly touched by the current task.
- **NEVER** refactor unrelated files, reformat untouched code, or implement deferred v1.1/v2.0 features (text-to-image, macOS/Linux, cloud AI).

### Architecture, Performance & Security Boundaries
- **ALWAYS** enforce layer boundaries:
  - Frontend: `src/routes/**` (thin views) → `src/lib/stores/*.svelte.ts` → `src/lib/ipc/**` (sole `invoke()`/`listen()` gateway). `src/lib/components/ui/**` stays domain-agnostic.
  - Backend: `src-tauri/src/commands/` (thin handlers) → `services/` (pure testable logic) → `model/` (`serde` DTOs & `AppError`).
- **ALWAYS** keep heavy image codecs, resizing, and AI off the webview and off the Rust main thread (Tokio `spawn_blocking`/Rayon + `CancellationToken`); serve previews via Tauri `convertFileSrc`, normalize `devicePixelRatio` on Konva exports, write files atomically (`.tmp` → rename), and route all UI strings through Paraglide (`languages/{en,id}/*.json`).
- **ALWAYS** enforce 100% embedded local AI only (`ort` DirectML → CPU fallback + embedded `llama.cpp` GGUF), verify SHA-256 on downloaded models, and auto-delete temp YouTube videos in `$APPCACHE/yt_sessions/<uuid>/`.
- **NEVER** add cloud AI SDKs, HTTP inference connectors (including `localhost` LLM servers), `keyring`, telemetry, non-commercial models (`RMBG-1.4/2.0`), GPL binaries (LGPL `ffmpeg` only), bundled AI weights in the installer (`< 40 MB` target), or unrestricted `fs`/`shell` capabilities / `"csp": null`.

---

## 4. Disciplined Execution, Gates & Verification

### Git Branch Guard
- **ALWAYS** run `git branch --show-current` (read-only) before planning or modifying any code/docs for a task.
- **NEVER** work directly on `main` or `master`.
- **STOP & ASK** immediately before editing any files if the current branch is `main` or `master`: propose a task-named branch (e.g., `git switch -c feat/<task-id-lowercase>` or `git switch -c chore/<task-id-lowercase>`, such as `chore/m0-devops-01`) and ask the user to confirm the branch name before switching (or switch immediately if the user already specified the branch name).

### One Task at a Time, Approval Gates & Post-Approval Sync
- **ALWAYS** execute **ONE** task at a time from `docs/prd/ROADMAP.md` (following its **Automated Task Execution Protocol**, loading only the task's `Context` PRD files, and honoring v1.0 batch rules: batch on `/compress`, `/convert`, `/remove-bg`; single-image on `/enhance`, `/remove-object`).
- **STOP & ASK** with a concise plan (`<= 15` lines: files, contract deltas, verification commands) before editing when a task:
  - Creates or modifies `>= 3` files.
  - Changes Tauri IPC commands, event payloads, or Rust–TS DTO contracts.
  - Adds, removes, or upgrades any dependency (`package.json`, `Cargo.toml`) or sidecar.
  - Modifies config or security files (`tauri.conf.json`, `capabilities/*.json`, `project.inlang/settings.json`, `.github/workflows/*`).
- **STOP & ASK** before running **ANY** Git write command (`commit`, `branch`, `checkout`, `switch`, `merge`, `rebase`, `reset`, `push`, `tag`, `clean`) or deleting user-authored files. Read-only Git (`status`, `diff`, `log`, `branch --show-current`) is allowed.
- **STOP & ASK** immediately after **2 failed attempts** on the same root cause—report exact errors, root-cause hypothesis (with file paths/lines), and 2–3 recovery options. Never force a green build by weakening tests or checks.
- **ALWAYS** after a completed roadmap task is approved by the user, **automatically** mark it `- [x]` in `docs/prd/ROADMAP.md` and log a concise entry (including the Task ID) under `## [Unreleased]` in `CHANGELOG.md`.

### Mandatory Verification Commands (Use `pnpm` Only)
- **NEVER** declare a task complete without running applicable checks below and observing exit code `0`:
  - Frontend: `pnpm check`, `pnpm lint`, `pnpm check:i18n`, `pnpm lint:i18n`, `pnpm build`
  - Backend: `cargo check --manifest-path src-tauri/Cargo.toml`, `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`, `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, `cargo test --manifest-path src-tauri/Cargo.toml`
  - Packaging (when relevant): `pnpm tauri build`
  - `TODO` (not yet configured): `pnpm test` (Vitest), `pnpm format` (Prettier), WebdriverIO E2E, `cargo bench` (Criterion).

### Concise Final Report Format
- **ALWAYS** end implementation turns with this compact structure (no raw file dumps):
  - **Summary**: 1–3 bullets of what changed and why.
  - **Files Changed**: clickable file links + brief note.
  - **Verification**: exact commands run with `PASS` / `FAIL` / `NOT RUN (reason)`.
  - **Follow-ups** *(omit if none)*: blockers or next `ROADMAP.md` task.
