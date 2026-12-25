use museum_image_generator_lib::model::provider::{ExecutionProvider, HardwareInfo};
use museum_image_generator_lib::services::hardware::{
    detect_hardware_info, is_software_display_adapter, recommend_provider,
};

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

#[test]
fn detect_hardware_info_returns_valid_host_invariants() {
    let info = detect_hardware_info();
    assert_eq!(info.os, std::env::consts::OS);
    assert_eq!(info.arch, std::env::consts::ARCH);
    assert!(info.logical_cores >= 1);
    assert_eq!(
        info.recommended_provider,
        recommend_provider(info.directml_available)
    );

    #[cfg(windows)]
    assert!(
        info.total_memory_mb.is_some_and(|mb| mb > 0),
        "Windows host should report positive physical RAM in MB"
    );
}

#[test]
fn software_display_adapter_and_provider_recommendation_helpers_work() {
    assert!(is_software_display_adapter(
        "Microsoft Basic Display Adapter"
    ));
    assert!(is_software_display_adapter("Microsoft Basic Render Driver"));
    assert!(is_software_display_adapter("   "));
    assert!(!is_software_display_adapter("NVIDIA GeForce RTX 4070"));
    assert!(!is_software_display_adapter("AMD Radeon RX 7800 XT"));

    assert_eq!(recommend_provider(true), ExecutionProvider::DirectMl);
    assert_eq!(recommend_provider(false), ExecutionProvider::Cpu);
}
