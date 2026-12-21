---
trigger: model_decision
description: Security, secrets, Tauri capabilities/CSP, dependency supply-chain integrity & licensing, and strictly embedded local AI boundary rules for Museum Image Generator.
---

# Security, Licensing & Local AI Boundary Rules

Apply these rules whenever adding dependencies, editing `tauri.conf.json` / `capabilities/`, touching network code (`reqwest`/sidecars), or working on AI models and inference runtimes.

**PRD Context**: [backend/sidecars-storage-security.md](../../docs/prd/backend/sidecars-storage-security.md) · [model/catalog-and-licensing.md](../../docs/prd/model/catalog-and-licensing.md) · [model/hardware-and-budgets.md](../../docs/prd/model/hardware-and-budgets.md) · [risks-dependencies.md](../../docs/prd/risks-dependencies.md)

---

## 1. Strictly Embedded Local AI Boundary

- **ALWAYS** run all AI inference locally via embedded `ort` (ONNX Runtime: **DirectML GPU → CPU fallback**) and local `llama.cpp` runtime extension packs (GGUF: `CPU`, `ROCm`, `Vulkan`, `CUDA`) verified and managed by `services/runtime_manager.rs`.
- **ALWAYS** resolve and load local AI model weights strictly from the canonical `model_storage_dir` configured in `$APPCONFIG/settings.json` (never from ad-hoc/untracked paths).
- **ALWAYS** catch DirectML initialization or runtime GPU errors in `ort_runtime.rs`, log a warning, and fall back gracefully to the CPU Execution Provider.
- **NEVER** add cloud AI SDKs, cloud API keys, or external/HTTP inference connectors (including `localhost` OpenAI-compatible servers such as LM Studio).
- **NEVER** use or re-add `keyring` in `src-tauri/Cargo.toml` (remove the legacy `keyring` entry during `M0-BE-01`).
- **NEVER** bundle or call dev-time MCP servers (such as `paper` for `paper.design` UI specs) inside the shipped Tauri desktop runtime — MCP integrations remain strictly dev/design-time IDE tooling.

---

## 2. Outbound Network & Integrity Controls

| Outbound Target | Policy | Mandatory Safeguard |
| :--- | :--- | :--- |
| Model Manager downloads (`reqwest`) | **ALLOWED** | Resumable stream to `.part` + mandatory **SHA-256** verification against `manifest.json` before promoting into canonical `model_storage_dir`; delete immediately on mismatch. |
| Third-party Runtime Extension Packs (`runtime_manager.rs`) | **ALLOWED** | Resumable stream to `.part` + mandatory **SHA-256 verification before archive extraction or binary execution** against pinned `Stable`/`Beta` runtime manifest; delete immediately on mismatch and **NEVER** execute unverified runtime binaries. |
| YouTube metadata/stream (`yt-dlp`) & `yt-dlp` update | **ALLOWED** | Display ToS creator-use notice; auto-delete temp video streams post-session. |
| User-initiated support ticket (`submit_support_ticket`) | **ALLOWED (Opt-out default)** | Requires explicit user submit; attaches only sanitized `app.log` tail + zero-secret system diagnostics when `includeLog` is checked; uses `MIG_SUPPORT_ENDPOINT` env var (`MockSupportTransport` when unset) — **NEVER** hardcode SMTP credentials in the client. |
| User images, prompts, analytics, or telemetry | **NEVER ALLOWED** | Zero background upload of user files; zero telemetry by default (optional screenshot attached only on explicit support submit). |

---

## 3. Tauri Capabilities, CSP & Secrets Hygiene

- **NEVER** widen `src-tauri/capabilities/default.json` to unrestricted filesystem (`fs:allow-read-all` / `**`) or arbitrary shell commands. Scope `fs` strictly to `$APPDATA`, `$APPCACHE`, `$APPCONFIG`, and dialog/drop-granted paths; scope `shell` solely to `yt-dlp` and `ffmpeg` sidecars.
- **NEVER** ship with `"csp": null` in `src-tauri/tauri.conf.json`. Enforce an explicit strict CSP allowing only `self`, `ipc:`, and `asset:`/`http://asset.localhost`.
- **NEVER** hardcode secrets, tokens, signing passwords, or private keys in code, configs, or logs, and **NEVER** read or print `.env*` files unless explicitly requested by the user.

---

## 4. Dependency Security, Supply-Chain Integrity & Licensing Gate

### 4.1 Supply-Chain & Package Governance (Rust / Cargo & Node / pnpm)
- **Verified & Industry-Standard Only**: Install **only** well-known, widely adopted, and actively maintained industry-standard crates/packages from official registries (`crates.io` for Rust, `npm` registry via `pnpm` for Frontend/Node). **Strictly forbid** packages with unknown origins, unverified maintainers, suspiciously low adoption, or abandoned/unmaintained repositories.
- **Anti-Malware & Typosquatting Protection**: Before proposing or adding any dependency, explicitly verify:
  1. Exact package/crate spelling (guarding against typosquatting/combosquatting).
  2. Official source repository URL and verified publisher/maintainer identity.
  3. Healthy download count / community adoption and recent commit/release activity.
- **Vulnerability Auditing (Zero Tolerance)**: Mandate security audits — **`cargo audit`** / **`cargo deny`** for Rust (`src-tauri/`) and **`pnpm audit --audit-level=high`** (npm advisory database; never run `npm` or `yarn` directly) for Frontend. Enforce **zero tolerance** for known **Critical** or **High** CVEs and malware advisories; block installation or merge until patched, upgraded, or replaced.
- **Lockfile & Version Pinning**: Keep committed lockfiles (**`src-tauri/Cargo.lock`** and **`pnpm-lock.yaml`**) authoritative and enforce reproducible builds (`--locked` / `--frozen-lockfile`). **Strictly prohibit** installing arbitrary unpinned packages directly from untrusted Git URLs, raw HTTP tarballs, or unverified third-party binaries.
- **Mandatory AI Agent Approval Gate**: **NEVER** silently install, upgrade, or remove any third-party dependency (`pnpm add`, `src-tauri/Cargo.toml` edit, or sidecar). Always **STOP & ASK** first with an explicit summary listing:
  1. **Package / Crate Name & Version** (exact registry identifier + pinned version/range)
  2. **Purpose** (why existing dependencies/stdlib are insufficient)
  3. **Official Source** (`crates.io` / `npmjs.com` + upstream repository URL & maintainer)
  4. **License** (OSI-permissive verification)
  5. **Security Justification** (adoption/maintenance check, typosquatting verification, and clean CVE/advisory status)

### 4.2 Licensing & Binary Size Constraints
- **NEVER** add **non-commercial** AI models (explicitly banned: **RMBG-1.4**, **RMBG-2.0**) — default models must use permissive OSI licenses (`MIT`, `Apache-2.0`, `BSD-3-Clause`). Verify `Qwen2.5-VL-3B` license metadata before shipping.
- **NEVER** bundle GPL-licensed binaries; use **LGPL-only** `ffmpeg` builds (no `--enable-gpl` codecs) and include LGPL notices in Settings → About.
- **NEVER** bundle AI model weights inside the installer (base Windows installer target `< 40 MB`).

**Related rules**: [backend.md](./backend.md) · [core-workflow.md](./core-workflow.md)
