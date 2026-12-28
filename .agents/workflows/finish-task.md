---
description: Post-approval ROADMAP/CHANGELOG sync format and pre-commit compaction check
---

Run after user approval of a completed task:

1. **Final Verification & Review**: Confirm relevant checks passed (per `.agents/rules/testing.md`) and run a quick diff check (`git status --short` + `git diff --stat`) to ensure no stray files or debug code remain
2. **ROADMAP**: Search Task ID in `docs/prd/ROADMAP.md` (no full read) and mark `- [x]`.
3. **CHANGELOG**: Read top 15–20 lines of `CHANGELOG.md` only; log under `## [Unreleased]`:
   - **Roadmap task**: ``- **[YYYY-MM-DD] [`TASK-ID`](./docs/prd/ROADMAP.md)** — Concise summary.``
   - **Maintenance (no link)**: ``- **[YYYY-MM-DD] `CHORE`** — Concise summary.`` (or `` `DOCS` `` / `` `SETUP` ``).
4. **Compaction**: If session exceeded ~15 turns, recommend `/compact` before `/git-commit`.
