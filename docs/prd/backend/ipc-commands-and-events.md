# Backend: Tauri IPC Command Catalog & Event Contracts

| Field | Value |
| :--- | :--- |
| **Domain** | `backend/` · [PRD Index](../README.md) |
| **Scope** | Complete Tauri IPC surface (`commands/*.rs`) and emitted event payloads (`job://progress`, `model://download-progress`, `runtime://download-progress`) |

**Related docs**: [Frontend State & IPC](../frontend/state-and-ipc.md) · [Job Queue & Errors](./job-queue-and-errors.md) · [Architecture & Modules](./architecture-and-modules.md)

---

## 1. Tauri IPC Command Catalog

| Command | Parameters | Returns | Emits Events |
| :--- | :--- | :--- | :--- |
| `enqueue_job` | `kind: JobKind, payload: JobPayload` | `JobHandle { job_id }` | `job://progress` |
| `cancel_job` | `job_id: String` | `bool` | `job://progress` (`cancelled`) |
| `list_jobs` | *(none)* | `Vec<JobSummary>` | — |
| `get_image_info` | `path: String` | `ImageInfo { width, height, format, size_bytes, has_alpha, preview_path }` *(post-EXIF-orientation dimensions & oriented cached preview)* | — |
| `save_images` | `target: SaveImagesTarget` (`single_file` or `directory` with `AutoRename`) | `SaveImagesResult { saved_count, saved_paths, destination, failures }` | — |
| `list_models` | *(none)* | `Vec<ModelInfo>` | — |
| `download_model` | `model_id: String` | `()` | `model://download-progress` |
| `cancel_model_download` | `model_id: String` | `bool` | `model://download-progress` |
| `delete_model` | `model_id: String` | `()` | — |
| `set_default_model` | `feature: String, model_id: String` | `()` | — |
| `import_model` | `feature: String, source_path: String` | `ModelInfo` | — |
| `get_settings` | *(none)* | `AppSettings` *(includes `execution_provider`, `performance_profile`: `eco` \| `balanced` \| `ultra`, `model_storage_dir`, `active_runtimes`, `max_concurrent_jobs`)* | — |
| `update_settings` | `patch: PartialAppSettings` | `AppSettings` | — |
| `get_hardware_info` | *(none)* | `HardwareInfo { cpu: { name, arch, simd_features, compatible }, ram_mb, vram_mb, gpus: Vec<GpuInfo>, directml_available, active_ep }` | — |
| `list_runtimes` | `channel: Option<RuntimeChannel>` | `Vec<RuntimePackInfo>` *(version, installed_version, description, release_notes, compatibility, size_bytes, backend_type)* | — |
| `install_runtime` | `runtime_id: String, channel: Option<RuntimeChannel>` | `RuntimePackInfo` *(resumable download + SHA-256 verify before extract)* | `runtime://download-progress` |
| `set_active_runtime` | `runtime_format: String, runtime_id: String` | `AppSettings` | — |
| `check_runtime_updates` | `channel: RuntimeChannel` | `Vec<RuntimeUpdateInfo>` | — |
| `yt_fetch_metadata` | `url: String` | `YtMetadata { id, title, description, duration_sec, chapters, captions_available, thumbnails }` | — |
| `yt_download_official_thumbnail` | `url: String, quality: String, output_dir: String` | `String` (saved path, atomic `AutoRename`) | — |
| `yt_generate_video_titles` | `session_id: String, thumbnail_headline: String, language: String` | `Vec<String>` (3–5 AI video title suggestions for `Edit`) | — |
| `yt_prepare_local_video` | `source_path: String` | `LocalVideoSession { session_id, staged_video_path, duration_sec, width, height, codec, file_name }` *(validates `.mp4`/`.mkv`/`.webm`/`.mov`, probes via bundled LGPL `ffmpeg` without `ffprobe`, & copies read-only into `$APPCACHE/yt_sessions/<uuid>/media/`)* | — |
| `yt_prepare_youtube_video` | `url: String` | `LocalVideoSession { session_id, staged_video_path, duration_sec, width, height, codec, file_name }` *(downloads `<= 720p` video-only stream into `$APPCACHE/yt_sessions/<uuid>/media/` for Step 1 `<video>` preview; captions stay decoupled; cancels any prior in-flight preview download)* | `yt://preview-download-progress` |
| `yt_cancel_preview_download` | *(none)* | `bool` *(immediately cancels active Step 1 YouTube preview download & cleans partial session dir via `Drop`)* | — |
| `yt_capture_timeline_take` | `session_id: String, timestamp_sec: f64` | `TimelineTake { take_id, timestamp_sec, preview_path }` *(extracts frame preview via bundled LGPL `ffmpeg`; enforces max `6` takes per session)* | — |
| `yt_remove_timeline_take` | `session_id: String, take_id: String` | `bool` *(removes take from staged session & deletes its preview JPEG, syncing UI and backend cap)* | — |
| `yt_discard_staged_session` | `session_id: String` | `u64` *(bytes freed; deletes `$APPCACHE/yt_sessions/<uuid>/` on clear, source switch, unmount, or `Start Over`)* | — |
| `clear_cache` | *(none)* | `u64` (bytes freed) | — |
| `update_ytdlp` | *(none)* | `String` (new version) | — |

