use serde::{Deserialize, Serialize};

/// Supported local execution providers for embedded AI inference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionProvider {
    /// Prefer DirectML GPU acceleration and fall back automatically to CPU.
    #[default]
    Auto,
    /// Force DirectML GPU execution (Windows).
    DirectMl,
    /// Force CPU execution.
    Cpu,
}

/// Snapshot of host hardware capabilities used for provider selection and diagnostics (`FR-SET-08`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareInfo {
    pub os: String,
    pub arch: String,
    pub logical_cores: usize,
    pub total_memory_mb: Option<u64>,
    pub gpu_name: Option<String>,
    pub cpu: CpuInfo,
    pub ram_mb: Option<u64>,
    pub vram_mb: Option<u64>,
    pub gpus: Vec<GpuInfo>,
    pub directml_available: bool,
    pub recommended_provider: ExecutionProvider,
    pub active_ep: ExecutionProvider,
}

/// Host CPU identity, architecture, and SIMD feature compatibility (`FR-SET-08`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuInfo {
    pub name: String,
    pub arch: String,
    pub logical_cores: usize,
    pub simd_features: Vec<String>,
    pub compatible: bool,
}

/// Classified GPU vendor used to evaluate `CUDA` / `ROCm` / `Vulkan` runtime compatibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Software,
    Other,
}

/// Detected GPU adapter entry from the host GPU survey (`FR-SET-08`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub name: String,
    pub vendor: GpuVendor,
    pub vram_mb: Option<u64>,
    pub hardware_accelerated: bool,
    /// DXGI adapter ordinal from `IDXGIFactory1::EnumAdapters1` (maps 1:1 to DirectML `device_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter_index: Option<u32>,
}

/// Extended host hardware survey combining CPU SIMD, RAM/VRAM, and GPU adapters (`FR-SET-08`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareSurvey {
    pub os: String,
    pub cpu: CpuInfo,
    pub ram_mb: Option<u64>,
    pub vram_mb: Option<u64>,
    pub gpus: Vec<GpuInfo>,
    pub directml_available: bool,
    pub recommended_provider: ExecutionProvider,
}
