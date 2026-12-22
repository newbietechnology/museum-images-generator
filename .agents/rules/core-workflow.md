---
trigger: always_on
description: Core workflow, partial reads, anti-slop, approval gates, reporting.
---

# Core Workflow
Stack: Tauri 2, Rust, Svelte 5/SvelteKit, Tailwind v4, Konva, Paraglide, local ONNX/GGUF AI.

## Context Hygiene & Partial Reads
- **DON'T** read `docs/prd/ROADMAP.md`, `CHANGELOG.md`, or `docs/prd/README.md` in full:
  - `ROADMAP.md`: grep Task ID → read sprint/task range only.
  - `CHANGELOG.md`: top 15–20 lines only.
  - `docs/prd/README.md`: Context Routing table only → load matching atomic PRDs (skip `product-overview.md`/`risks-dependencies.md` unless scope/KPIs/licenses apply; `docs/ARCHITECTURE.md` only for placement/cross-layer flows).
- **DO** search/outline large source files (`job_queue.rs`, etc.) first; read needed ranges only. **DON'T** scan `node_modules/`, `src-tauri/target/`, `.svelte-kit/`, `build/`, `.git/`.
- **DO** batch independent reads/checks/edits in parallel; run targeted tests before full suites; recommend `/compact` before `/git-commit` after ~15 turns.

## Anti-Slop, Reuse & Scope
- **DO** inspect target dirs first; reuse components, hooks, stores, DTOs, helpers, `features/`/`services/`. Component-block routes (keep `+page.svelte` thin; split sections into `components/<route>/`); extract 2+-file stateless helpers to `utils/`; refactor touched files only.
- **DON'T** write stubs, `todo!()`, `TODO` fillers, unapproved mocks, unused imports/vars, stray `console.log`, hand-edit generated/lock files (`src/lib/paraglide/**`, `pnpm-lock.yaml`, `src-tauri/Cargo.lock`, `src-tauri/gen/**`), or build v1.1/v2.0 scope (text-to-image, macOS/Linux, cloud AI).

## Approval Gates & Escalation
- Execute **1** `ROADMAP.md` task at a time; proceed directly only if `<3` files, unambiguous, no contract/dep/config/security edits, not on `main`/`master`.
- **STOP & ASK** before editing on: `>=3` files (`<=15`-line plan); IPC/event/DTO contract changes (plan + exact contract delta); dep/sidecar changes (`package.json`, `Cargo.toml` — `.agents/rules/security-ai.md`); config/security (`tauri.conf.json`, `capabilities/*.json`, `project.inlang/settings.json`, `.github/workflows/*`); ambiguous/contradictory reqs (`<=3` questions); 2× same root-cause failure (both errors, `file:line`, 2–3 options; never weaken checks).
- **Post-approval sync**: After user approves a completed task, run `.agents/workflows/finish-task.md`.

## Final Report
Concise: **Summary** (1–3 bullets), **Files Changed** (links), **Verification** (exact cmds + `PASS`/`FAIL`/`NOT RUN`), **Follow-ups** (if any).
