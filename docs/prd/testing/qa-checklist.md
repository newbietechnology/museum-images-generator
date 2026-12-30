# Testing: Manual QA Matrix & v1.0 Release Checklist

| Field | Value |
| :--- | :--- |
| **Domain** | `testing/` · [PRD Index](../README.md) |
| **Scope** | Pre-release M5 hardware/DPI/offline/locale QA matrix and final v1.0 release sign-off checklist |

**Related docs**: [Testing Strategy](./testing-strategy.md) · [CI/CD Pipeline & DoD](./cicd-pipeline.md) · [ROADMAP](../ROADMAP.md) · [Risks & Dependencies](../risks-dependencies.md)

---

## 1. Manual QA Matrix (Pre-Release M5)

| Dimension | Coverage Matrix |
| :--- | :--- |
| **OS Versions** | Windows 10 (22H2 x64), Windows 11 (23H2/24H2 x64) |
| **GPU / Hardware** | Intel Integrated (Iris Xe/UHD), AMD Radeon, NVIDIA GeForce (DirectML), + forced CPU-only on 8 GB RAM |
| **DPI Scaling** | `100%`, `125%`, `150%` (specifically verifying Konva `MaskEditor` & `ThumbnailComposer` 1:1 exports) |
| **Network States** | Airplane mode / Offline (all tools except `/thumbnail` + Model downloads); mid-download disconnect & resume |
| **Locales & Themes** | `en` + Light, `en` + Dark, `id` + Light, `id` + Dark (check layout overflow on longer Indonesian strings) |

---

## 2. v1.0 Release Checklist

- [ ] All P0 `FR-*` acceptance criteria verified in M5 QA pass.
- [ ] Windows `.msi` and `.exe` (NSIS) installers build cleanly and size `< 40 MB`.
- [ ] Installer signed with valid Windows code-signing certificate (SmartScreen check passed).
- [ ] Offline test passed for Compress, Convert, Remove BG, Upscale, Erase, and Settings.
- [ ] `BiRefNet-lite`, `realesr-general-x4v3`, `RealPLKSR`, `LaMa`, `YuNet`, `SmolVLM-500M` / `SmolVLM2-2.2B` / `Qwen3-VL-2B` download & SHA-256 verification tested against live Hugging Face URLs.
- [ ] `/thumbnail` 6-screen Paper flow (`process 1`–`4` → `result` → `Edit`), optional user face harmonization, custom instructions + multi-output (`1–10`), `16:9`/`9:16` export `< 2 MB`, `<= 6 GB` VRAM sequential peak, and zero leftover temp videos verified.
- [ ] LGPL `ffmpeg` notice & third-party licenses visible in Settings → About.
- [ ] Dependency supply-chain security audits pass cleanly (`pnpm audit --audit-level=high`, `cargo audit` / `cargo deny`) with zero Critical/High CVEs, committed lockfiles (`pnpm-lock.yaml`, `src-tauri/Cargo.lock`), and zero unverified/unpinned external sources.
- [ ] Crash-free rate `>= 99%` across 10–15 beta testers.

---

## Tasks

- QA tasks across `M0`–`M5`: [ROADMAP.md](../ROADMAP.md) (filter `QA` tasks: `M0-QA-01`, `M1-QA-01`..`M1-QA-03`, `M2-QA-01`, `M3-QA-01`, `M4-QA-01`, `M5-QA-01`..`M5-QA-04`).

[← Back to PRD Index](../README.md)
