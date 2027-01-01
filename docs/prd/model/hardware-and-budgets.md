# Model: Execution Providers, Memory Management & Performance Budgets

| Field | Value |
| :--- | :--- |
| **Domain** | `model/` · [PRD Index](../README.md) |
| **Scope** | ONNX Runtime DirectML → CPU fallback flow, session caching/unloading for 8 GB RAM laptops, `<= 6 GB` GPU VRAM sequential `/thumbnail` budget, and per-feature speed KPIs |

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

- **Hardware-Aware DirectML, Discrete Adapter Selection & Per-Model Circuit-Breaker**: `RealOrtSessionFactory` checks `ep::directml::api()` and selects the highest-VRAM discrete DXGI GPU via `select_preferred_directml_adapter` (`DirectML::with_device_id`), excluding software renderers (`Microsoft Basic Render Driver`) and capping ORT CPU threads (`intra=1`, `inter=1`) during GPU sessions. Explicit `DirectML (GPU)` surfaces `ErrGpuExecution` with adapter name/`device_id` on GPU failure (which `erase_object` catches to retry cleanly on CPU with `EraseWarning::CpuFallback` for DirectML-incompatible inpainting graphs such as 5D `MatMul` in `lama-manga-onnx`); `Auto` falls back cleanly to CPU with warning and tracks DirectML degradation **per `model_id`** (never poisoning healthy GPU models such as `upscale` / `remove_bg`), resetting health when `execution_provider` or `performance_profile` changes. `is_model_graph_error` is strictly scoped to provider-independent schema/opset load errors (`ShapeInferenceError`, `TypeInferenceError`, `InvalidGraph`, `one-sided dft requires real input`, unsupported IR/opset/domain — excluding generic `"failed to load model"` strings so DirectML load failures fall back to CPU in `Auto` mode); genuine schema/input errors fail with `ErrValidation` (never `ErrGpuExecution` or `ErrImageDecode`) without tripping DirectML degradation. In `/thumbnail`, non-cancellation face-cutout ONNX errors degrade gracefully to a feathered oval fallback.
- **Performance Profiles (`eco` / `balanced` / `ultra`)**: Controlled via `settings.performance_profile` (default `balanced`) and included in `OrtRuntime`'s `SessionCacheKey` so profile switches take effect immediately:
  - `eco` (`Hemat`): `max_cached_sessions = 1`, `idle_timeout = 30s`, `Level1` graph opt, `(cores/2).clamp(1, 2)` CPU threads, `256px`/`128px` GPU/CPU upscale tiles, max concurrency cap `1`.
  - `balanced` (`Seimbang`, default): `max_cached_sessions = 2`, `idle_timeout = 120s`, `Level3` graph opt, `(cores*3/4).clamp(1, 6)` CPU threads, `512px`/`256px` GPU/CPU upscale tiles, max concurrency cap `2`.
  - `ultra` (`Ultra Tinggi`): `max_cached_sessions = 3`, `idle_timeout = 300s`, `Level3` graph opt, `cores.clamp(1, 16)` CPU threads, `768px`/`384px` GPU/CPU upscale tiles (with OOM tile-halving guard), max concurrency cap `4`.
- **Hardware-Aligned Runtime Backends (`llama.cpp` & optional `P1` `stable-diffusion.cpp`)**: `recommend_runtime_backend` ranks `CUDA` (NVIDIA ≥ 4 GB VRAM) → `ROCm` (AMD ≥ 4 GB VRAM) → `Vulkan` (any HW GPU ≥ 2 GB VRAM) → `CPU`, while `ExecutionProvider::Cpu` forces the `CPU` runtime pack cleanly. Before running a non-CPU `llama.cpp` pack, `VlmRuntimeCore` probes `--list-devices` and automatically promotes a `0`-device GPU pack (e.g., Windows ROCm on RDNA 4 GPUs) to an installed compatible GPU pack that exposes a hardware GPU (e.g., `llama-cpp-vulkan-win-x64`). One-shot CLI args follow `llama.cpp` `b13718` compatibility (`--single-turn` + `--no-display-prompt` for text-only `llama-cli` replacing removed `-no-cnv`; `--mmproj-offload`/`--no-mmproj-offload` aligned with `gpu_layers` and no `--no-display-prompt` for `llama-mtmd-cli`). `ErrGpuExecution` is emitted strictly for genuine GPU-backend failures; CPU-backend, CPU-fallback, and invalid CLI argument errors map to `ErrValidation`.

---

## 2. `<= 6 GB` GPU VRAM Sequential Budget (`/thumbnail`)

To stay strictly within **6 GB GPU VRAM** on mid-range Windows laptops, `/thumbnail` enforces **sequential stage execution with mandatory unload between stages** (never keeping VLM, ONNX, and optional diffusion sessions resident simultaneously):

| Sequential Stage | Active Runtime / Model | Peak VRAM | Unload Policy |
| :--- | :--- | :---: | :--- |
| **1. Frame Face Scoring** | `ort` (`YuNet` ONNX) | `< 0.1 GB` | Released before VLM load |
| **2. Video & Context Analysis** | `llama.cpp` (`SmolVLM-500M` / `SmolVLM2-2.2B` / `Qwen3-VL-2B` default; optional `Qwen3-VL-4B` bounded ctx) | `1.0–4.5 GB` *(up to `5.8 GB` on `4B`)* | **Immediate unload** on JSON return/cancel |
| **3. Face Cutout & Upscale** | `ort` (`BiRefNet-lite` FP16 → `RealPLKSR` / `realesr-general-x4v3`) | `0.8–1.2 GB` | Reuses ORT session cache / idle unload |
| **4. Face Harmonization & Render (Default v1.0)** | Native Rust CIELAB/Reinhard transfer + Konva/Rust composer | `0 GB` | CPU-only (`< 1s` per variant) |
| **4b. Generative Mode (Optional `P1`)** | `stable-diffusion.cpp` (`FLUX.2-klein-4B` `Q4_K_M` + pruned `Qwen3-4B`, VAE tiling + offloading) | `4.8–5.8 GB` | **Immediate unload** after render/cancel |

> **Peak VRAM Envelope**: `<= 4.5 GB` for the recommended v1.0 default stack (`Qwen3-VL-2B` / `SmolVLM2-2.2B` + ONNX + Rust composer), and strictly `<= 5.8 GB` (`< 6.0 GB`) when optional `Qwen3-VL-4B` or `P1` `FLUX.2-klein-4B` generative mode is enabled.

---

## 3. Performance Budgets

| Operation | Reference Hardware Target (Windows 10/11, 4-core CPU, 8–16 GB RAM) | DirectML / GPU Target (`<= 6 GB` VRAM) |
| :--- | :---: | :---: |
| **Remove BG** (`1024×1024`, `BiRefNet-lite`) | `< 3.0s` | `< 1.0s` |
| **Upscale 2x** (`512px → 1024px`, `realesr-general-x4v3`) | `< 5.0s` | `< 1.5s` |
| **Inpaint** (`1024×1024`, `MI-GAN`) | `< 2.5s` | `< 0.8s` |
| **YouTube E2E Default** (10-min video, 720p download + frame scan + VLM + face harmonization + 5 variants) | `< 45s` (incl. download, `SmolVLM-500M`) | `< 30s` (`SmolVLM2-2.2B` / `Qwen3-VL-2B`) |
| **YouTube Generative (`P1`)** (`FLUX.2-klein-4B` Q4_K_M, per variant) | N/A (GPU recommended) | `10–25s / variant` (`<= 6 GB` VRAM) |

[← Back to PRD Index](../README.md)
