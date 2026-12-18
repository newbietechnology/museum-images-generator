---
description: Orient a new chat session to start the next unchecked task in ROADMAP.md
---

We are starting a new task session. Do NOT write any code yet.

0. **Strict Branch Check** ([git.md](../rules/git.md)): Run `git branch --show-current`. If the current branch is `main` or `master` (or does not match/end with the lowercase Task ID when already known), **HARD STOP** immediately — suggest or switch to the exact `<type>/<task-id-lowercase>` branch (`DEVOPS` → `chore/`, `QA` → `test/`, `UX`/`UI` → `feat/` or `ui/`, `BE`/`FE`/`AI` → `feat/`, bug fixes → `fix/`) before touching any files.
1. Read [core-workflow.md](../rules/core-workflow.md), [README.md](../../docs/prd/README.md), and [ROADMAP.md](../../docs/prd/ROADMAP.md) to orient yourself, plus ONLY the matching domain rule file under `.agents/rules/` (`ui-frontend.md`, `backend.md`, `security-ai.md`, or `testing.md`).
2. Identify the next unchecked task in `docs/prd/ROADMAP.md` (or the specific task requested by the user) and verify the active branch matches `<type>/<task-id-lowercase>` (or ends with `<task-id-lowercase>`). On any mismatch, **HARD STOP** immediately and suggest/confirm switching to `<type>/<task-id-lowercase>` before planning or editing any files.
3. Using the Context Routing table, list and read ONLY the minimal PRD file(s) required for this single task. For `UX` and `FE` tasks touching pages, shared components, or design tokens, also load [paper-mcp-workflow.md](../../docs/prd/ui/paper-mcp-workflow.md) and inspect the mapped Paper (`paper.design`) artboard via Paper MCP when available.
4. Briefly propose your execution plan (files to inspect/reuse, files to create/modify, and verification checks).

Stop and wait for my approval before writing any code.