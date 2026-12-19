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

#[cfg(test)]
mod tests {
    use super::{ExecutionProvider, HardwareInfo};

    #[test]
    fn execution_provider_defaults_to_auto() {
        assert_eq!(ExecutionProvider::default(), ExecutionProvider::Auto);
    }

    #[test]
    fn hardware_info_serde_roundtrip_uses_camel_case() {
        let info = HardwareInfo {
            os: "windows".into(),
            arch: "x86_64".into(),
            logical_cores: 8,
            total_memory_mb: Some(16384),
            gpu_name: Some("NVIDIA GeForce RTX 3060".into()),
            directml_available: true,
            recommended_provider: ExecutionProvider::DirectMl,
        };

        let json = serde_json::to_value(&info).expect("HardwareInfo should serialize");
        assert_eq!(json["logicalCores"], 8);
        assert_eq!(json["totalMemoryMb"], 16384);
        assert_eq!(json["directmlAvailable"], true);
        assert_eq!(json["recommendedProvider"], "direct_ml");

        let decoded: HardwareInfo =
            serde_json::from_value(json).expect("HardwareInfo should deserialize");
        assert_eq!(decoded, info);
    }
}
