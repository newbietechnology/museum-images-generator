# Risks, Dependencies, Open Questions & Glossary

| Field | Value |
| :--- | :--- |
| **Module** | `risks-dependencies` |
| **Version** | 0.2 |
| **Status** | Draft |
| **Owner Role** | Engineering Lead / PM |
| **Last Updated** | 2026-12-18 |

**Purpose & Audience**: Consolidates project risks and mitigations, third-party crate/NPM/sidecar/model licenses, unresolved product/operational decisions, and a shared terminology glossary. Intended for PM, Legal/Compliance, and Engineering Leads.

**Related documents**: [README Index](./README.md) · [Product Overview](./product-overview.md) · [Backend Architecture & Cargo](./backend/architecture-and-modules.md) · [Backend Sidecars & Security](./backend/sidecars-storage-security.md) · [AI Catalog & Licensing](./model/catalog-and-licensing.md) · [ROADMAP](./ROADMAP.md)

---

## 1. Risk Register & Mitigations

| Risk | Likelihood | Impact | Mitigation |
| :--- | :---: | :---: | :--- |
| **Slow AI inference / OOM on low-end 8 GB laptops** | High | High | Default to lightweight models (`BiRefNet-lite`, `realesr-general-x4v3`, `MI-GAN`, `SmolVLM-500M`); enforce tiled inference for upscaling; unload idle sessions; provide explicit `CPU` / light-model profiles. |
| **Model license incompatibility (Commercial vs. NC)** | Medium | High | Maintain explicit OSI-permissive `license` allowlist (`MIT`, `Apache-2.0`, `BSD-3-Clause`) in Model Registry; strictly exclude non-commercial/restricted models (**RMBG-1.4 / RMBG-2.0**, **Qwen2.5-VL-3B-Instruct** Qwen Research License, **ZHKKKe/Harmonizer** CC BY-NC-SA 4.0); use verified Apache-2.0 `SmolVLM` / `SmolVLM2-2.2B` / `Qwen3-VL-2B|4B` and optional `P1` `FLUX.2-klein-4B`. |
| **YouTube breaking `yt-dlp` extraction or ToS concerns** | High | Medium | Decouple `yt-dlp` as an updatable sidecar with 1-click update in Settings; display clear creator-use disclaimer; auto-delete temp video files immediately after session. |
| **DirectML GPU driver crashes on older Windows GPUs** | Medium | High | Wrap `ort` DirectML initialization in a probe/fallback guard that drops back to CPU gracefully and saves user override in Settings (`Execution Provider`). |
| **Installer or sidecar bloat (`ffmpeg` + `yt-dlp`)** | Medium | Medium | Keep base installer `< 40 MB` by stripping Rust release binaries (`lto = true`, `strip = true` already configured in `Cargo.toml`) and optionally fetching sidecars on first `/thumbnail` use if combined size exceeds budget. |
| **`ffmpeg` GPL vs. LGPL licensing compliance** | Medium | High | Use strictly **LGPL-built** shared/dynamic `ffmpeg` sidecar binary without `--enable-gpl` codecs (e.g., omit `libx264`/`libx265`; only frame decoding is needed) and include LGPL notice/source link in About. |
| **Supply-chain compromise, typosquatting, or vulnerable dependencies (Cargo / npm)** | Medium | High | Restrict installations to verified, widely adopted, actively maintained `crates.io` and `npm` (via `pnpm`) packages; verify exact spelling, official repo URL, publisher, downloads, and recent commits; enforce committed lockfiles (`Cargo.lock`, `pnpm-lock.yaml`) with zero untrusted Git URLs/binaries; mandate `cargo audit` / `cargo deny` & `pnpm audit --audit-level=high` (zero Critical/High CVEs); require explicit pre-approval before adding any new dependency. |
| **Team capacity slippage across 13 weeks** | Medium | Medium | Clear P0/P1 cut lines (see [ROADMAP](./ROADMAP.md)): if M3/M4 slip, defer P1 items (`whisper.cpp`, manual mask brush, target-size mode, `x4plus_anime`) to v1.1 without delaying v1.0. |

---

## 2. Dependencies & Licensing

