---
description: Orient a new chat session to start the next unchecked task in ROADMAP.md
---

We are starting a new task session. Do NOT write any code yet.

0. **Branch Check** ([git.md](../rules/git.md)): Run `git branch --show-current`. If the current branch is `main` or `master`, STOP immediately and propose creating/switching to a task-named branch (e.g., `feat/<task-id-lowercase>` or `chore/<task-id-lowercase>`) for user confirmation before doing any edits.
1. Read [core-workflow.md](../rules/core-workflow.md), [README.md](../../docs/prd/README.md), and [ROADMAP.md](../../docs/prd/ROADMAP.md) to orient yourself, plus ONLY the matching domain rule file under `.agents/rules/` (`ui-frontend.md`, `backend.md`, `security-ai.md`, or `testing.md`).
2. Identify the next unchecked task in `docs/prd/ROADMAP.md` (or the specific task requested by the user).
3. Using the Context Routing table, list and read ONLY the minimal PRD file(s) required for this single task.
4. Briefly propose your execution plan (files to inspect/reuse, files to create/modify, and verification checks).

Stop and wait for my approval before writing any code.