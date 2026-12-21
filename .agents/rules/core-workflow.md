---
trigger: always_on
description: Universal operational rulebook for Museum Image Generator covering minimal PRD context routing, anti-slop discipline, approval gates, two-strike escalation, post-approval sync, and report format.
---

# Core Workflow & Decision Rules

Universal operating rules for AI coding agents on `museum-image-generator` (Tauri 2 + Rust + Svelte 5 / SvelteKit + Tailwind v4 + Konva + Paraglide + embedded local ONNX/GGUF AI).

---

## 1. Rulebook Index (Load Only What Matches Your Task)

| Rule File | Mode | Read When |
| :--- | :--- | :--- |
| [git.md](./git.md) | `always_on` | **Every turn** — startup remote sync (`git fetch` + conditional `git pull`), branch guard (`main`/`master` block), Git write approval, file deletion safety. |
| [ui-frontend.md](./ui-frontend.md) | `model_decision` | Editing `src/**`, `languages/**`, `project.inlang/**`, Konva editors, `shadcn-svelte` UI, or working with Paper (`paper.design`) MCP design-to-code/authoring. |
| [backend.md](./backend.md) | `model_decision` | Editing `src-tauri/**` Rust commands, features, services, models, job queues, image codecs, or sidecars. |
| [security-ai.md](./security-ai.md) | `model_decision` | Touching AI models (`ort`/`llama.cpp`), `reqwest`, `Cargo.toml`/`package.json`, `capabilities/`, `tauri.conf.json`, or licenses. |
| [testing.md](./testing.md) | `model_decision` | Writing tests, configuring CI, or running verification gates before completing any task. |

---

## 2. Minimal Context Loading (Do NOT Read Everything)

- **ALWAYS** read [docs/prd/README.md](../../docs/prd/README.md) **first** before planning or coding, find the matching row in its **AI Agent Context Routing** table, and load **ONLY** those exact atomic `.md` files.
- **ALWAYS** consult [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md) only when checking folder placement or cross-layer flows.
- **NEVER** bulk-read unrelated PRD folders, load specs "just in case", or recursively scan `node_modules/`, `src-tauri/target/`, `.svelte-kit/`, `build/`, or `.git/`.
- **NEVER** load [product-overview.md](../../docs/prd/product-overview.md) or [risks-dependencies.md](../../docs/prd/risks-dependencies.md) unless the task explicitly involves KPIs, licensing, or product scope decisions.

---

## 3. Anti-Slop, Reuse First & Scoped Refactoring

- **ALWAYS** inspect existing files in the target folder (`src/lib/`, `src/lib/components/`, `src/lib/hooks/`, `src-tauri/src/`) **before** creating anything new; reuse existing helpers, hooks, `shadcn-svelte` primitives, Rune stores, DTOs, and Rust `features/`/`services/`.
- **ALWAYS** keep `src/routes/**/+page.svelte` modular via **component-blocking** (split large or distinct UI sections into `src/lib/components/<route-name>/<ComponentName>.svelte`, e.g., `home/`, `settings/`), and extract reusable route UI hooks/composables into `src/lib/hooks/*.svelte.ts` (Svelte 5 Runes) instead of writing them inline in `src/routes/`.
- **ALWAYS** extract pure, stateless helper functions reused by **2 or more files** into `src/lib/utils/<domain>.ts` (FE — keeping `src/lib/utils.ts` strictly as the `shadcn-svelte` `cn` shim with no `utils/index.ts`) or `src-tauri/src/utils/` (BE), and centralize all shared frontend TypeScript types/DTOs in `src/lib/types/` (never duplicated inline).
- **ALWAYS** keep changes minimal and behavior-preserving: refactor messy or overly long code **ONLY** inside the files directly touched by the current task.
- **NEVER** write placeholder code, empty stubs, `todo!()`, `TODO` filler implementations, fake/mock functions (unless explicitly approved), unused imports, dead variables, or stray `console.log` statements.
- **NEVER** hand-edit generated or lock files: `src/lib/paraglide/**`, `pnpm-lock.yaml`, `src-tauri/Cargo.lock`, `src-tauri/gen/**`.
- **NEVER** refactor unrelated files, reformat untouched code, or implement deferred v1.1/v2.0 features (text-to-image, macOS/Linux, cloud AI).

---

## 4. Approval Gates, Execution Discipline & Escalation

- **ALWAYS** begin `/start-task` with `git fetch` and an upstream check (`git status --porcelain=v2 --branch`): run `git pull --ff-only` **only** if local is behind upstream (`behind > 0`, `ahead == 0`, clean tree); **never** run `git pull` when there are no new remote commits or no upstream (see [git.md](./git.md)).
- **ALWAYS** execute **ONE** task at a time from [docs/prd/ROADMAP.md](../../docs/prd/ROADMAP.md) (following its **Automated Task Execution Protocol** and loading only that task's `Context` PRD files).

### Decision Matrix: Proceed vs. Stop & Ask

| Condition | Action |
| :--- | :--- |
| `< 3` files, unambiguous, no contract/dep/config/security edits, NOT on `main`/`master` | **Proceed directly** and verify before reporting. |
| Creates/modifies `>= 3` files | **STOP & ASK** with a plan (`<= 15` lines: files, contract deltas, verification commands). |
| Changes Tauri IPC commands, event payloads, or Rust–TS DTO contracts | **STOP & ASK** with plan + exact contract delta. |
| Adds, removes, or upgrades any dependency (`package.json`, `Cargo.toml`) or sidecar | **STOP & ASK** — never silently install; list exact package name, purpose, official source/repo, OSI license, and security/typosquatting/CVE justification (see [security-ai.md](./security-ai.md)). |
| Modifies config or security files (`tauri.conf.json`, `capabilities/*.json`, `project.inlang/settings.json`, `.github/workflows/*`) | **STOP & ASK** with plan before editing. |
| Requirements are missing or contradictory | **STOP & ASK** up to 3 targeted clarifying questions. Never guess. |
| Same root cause fails **twice** (fix, build, test, or lint) | **STOP & ASK** immediately with exact errors from both attempts, root-cause hypothesis (`file:line`), and 2–3 recovery options. Never weaken checks to force green. |

### Post-Approval Sync (Mandatory)
- **ALWAYS** after the user approves a completed roadmap task, **automatically** mark it `- [x]` in [docs/prd/ROADMAP.md](../../docs/prd/ROADMAP.md) and log a concise entry (including the Task ID) under `## [Unreleased]` in [CHANGELOG.md](../../CHANGELOG.md).

---

## 5. Final Report Format

- **ALWAYS** end implementation turns concisely (no raw file dumps) using this structure:
  - **Summary**: 1–3 bullets of what changed and why.
  - **Files Changed**: clickable file links + brief note.
  - **Verification**: exact commands run (`PASS` / `FAIL` / `NOT RUN (reason)`).
  - **Follow-ups** *(omit if none)*: blockers or next `ROADMAP.md` task.
