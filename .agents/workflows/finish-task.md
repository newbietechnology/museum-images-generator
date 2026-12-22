---
description: Post-approval ROADMAP/CHANGELOG sync format and pre-commit compaction check
---

Run after user approval of a completed task:

1. **ROADMAP**: Search Task ID in `docs/prd/ROADMAP.md` (no full read) and mark `- [x]`.
2. **CHANGELOG**: Read top 15–20 lines of `CHANGELOG.md` only; log under `## [Unreleased]`:
   - **Roadmap task**: ``- **[YYYY-MM-DD] [`TASK-ID`](./docs/prd/ROADMAP.md)** — Concise summary.``
   - **Maintenance (no link)**: ``- **[YYYY-MM-DD] `CHORE`** — Concise summary.`` (or `` `DOCS` `` / `` `SETUP` ``).
3. **Compaction**: If session exceeded ~15 turns, recommend `/compact` before `/git-commit`.
