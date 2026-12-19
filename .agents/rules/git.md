---
trigger: always_on
description: Mandatory Git Branch Guard, startup remote sync (git fetch / conditional git pull), Git write-command approval gate, CHANGELOG entry format, and destructive file deletion safety rules.
---

# Git & Destructive-Action Rules

Always-active safeguards preventing direct edits on `main`/`master`, unapproved Git mutations, and accidental file loss.

---

## 1. Mandatory Git Branch Guard

- **Branch Naming Formula**: `<type>/<task-id-lowercase>` — derived strictly from the exact Task ID in [ROADMAP.md](../../docs/prd/ROADMAP.md), converted to lowercase.

| Task Category / Intent | `<type>` Prefix | Example (`ROADMAP.md` → Branch) |
| :--- | :--- | :--- |
| `DEVOPS` | `chore/` | `M0-DEVOPS-01` → `chore/m0-devops-01` |
| `QA` | `test/` | `M0-QA-01` → `test/m0-qa-01` |
| `UX` / `UI` | `feat/` or `ui/` | `M0-UX-01` → `feat/m0-ux-01` |
| `BE` / `FE` / `AI` / feature tasks | `feat/` | `M0-BE-01` → `feat/m0-be-01` |
| Bug fixes | `fix/` | Bug fix task → `fix/<task-id-lowercase>` |

- **Strict Verification Before Execution**: **ALWAYS** run `git branch --show-current` (read-only) **before** planning or editing any file, and verify the active branch matches `<type>/<task-id-lowercase>` (or ends with the exact lowercase Task ID from `ROADMAP.md`).
- **NEVER** edit files directly on `main` or `master`.
- **Hard Stop on Mismatch**: If the active branch is `main`, `master`, or does not match the current Task ID, **STOP immediately** before touching any files. Propose switching to/creating the exact matching branch (`git switch -c <type>/<task-id-lowercase>` or `git switch <type>/<task-id-lowercase>`) and wait for user confirmation — or switch immediately only if the user already instructed/confirmed it in the current turn.

---

## 2. Startup Remote Sync (`/start-task`)

When `/start-task` begins, **ALWAYS** sync remote tracking refs before planning or branching:

1. **Always fetch first**: Run `git fetch` (updates remote-tracking refs only; never modifies local branches or the working tree). If `git fetch` fails (e.g., offline or auth error), report the error and **STOP & ASK** before continuing.
2. **Check upstream status**: Run `git status --porcelain=v2 --branch` and inspect `# branch.upstream`, `# branch.ab +<ahead> -<behind>`, and any uncommitted file entries:
   - **No upstream configured** (no `# branch.upstream`): Do **NOT** run `git pull`; note no upstream is set and continue.
   - **Up to date (`behind == 0`)**: Do **NOT** run `git pull`; continue directly.
   - **Behind upstream (`behind > 0`, `ahead == 0`, clean working tree)**: Run `git pull --ff-only` to fast-forward to remote.
   - **Diverged (`ahead > 0` and `behind > 0`) or dirty working tree while behind**: Do **NOT** run `git pull`; **STOP & ASK** the user how to reconcile (commit/stash, rebase, or merge).

---

## 3. Git Command Decision Matrix

| Git Operation | Examples | Policy |
| :--- | :--- | :--- |
| **Read-Only Inspection & Fetch** | `git status`, `git status --porcelain=v2 --branch`, `git diff`, `git log`, `git branch --show-current`, `git fetch` | **ALWAYS ALLOWED** — run freely without asking (updates remote-tracking refs only, never local branches or working tree). |
| **Conditional Startup Pull (`/start-task`)** | `git pull --ff-only` | **ALLOWED ONLY** during `/start-task` after `git fetch` confirms `behind > 0`, `ahead == 0`, and a clean working tree. **NEVER** run `git pull` when `behind == 0` or no upstream exists; **STOP & ASK** if diverged or dirty. |
| **Any Other Git Write / History Mutation** | `git pull` (outside `/start-task` or non-FF), `git commit`, `git branch` (create/delete), `git checkout`, `git switch`, `git merge`, `git rebase`, `git reset`, `git push`, `git tag`, `git clean`, `git stash drop` | **STOP & ASK** — prohibited unless explicitly instructed by the user in the current turn. |

- **ALWAYS** use Conventional Commits when drafting commit messages for the user (`feat(scope): ...`, `fix(scope): ...`, `chore(scope): ...`, `docs(scope): ...`). See [cicd-pipeline.md](../../docs/prd/testing/cicd-pipeline.md).

---

## 4. File Deletion & Workspace Boundaries

- **STOP & ASK** before deleting any user-authored source file, documentation file, `languages/` file, or `static/` asset.
- **NEVER** run recursive force-deletes (`Remove-Item -Recurse -Force`) on workspace roots or parent directories.
- **NEVER** create or edit project files outside the repository root (`d:\laragon\www\museum-images-generator`).

---

## 5. Mandatory CHANGELOG Entry Format

- Every approved [ROADMAP.md](../../docs/prd/ROADMAP.md) task logged in [CHANGELOG.md](../../CHANGELOG.md) under `## [Unreleased]` **MUST** use this exact format with a relative link back to `ROADMAP.md`:
  - ``- **[YYYY-MM-DD] [`TASK-ID`](./docs/prd/ROADMAP.md)** — Concise summary of the approved change.``
- For non-task maintenance entries (no `ROADMAP.md` Task ID), **ALWAYS** use `CHORE`, `DOCS`, or `SETUP` **without** a link:
  - ``- **[YYYY-MM-DD] `CHORE`** — Concise summary of the maintenance change.``
  - ``- **[YYYY-MM-DD] `DOCS`** — Concise summary of the documentation update.``
  - ``- **[YYYY-MM-DD] `SETUP`** — Concise summary of the setup or tooling change.``
- `YYYY-MM-DD` is the task approval/completion date, and `./docs/prd/ROADMAP.md` is resolved relative to repo-root `CHANGELOG.md`.

**Related rules**: [core-workflow.md](./core-workflow.md) · [testing.md](./testing.md)
