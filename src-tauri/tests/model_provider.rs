use museum_image_generator_lib::model::provider::{ExecutionProvider, HardwareInfo};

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

