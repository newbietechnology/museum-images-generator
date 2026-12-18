---
trigger: always_on
description: Mandatory Git Branch Guard, Git write-command approval gate, and destructive file deletion safety rules.
---

# Git & Destructive-Action Rules

Always-active safeguards preventing direct edits on `main`/`master`, unapproved Git mutations, and accidental file loss.

---

## 1. Mandatory Git Branch Guard

- **ALWAYS** run `git branch --show-current` (read-only) **before** planning or modifying any code or docs for a task.
- **NEVER** edit files directly on `main` or `master`.
- **STOP & ASK** immediately before editing any files if the current branch is `main` or `master`: propose a task-named branch (`git switch -c feat/<task-id-lowercase>` or `git switch -c chore/<task-id-lowercase>`, e.g., `chore/m0-devops-01`) and ask the user to confirm the branch name before switching (or switch immediately if the user already specified the branch name in the current turn).

---

## 2. Git Command Decision Matrix

| Git Operation | Examples | Policy |
| :--- | :--- | :--- |
| **Read-Only Inspection** | `git status`, `git diff`, `git log`, `git branch --show-current` | **ALWAYS ALLOWED** — run freely without asking. |
| **Any Git Write / History Mutation** | `git commit`, `git branch` (create/delete), `git checkout`, `git switch`, `git merge`, `git rebase`, `git reset`, `git push`, `git tag`, `git clean`, `git stash drop` | **STOP & ASK** — prohibited unless explicitly instructed by the user in the current turn. |

- **ALWAYS** use Conventional Commits when drafting commit messages for the user (`feat(scope): ...`, `fix(scope): ...`, `chore(scope): ...`, `docs(scope): ...`). See [cicd-pipeline.md](../../docs/prd/testing/cicd-pipeline.md).

---

## 3. File Deletion & Workspace Boundaries

- **STOP & ASK** before deleting any user-authored source file, documentation file, `languages/` file, or `static/` asset.
- **NEVER** run recursive force-deletes (`Remove-Item -Recurse -Force`) on workspace roots or parent directories.
- **NEVER** create or edit project files outside the repository root (`d:\laragon\www\museum-images-generator`).

**Related rules**: [core-workflow.md](./core-workflow.md) · [testing.md](./testing.md)
