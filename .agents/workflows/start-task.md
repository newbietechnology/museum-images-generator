---
description: Orient a new chat session to start the next unchecked ROADMAP.md task with minimal partial reads
---

Starting a new task session. Do **NOT** write code yet.

1. **Sync & Branch Guard** (`.agents/rules/git.md`): Run `git fetch` + `git status --porcelain=v2 --branch` (apply conditional `git pull --ff-only` only when clean & behind). **HARD STOP** on `main`/`master` or branch mismatch.
2. **Partial-Read Orientation** (`.agents/rules/core-workflow.md` — **no full reads**):
   - Grep `docs/prd/ROADMAP.md` for the target Task ID (or next `- [ ]`); read **only** that sprint/task range and confirm `dep:` tasks are `[x]`.
   - Read top 15–20 lines of `CHANGELOG.md` only if recent context is needed.
   - Read only the Context Routing table in `docs/prd/README.md`; load **only** matching atomic PRD file(s) + matching `.agents/rules/` domain rule.
   - For `UX`/`FE` tasks touching pages/components/tokens, load `docs/prd/ui/paper-mcp-workflow.md` and inspect the mapped Paper artboard via Paper MCP.
3. **Targeted Code Inspection**: Batch independent read-only checks in parallel; search/outline large source files and read needed ranges only.
4. **Plan & Stop**: Propose a `<= 15`-line plan (files to reuse/create/modify, contract deltas, verification) and wait for approval.
