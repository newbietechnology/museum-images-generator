# Model: Execution Providers, Memory Management & Performance Budgets

| Field | Value |
| :--- | :--- |
| **Domain** | `model/` · [PRD Index](../README.md) |
| **Scope** | ONNX Runtime DirectML → CPU fallback flow, session caching/unloading for 8 GB RAM laptops, and per-feature speed KPIs |

**Related docs**: [Catalog & Licensing](./catalog-and-licensing.md) · [Inference Pipelines](./inference-pipelines.md) · [Sidecars, Storage & Security](../backend/sidecars-storage-security.md) · [Performance Benchmarks](../testing/testing-strategy.md)

---

## 1. Execution Providers & Fallback Flow

```mermaid
flowchart TD
    START["Load Inference Request (Settings EP Mode)"] --> CHECK{"Settings EP Choice?"}
    CHECK -- "CPU Only" --> CPU["Initialize ort::Session with CPU EP"]
    CHECK -- "Auto or DirectML" --> DML["Try ort::Session with DirectML (Windows GPU)"]
    DML --> OK{"Init & Warmup Success?"}
    OK -- Yes --> RUN["Run Inference on DirectML"]
    OK -- "No (Driver / OOM Error)" --> FALLBACK["Log Warning + Fallback to CPU EP"]
    FALLBACK --> RUN_CPU["Run Inference on CPU"]
    RUN -- "Runtime GPU Error" --> FALLBACK
```

- **Hardware-Aware DirectML, Discrete Adapter Selection & Per-Model Circuit-Breaker**: `RealOrtSessionFactory` checks `ep::directml::api()` and selects the highest-VRAM discrete DXGI GPU via `select_preferred_directml_adapter` (`DirectML::with_device_id`), excluding software renderers (`Microsoft Basic Render Driver`) and capping ORT CPU threads (`intra=1`, `inter=1`) during GPU sessions. Explicit `DirectML (GPU)` surfaces `ErrGpuExecution` with adapter name/`device_id` on GPU failure (which `erase_object` catches to retry cleanly on CPU with `EraseWarning::CpuFallback` for DirectML-incompatible inpainting graphs such as 5D `MatMul` in `lama-manga-onnx`); `Auto` falls back to CPU with warning and tracks DirectML degradation **per `model_id`** (never poisoning healthy GPU models such as `upscale` / `remove_bg`), resetting health when `execution_provider` or `performance_profile` changes. Provider-independent ONNX graph/schema load errors (`ShapeInferenceError`, `InvalidGraph`, etc.) and model input shape errors log an explicit `[BE] [ERROR]` entry and fail immediately with `ErrValidation` (never `ErrGpuExecution` or `ErrImageDecode`) without tripping DirectML degradation.
- **Performance Profiles (`eco` / `balanced` / `ultra`)**: Controlled via `settings.performance_profile` (default `balanced`) and included in `OrtRuntime`'s `SessionCacheKey` so profile switches take effect immediately:
  - `eco` (`Hemat`): `max_cached_sessions = 1`, `idle_timeout = 30s`, `Level1` graph opt, `(cores/2).clamp(1, 2)` CPU threads, `256px`/`128px` GPU/CPU upscale tiles, max concurrency cap `1`.
  - `balanced` (`Seimbang`, default): `max_cached_sessions = 2`, `idle_timeout = 120s`, `Level3` graph opt, `(cores*3/4).clamp(1, 6)` CPU threads, `512px`/`256px` GPU/CPU upscale tiles, max concurrency cap `2`.
  - `ultra` (`Ultra Tinggi`): `max_cached_sessions = 3`, `idle_timeout = 300s`, `Level3` graph opt, `cores.clamp(1, 16)` CPU threads, `768px`/`384px` GPU/CPU upscale tiles (with OOM tile-halving guard), max concurrency cap `4`.
- **Hardware-Aligned Runtime Backends (`llama.cpp`)**: `recommend_runtime_backend` ranks `CUDA` (NVIDIA ≥ 4 GB VRAM) → `ROCm` (AMD ≥ 4 GB VRAM) → `Vulkan` (any HW GPU ≥ 2 GB VRAM) → `CPU`, while `ExecutionProvider::Cpu` forces the `CPU` runtime pack cleanly.

---

## 2. Performance Budgets

| Operation | Reference Hardware Target (Windows 10/11, 4-core CPU, 8–16 GB RAM) | DirectML GPU Target |
| :--- | :---: | :---: |
| **Remove BG** (`1024×1024`, `BiRefNet-lite`) | `< 3.0s` | `< 1.0s` |
| **Upscale 2x** (`512px → 1024px`, `realesr-general-x4v3`) | `< 5.0s` | `< 1.5s` |
| **Inpaint** (`1024×1024`, `MI-GAN`) | `< 2.5s` | `< 0.8s` |
| **YouTube E2E Analysis** (10-min video, 720p + extraction + YuNet + `SmolVLM-500M`) | `< 45s` (incl. download) | `< 30s` |

[← Back to PRD Index](../README.md)