---

## 2. Event Contracts

- **`job://progress`**: Emits `JobProgressEvent` (matching [Frontend State & IPC](../frontend/state-and-ipc.md), including optional sanitized single-line `error_message` `<= 320` chars on terminal `failed` events) on start, per batch item, per upscaling tile, on `/thumbnail` stage transition (`staging_video` / `downloading_video` → `extracting_context` → `scanning_frames` → `scoring_frames` → `analyzing_vlm` → `harmonizing_face` → `rendering_variants` / `ai_editing`), and on terminal state (`completed` / `failed` / `cancelled`). *(Thumbnail generation & `Edit With AI` jobs run through `enqueue_job` with single-item `inputs` (`[normalizedUrl]` or `[localVideoSourcePath]`), optional `options.session_id` (reusing an active Step 1 staged YouTube or local session via `YtSessionStore::take_staged` without re-downloading, while running decoupled best-effort captions for YouTube), optional `options.local_video_path`, `options.manual_take_timestamps: Vec<f64>` capped at `6` priority frames (`is_manual_take: true`), and optional `options.face_path`; cached video & temp session artifacts auto-delete upon terminal completion, failure, cancellation, or `Drop`; `vlm_runtime` uses `llama.cpp` `b13718` flags (`--single-turn`, text-only `--no-display-prompt`, `--mmproj-offload`/`--no-mmproj-offload`), promotes `0`-device GPU packs to installed Vulkan packs via `--list-devices`, and scopes `ErrGpuExecution` strictly to real GPU-backend failures while mapping CPU/fallback/CLI-argument failures to `ErrValidation`; `sd_runtime` uses curated `stable-diffusion.cpp` `master-1352-400a530` (`sd-cli.exe`, `--sampling-method euler`), prefers `Vulkan` over `ROCm` on Windows AMD GPUs unless full ROCm DLLs are bundled, and automatically falls back from a failing `ROCm`/`CUDA` pack → installed `Vulkan` pack → installed `CPU` pack before returning `ErrGpuExecution` with pack ID + exit detail; ONNX `Auto` fallback degrades to CPU or feathered-oval face cutout without surfacing `ErrGpuExecution`; saving selected result(s) reuses atomic `save_images` with `AutoRename`.)*
- **`yt://preview-download-progress`**: Emitted during Step 1 `yt_prepare_youtube_video` downloads (frontend ignores stale events whose `url` does not match the active preview download):
  ```json
  {
    "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
    "progress": 0.42
  }
  ```
- **`model://download-progress`**:
  ```json
  {
    "model_id": "birefnet-lite",
    "status": "downloading | verifying | completed | failed | cancelled",
    "bytes_downloaded": 52428800,
    "total_bytes": 188743680,
    "speed_bps": 12500000,
    "error_code": null
  }
  ```

- **`model://manifest-updated`**:
  ```json
  {
    "manifest_version": 2,
    "updated_at": "2026-12-25T00:00:00Z",
    "source": "embedded | cache | remote",
    "model_count": 10
  }
  ```

- **`runtime://download-progress`**:
  ```json
  {
    "runtime_id": "llama-cpp-rocm-win-x64",
    "version": "b5420",
    "status": "downloading | verifying | extracting | completed | failed | cancelled",
    "bytes_downloaded": 41943040,
    "total_bytes": 125829120,
    "speed_bps": 14200000,
    "error_code": null
  }
  ```

[← Back to PRD Index](../README.md)
