---
trigger: always_on
description: Single source of truth for Git Branch Guard, fetch/pull, write gates, deletion safety.
---

# Git & Safety Rules

## Branch Guard (Single Source of Truth)
- `<type>/<task-id-lowercase>` (`docs/prd/ROADMAP.md`): `DEVOPS`→`chore/`, `QA`→`test/`, `UX`/`UI`→`feat/`|`ui/`, `BE`/`FE`/`AI`→`feat/`, bugfix→`fix/`. For non-ROADMAP tasks, any non-`main`/`master` branch is valid.
- **DO** run `git branch --show-current` before planning/editing; verify match/suffix with lowercase Task ID when working a `ROADMAP.md` task.
- **DON'T** edit on `main`, `master`, or detached HEAD. On `main`/`master`, detached HEAD, or `ROADMAP.md` Task ID mismatch: **HARD STOP**, propose `git switch -c` / `git switch` (run immediately only if confirmed this turn).

## Git Commands
- **Allowed**: Read-only (`status`, `status --porcelain=v2 --branch`, `diff`, `log`, `branch --show-current`) + `git fetch` (**STOP & ASK** if fetch fails).
- **Conditional `/start-task` pull**: `git pull --ff-only` **ONLY** in `/start-task` when `# branch.upstream` exists, `behind > 0`, `ahead == 0`, clean tree. **DON'T** pull if `behind == 0`/no upstream; **STOP & ASK** if diverged/dirty while behind.
- **All other Git writes** (other `pull`, `add`, `commit`, `branch`, `checkout`, `switch`, `merge`, `rebase`, `reset`, `push`, `tag`, `clean`, `stash drop`): **STOP & ASK** unless instructed this turn. **NEVER** force-push `main`/`master`. Use Conventional Commits (`docs/prd/testing/cicd-pipeline.md`).

## Deletion & Workspace Safety
- **STOP & ASK** before deleting user-authored source, docs, `languages/`, or `static/`.
- **DON'T** run `rm -rf` or `Remove-Item -Recurse -Force` on workspace roots/parents or edit outside `d:\laragon\www\museum-images-generator`.