| Component | Package / Binary | License | Usage in Project |
| :--- | :--- | :--- | :--- |
| **App Framework** | Tauri v2 (`tauri`, `dialog`, `fs`, `opener`, `shell`) | MIT / Apache-2.0 | Desktop runtime, IPC, native dialogs, Explorer reveal, sidecars. |
| **Frontend Stack** | Svelte 5, SvelteKit, Tailwind 4, `shadcn-svelte`, `bits-ui`, `lucide-svelte` | MIT / ISC | Application UI, routing, theming. |
| **Canvas Editor** | `konva`, `svelte-konva` | MIT | Erase object mask drawing & YouTube thumbnail composer. |
| **i18n** | `@inlang/paraglide-js` | Apache-2.0 | Compile-time type-safe localization (`en`, `id`). |
| **Image Processing (Rust)** | `image`, `mozjpeg`, `oxipng`, `webp` (`libwebp`), `ravif` | MIT / Apache-2.0 / BSD-3-Clause / ISC | Decode/encode, resize, compress, convert. |
| **ONNX Inference** | `ort` (ONNX Runtime) | MIT / Apache-2.0 | Runs Remove BG, Upscale, Inpaint, Face Detection locally. |
| **Local VLM & Generative Runtimes** | `llama.cpp` (`MIT`), optional `P1` `stable-diffusion.cpp` (`MIT`) | MIT | Runs GGUF VLMs (`SmolVLM`/`Qwen3-VL`) and optional `P1` `FLUX.2-klein-4B` locally (`<= 6 GB` VRAM sequential). |
| **Networking** | `reqwest` | MIT / Apache-2.0 | Model downloads in Model Manager & metadata/update checks. *(Remove unused `keyring` crate.)* |
| **YouTube & Video Sidecars** | `yt-dlp` (Unlicense), `ffmpeg` (**LGPL v2.1+ build**) | Unlicense / LGPL | Stream/metadata fetch & frame extraction (no GPL codecs). |
| **AI Model Weights** | BiRefNet-lite (MIT), IS-Net (Apache-2.0), Real-ESRGAN (BSD-3-Clause), RealPLKSR (MIT), MI-GAN (MIT), LaMa (Apache-2.0), YuNet (MIT), SmolVLM / SmolVLM2-2.2B (Apache-2.0), Qwen3-VL-2B / 4B (Apache-2.0), optional `P1` FLUX.2-klein-4B (Apache-2.0) | Permissive OSI | Downloaded on demand by user with SHA-256 verification; licenses displayed in Model Manager. |

### 2.1 Dependency Security & Supply-Chain Governance

Every Rust crate (`crates.io`) and Frontend/Node package (`npm` registry via `pnpm`) must satisfy all five supply-chain controls prior to installation or merge (see [Sidecars, Storage & Security §5](./backend/sidecars-storage-security.md#5-dependency-security--supply-chain-integrity)):

- **Verified & Industry-Standard Only**: Allow only widely adopted, actively maintained official-registry packages; forbid unknown origins, unverified maintainers, suspiciously low adoption, or abandoned repositories.
- **Anti-Malware & Typosquatting Check**: Verify exact package name, official repository URL, publisher identity, download volume, and recent commit activity before installation.
- **Mandatory Vulnerability Auditing**: Enforce `cargo audit` / `cargo deny` (Rust) and `pnpm audit --audit-level=high` (Frontend) with **zero tolerance** for known Critical/High CVEs or malware advisories.
- **Lockfiles & Pinning**: Commit `src-tauri/Cargo.lock` and `pnpm-lock.yaml`; forbid unpinned installs from untrusted Git URLs or unverified third-party binaries.
- **Explicit Approval Gate**: Never silently install any third-party dependency without first presenting package name, purpose, official source, license, and security justification for review.

---

## 3. Open Questions

1. **Distribution & Commercial Model**: Will Museum Image Generator be distributed as free open-source software, freeware, or a commercial/paid product? *(Determines final eligibility for borderline research-licensed models such as certain Qwen variants and clarifies `ffmpeg` distribution obligations.)*
2. **Windows Code Signing**: Who owns or will purchase the Windows Authenticode / EV code-signing certificate (or Azure Trusted Signing) for v1.0 MSI/NSIS installers to avoid SmartScreen warnings?
3. **Default First-Launch Language**: Should the fallback default language (when OS locale is neither `id` nor `en`) be **English (`en`)** or **Bahasa Indonesia (`id`)**?
4. **Opt-In Crash Diagnostics**: Should v1.0 remain strictly zero-telemetry, or include an **opt-in** local crash dump exporter ("Save Diagnostic Zip" for bug reports)?
5. **Final Brand Spelling**: Confirm official product branding across UI, installer, and store listings: **"Museum Image Generator"** (matches `package.json` and `tauri.conf.json`) vs. **"Musseum Image Generator"**.

---

## 4. Glossary

- **ONNX (Open Neural Network Exchange)**: Open standard format for representing machine learning models so they run across runtimes and hardware accelerators without Python.
- **EP (Execution Provider)**: Hardware backend plugin used by ONNX Runtime—e.g., **DirectML** (Windows GPU acceleration across NVIDIA/AMD/Intel), **CoreML** (Apple Silicon), or **CPU**.
- **VLM (Vision-Language Model)**: Multimodal AI model capable of understanding both images (e.g., video frames) and text prompts (e.g., video title/description) simultaneously.
- **GGUF**: Compact binary file format used by `llama.cpp` to store quantized local language and vision-language models efficiently on consumer CPUs/GPUs.
- **Inpainting**: AI technique that reconstructs missing or masked-out regions of an image using surrounding visual context.
- **Sidecar**: Standalone external executable (such as `ffmpeg` or `yt-dlp`) bundled alongside a Tauri app and invoked safely as a managed child process.

---

## Tasks

- Risk mitigation & release-readiness tasks: [ROADMAP.md](./ROADMAP.md) (specifically `M0-BE-05`, `M5-BE-01`, `M5-DEVOPS-01`, `M5-QA-01`..`M5-QA-04`).

[← Back to index](./README.md)
