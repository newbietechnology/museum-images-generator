# Backend: Sidecars, Model/Config Storage, Runtime Hooks & Security

| Field | Value |
| :--- | :--- |
| **Domain** | `backend/` · [PRD Index](../README.md) |
| **Scope** | `ort_runtime`/`vlm_runtime` integration hooks, `yt-dlp`/LGPL `ffmpeg` sidecar hygiene, `model_manager.rs`, `config_store.rs`, Tauri security capabilities/CSP, and dependency supply-chain integrity |

**Related docs**: [Model Catalog & Licensing](../model/catalog-and-licensing.md) · [Inference Pipelines](../model/inference-pipelines.md) · [Hardware & Budgets](../model/hardware-and-budgets.md) · [YouTube Thumbnail Feature](../features/youtube-thumbnail.md) · [Settings Feature](../features/settings.md)

---

## 1. Inference & VLM Runtimes (Backend Integration Overview)

- **`ort_runtime.rs`**: Caches loaded `ort::Session` instances keyed by `(model_id, execution_provider)`. Selects **DirectML → CPU** automatically on Windows (`Auto` mode) and unloads idle sessions after a configurable timeout (default `120s`) or memory pressure.
- **`vlm_runtime.rs`**: Runs quantized GGUF Vision-Language Models (`SmolVLM-500M`, `SmolVLM2-2.2B`, `Qwen3-VL-2B`, optional `Qwen3-VL-4B` — all Apache-2.0) via one-shot `llama.cpp` (`b13718` CLI flags: `--single-turn` + `--no-display-prompt` for text-only `llama-cli`, `--mmproj-offload`/`--no-mmproj-offload` for multimodal `llama-mtmd-cli`) solely during `/thumbnail` analysis, `Edit With AI`, and `Generate Video Title`, probing `--list-devices` to promote `0`-device GPU packs (e.g., ROCm on RDNA 4 / Windows) to an installed Vulkan GPU pack, scoping `ErrGpuExecution` strictly to real GPU failures, and unloading immediately when done so peak VRAM stays within `<= 6 GB`.
- **`sd_runtime.rs` *(Optional `P1`)*:** Manages optional local `stable-diffusion.cpp` (`MIT`) packs to run Apache-2.0 `FLUX.2-klein-4B` (`Q4_K_M` GGUF + pruned `Qwen3-4B`, VAE tiling + layer offloading, `<= 6 GB` VRAM) only after `vlm_runtime` and `ort_runtime` unload, then unloads immediately post-render.
- *Full model specs, pre/post-processing, tiling, and prompt templates are detailed in [Inference Pipelines](../model/inference-pipelines.md) and [Model Catalog & Licensing](../model/catalog-and-licensing.md).*

---

## 2. Sidecar Orchestration & Temp Hygiene (`services/sidecar_yt.rs`)

- **Configuration**: Register `yt-dlp` and an **LGPL-compiled `ffmpeg`** (without `--enable-gpl` codecs) under `bundle.externalBin` in `tauri.conf.json` using `tauri-plugin-shell`.
- **Decoupled Video vs. Caption Invocations**: `build_download_args` downloads the controlled `<= 720p` video-only stream without subtitle flags (both during Step 1 `yt_prepare_youtube_video` preview staging and fallback downloads), while `build_caption_args` fetches at most **1** concrete language track separately as best-effort inside `run_yt_analyze_job` (`yt-dlp --skip-download`, `20s` timeout) that logs `[WARN]` and degrades to `YtTranscript::empty()` on `HTTP 429` or subtitle errors instead of aborting video ingestion. `JobKind::YtAnalyze` sends single-item `inputs` (`[normalizedUrl]` or `[localVideoSourcePath]`) with optional `session_id`, `local_video_path`, `manual_take_timestamps` (`<= 6`), and `face_path` in `options`.
- **Step 1 Video Staging, LGPL `ffmpeg` Probing & Retry Preservation**: For Step 1 (`Video Edit`), local videos (`.mp4`, `.mkv`, `.webm`, `.mov`) are validated and copied read-only into `app_cache_dir/yt_sessions/<uuid>/media/` (`yt_prepare_local_video`), while YouTube URLs auto-download a `<= 720p` video-only preview into the same `YtSessionStore` / `YtSessionTempDir` registry (`yt_prepare_youtube_video`, cancellable via `yt_cancel_preview_download`). Metadata (`duration_sec`, `width`, `height`, `codec`) is probed using the already-bundled LGPL `ffmpeg` (`-hide_banner -i`, zero `ffprobe` sidecar). The user's original local source file is strictly read-only and never modified or deleted; the frontend retains `localVideoSourcePath` so retrying a cancelled or failed local-video job cleanly re-stages from the untouched original file.
- **Temp Directory Hygiene**: Each `/thumbnail` session (both YouTube preview downloads and local video copies) creates an isolated UUID directory under `app_cache_dir/yt_sessions/<uuid>/` owned by `YtSessionTempDir` inside `YtSessionStore` (bounded FIFO cap of 4 staged sessions). Automatic cleanup deletes the cached video file and temporary session artifacts once **analysis and thumbnail generation finish**, as well as on cancellation, failure, source switch, unmount, RAII `Drop` guard, app shutdown, or startup orphan sweep.
- **Sidecar Updating**: `update_ytdlp` runs `yt-dlp -U` (or fetches verified binary release into writable app data bin folder so updates work without admin elevation in `Program Files`).

