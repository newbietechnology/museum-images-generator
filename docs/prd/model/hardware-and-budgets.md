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

- **Session Caching & Unloading**: Keep at most 1–2 active `ort::Session` models resident in RAM; unload automatically after `120s` idle or before loading `llama.cpp` VLM so peak RAM stays manageable on 8 GB laptops.

---

## 2. Performance Budgets

| Operation | Reference Hardware Target (Windows 10/11, 4-core CPU, 8–16 GB RAM) | DirectML GPU Target |
| :--- | :---: | :---: |
| **Remove BG** (`1024×1024`, `BiRefNet-lite`) | `< 3.0s` | `< 1.0s` |
| **Upscale 2x** (`512px → 1024px`, `realesr-general-x4v3`) | `< 5.0s` | `< 1.5s` |
| **Inpaint** (`1024×1024`, `MI-GAN`) | `< 2.5s` | `< 0.8s` |
| **YouTube E2E Analysis** (10-min video, 720p + extraction + YuNet + `SmolVLM-500M`) | `< 45s` (incl. download) | `< 30s` |

[← Back to PRD Index](../README.md)
