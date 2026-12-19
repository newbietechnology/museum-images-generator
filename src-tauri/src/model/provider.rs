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

/// Snapshot of host hardware capabilities used for provider selection and diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareInfo {
    pub os: String,
    pub arch: String,
    pub logical_cores: usize,
    pub total_memory_mb: Option<u64>,
    pub gpu_name: Option<String>,
    pub directml_available: bool,
    pub recommended_provider: ExecutionProvider,
}