---

## 3. Model Manager, Runtime Extension Packs & Config Persistence

- **Model Manager (`services/model_manager/{mod.rs, manifest.rs, download.rs}`)**: Lives in the shared platform layer (`services/` + `model/` + `commands/`, **not** `features/settings/`). Uses a **3-tier manifest strategy** in `manifest.rs`: (1) embedded `src-tauri/resources/model_manifest.json` (`include_str!`) for offline/first-run fallback, (2) `$APPDATA/models/manifest_cache.json` when valid and carrying a newer `manifest_version`, and (3) unauthenticated public remote sync from this repository's `main` raw `model_manifest.json` (auto-updated via weekly GitHub Action PRs from curated Hugging Face repos). Downloads weights in `download.rs` with `reqwest` streaming (`Range` header resume support), computes streaming **SHA-256** (`sha2` crate), and verifies checksum before promoting `.part` into the canonical `model_storage_dir`.
- **Canonical `model_storage_dir` Single Source of Truth**: `settings.json` (`model_storage_dir`) is locked as the **single canonical base path** for storing downloaded AI models and resolving model files during rendering (`model_manager.rs`, `ort_runtime.rs`, and `vlm_runtime.rs`). When `model_storage_dir` is unset, it defaults to `$APPDATA/models/`; changing the folder via Settings → Model (**Change Folder**) migrates or re-indexes models and updates `settings.json` atomically.
- **Runtime Manager (`runtime_manager.rs`)**: Manages third-party downloadable runtime extension packs (`CPU`/`ROCm`/`Vulkan`/`CUDA` `llama.cpp`, plus optional `P1` `stable-diffusion.cpp` packs) across `Stable` and `Beta` update channels, runs the host `GPU survey` and CPU architecture/SIMD (`x86_64`, `AVX`, `AVX2`) + RAM/VRAM probe, and enforces mandatory **SHA-256 verification before archive extraction or binary execution** (deleting tampered `.part`/archives immediately on mismatch). Verified packs are installed into isolated versioned folders under `$APPDATA/runtimes/<runtime_id>/<version>/`.
- **Config Persistence (`config_store.rs`)**: Stores `settings.json` atomically in `app.path().app_config_dir()` (theme, locale, font size, execution provider, canonical `model_storage_dir`, active runtime selection, runtime auto-update toggle & update channel, default output dir, suffix pattern, max concurrent jobs, recent history metadata).

---

## 4. Security, Capabilities & `tauri.conf.json` Hardening

- **Capabilities (`src-tauri/capabilities/default.json`)**: Currently uses broad defaults (`fs:default`, `dialog:default`, `opener:default`). Harden to least privilege:
  - Scope `fs` access strictly to `$APPDATA/**`, `$APPCACHE/**`, `$APPCONFIG/**`, and paths explicitly granted by user interaction via `tauri-plugin-dialog` / drag-and-drop.
  - Add scoped `shell:allow-execute` permissions strictly for the `yt-dlp` and `ffmpeg` sidecar names.
- **Content Security Policy (`src-tauri/tauri.conf.json`)**: Explicit strict CSP allowing `self`, `img-src 'self' asset: http://asset.localhost blob: data:`, `media-src 'self' asset: http://asset.localhost blob:` (required for Step 1 `<video src={convertFileSrc(...)}>` playback of staged `$APPCACHE/yt_sessions/**` previews), and `connect-src 'self' ipc: http://ipc.localhost` while blocking arbitrary remote scripts.

---

## 5. Dependency Security & Supply-Chain Integrity

All third-party dependencies across **Rust/Cargo (`src-tauri/Cargo.toml`)** and **Frontend/Node (`package.json` via `pnpm`)** must obey strict supply-chain controls:

1. **Verified & Industry-Standard Registries Only**: Install only well-known, widely adopted, and actively maintained industry-standard crates/packages from official registries (**`crates.io`** and **`npm`** via `pnpm`). Packages with unknown origins, unverified maintainers, suspiciously low adoption, or abandoned repositories are strictly forbidden.
2. **Anti-Malware & Typosquatting Protection**: Before adding any dependency, verify the exact package/crate spelling, official upstream repository URL, verified publisher/maintainer identity, healthy download count, and recent commit/release activity to prevent typosquatting and supply-chain malware.
3. **Mandatory Vulnerability Auditing (Zero Critical/High Tolerance)**: Run **`cargo audit`** / **`cargo deny`** (Rust) and **`pnpm audit --audit-level=high`** (Frontend / npm advisory database) on dependency additions, upgrades, and releases. Maintain **zero tolerance** for known Critical/High CVEs or malware advisories—block installation or merge until remediated or replaced.
4. **Lockfile & Version Pinning**: Commit and maintain authoritative lockfiles (**`src-tauri/Cargo.lock`** and **`pnpm-lock.yaml`**) and enforce reproducible builds (`--locked` / `--frozen-lockfile`). Installing arbitrary unpinned packages directly from untrusted Git URLs, raw HTTP tarballs, or unverified third-party binaries is prohibited.
5. **Explicit Approval Gate**: Automated agents and contributors must never silently install a new third-party dependency. Every proposed addition requires explicit pre-approval documenting the **exact package name**, **purpose**, **official source/repository URL**, **permissive OSI license**, and **security justification** (adoption, maintenance, typosquatting, and CVE audit check).

[← Back to PRD Index](../README.md)
