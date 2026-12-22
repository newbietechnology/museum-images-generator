---
trigger: model_decision
description: Security, secrets, capabilities/CSP, dependency supply-chain integrity & licensing, and local AI boundary rules.
---

# Security, Licensing & Local AI Rules
PRD pointers: `docs/prd/backend/sidecars-storage-security.md` · `docs/prd/model/{catalog-and-licensing,hardware-and-budgets}.md` · `docs/prd/risks-dependencies.md`.

## Local AI Boundary
- **DO** run AI strictly locally via embedded `ort` (DirectML GPU → CPU fallback) + local `llama.cpp` packs (`CPU`, `ROCm`, `Vulkan`, `CUDA`) via `services/runtime_manager.rs`, loading weights strictly from canonical `model_storage_dir` (`$APPCONFIG/settings.json`).
- **DO** catch DirectML init/runtime errors in `ort_runtime.rs`, log warning, fall back to CPU EP.
- **DON'T** add cloud AI SDKs/keys, external/HTTP inference (including `localhost` LM Studio), re-add `keyring` in `Cargo.toml`, or ship dev-time MCP servers (`paper`) in desktop runtime.

## Outbound Network & Integrity
- **Models & Runtime packs** (`reqwest`/`runtime_manager.rs`): Stream to `.part`; mandatory **SHA-256** verification against pinned manifest **before** promote/extract/execute; delete immediately on mismatch; **DON'T** run unverified binaries.
- **YouTube (`yt-dlp`)**: Show ToS creator-use notice; auto-delete temp videos post-session.
- **Support (`submit_support_ticket`)**: Explicit user submit only; attach sanitized `app.log` tail + zero-secret diagnostics only if `includeLog` checked; use `MIG_SUPPORT_ENDPOINT` (`MockSupportTransport` if unset); no hardcoded SMTP secrets.
- **DON'T** upload user images/prompts/analytics/telemetry in background (screenshot only on explicit support submit).

## Capabilities, CSP & Secrets
- **DON'T** widen `src-tauri/capabilities/default.json` (`fs:allow-read-all`, `**`, arbitrary shell). Scope `fs` strictly to `$APPDATA`, `$APPCACHE`, `$APPCONFIG`, and dialog/drop grants; scope `shell` solely to `yt-dlp` & `ffmpeg`.
- **DON'T** ship `"csp": null` in `src-tauri/tauri.conf.json`; enforce strict CSP (`self`, `ipc:`, `asset:`/`http://asset.localhost`).
- **DON'T** hardcode secrets/tokens/signing keys or read/print `.env*` unless explicitly asked.

## Supply-Chain & Licensing Gate
- **Vetted Official Only**: Widely adopted, maintained packages from `crates.io` or `npm` (`pnpm`) only. **DON'T** install unknown/abandoned deps, unpinned Git URLs, raw tarballs, or unverified binaries; verify spelling (anti-typosquat), repo/maintainer, adoption.
- **Lockfiles & Zero-CVE**: `src-tauri/Cargo.lock` & `pnpm-lock.yaml` are authoritative (`--locked`/`--frozen-lockfile`). Audit via `cargo audit` (`cargo deny` if configured) & `pnpm audit --audit-level=high` (never `npm`/`yarn`). **Zero tolerance** for Critical/High CVEs/malware.
- **STOP & ASK** before any dep/sidecar add/upgrade/remove with: (1) exact name & pinned version, (2) purpose, (3) official registry + repo/maintainer, (4) OSI-permissive license, (5) adoption/maintenance, typosquat check & clean CVE status.
- **Licenses & Size**: Ban non-commercial models (**RMBG-1.4**, **RMBG-2.0**); default models OSI-permissive (`MIT`, `Apache-2.0`, `BSD-3-Clause`; verify `Qwen2.5-VL-3B` before shipping). Bundle **LGPL-only** `ffmpeg` (no `--enable-gpl`) with notices in About. Never bundle model weights in installer (Windows base `< 40 MB`).
