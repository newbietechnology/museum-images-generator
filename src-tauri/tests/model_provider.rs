use museum_image_generator_lib::model::provider::{
    CpuInfo, ExecutionProvider, GpuInfo, GpuVendor, HardwareInfo, HardwareSurvey,
};
use museum_image_generator_lib::services::hardware::{
    classify_gpu_vendor, detect_cpu_info, detect_hardware_info, detect_hardware_info_with_provider,
    is_cpu_compatible, is_software_display_adapter, recommend_provider, resolve_active_ep,
    survey_hardware,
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
        cpu: CpuInfo {
            name: "AMD Ryzen 7 5800X".into(),
            arch: "x86_64".into(),
            logical_cores: 8,
            simd_features: vec!["x86_64".into(), "AVX".into(), "AVX2".into()],
            compatible: true,
        },
        ram_mb: Some(16384),
        vram_mb: Some(12288),
        gpus: vec![GpuInfo {
            name: "NVIDIA GeForce RTX 3060".into(),
            vendor: GpuVendor::Nvidia,
            vram_mb: Some(12288),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        directml_available: true,
        recommended_provider: ExecutionProvider::DirectMl,
        active_ep: ExecutionProvider::DirectMl,
    };

    let json = serde_json::to_value(&info).expect("HardwareInfo should serialize");
    assert_eq!(json["logicalCores"], 8);
    assert_eq!(json["totalMemoryMb"], 16384);
    assert_eq!(json["ramMb"], 16384);
    assert_eq!(json["vramMb"], 12288);
    assert_eq!(json["cpu"]["simdFeatures"][2], "AVX2");
    assert_eq!(json["gpus"][0]["vendor"], "nvidia");
    assert_eq!(json["directmlAvailable"], true);
    assert_eq!(json["recommendedProvider"], "direct_ml");
    assert_eq!(json["activeEp"], "direct_ml");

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
    assert_eq!(info.cpu.arch, info.arch);
    assert_eq!(info.ram_mb, info.total_memory_mb);
    assert_eq!(
        info.recommended_provider,
        recommend_provider(info.directml_available)
    );
    assert_eq!(info.active_ep, info.recommended_provider);

    let cpu_forced = detect_hardware_info_with_provider(ExecutionProvider::Cpu);
    assert_eq!(cpu_forced.active_ep, ExecutionProvider::Cpu);

    assert_eq!(
        resolve_active_ep(ExecutionProvider::Auto, true),
        ExecutionProvider::DirectMl
    );
    assert_eq!(
        resolve_active_ep(ExecutionProvider::DirectMl, false),
        ExecutionProvider::Cpu
    );
    assert_eq!(
        resolve_active_ep(ExecutionProvider::Cpu, true),
        ExecutionProvider::Cpu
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

#[test]
fn gpu_vendor_classification_and_cpu_compatibility_helpers_work() {
    assert_eq!(
        classify_gpu_vendor(Some(0x10DE), "Unknown Adapter"),
        GpuVendor::Nvidia
    );
    assert_eq!(
        classify_gpu_vendor(Some(0x1002), "Unknown Adapter"),
        GpuVendor::Amd
    );
    assert_eq!(
        classify_gpu_vendor(Some(0x8086), "Unknown Adapter"),
        GpuVendor::Intel
    );
    assert_eq!(
        classify_gpu_vendor(None, "NVIDIA GeForce RTX 4080"),
        GpuVendor::Nvidia
    );
    assert_eq!(
        classify_gpu_vendor(None, "AMD Radeon RX 7900 XTX"),
        GpuVendor::Amd
    );
    assert_eq!(
        classify_gpu_vendor(None, "Intel(R) Arc A770"),
        GpuVendor::Intel
    );
    assert_eq!(
        classify_gpu_vendor(Some(0x10DE), "Microsoft Basic Render Driver"),
        GpuVendor::Software
    );

    assert!(is_cpu_compatible("x86_64", &["x86_64".into()]));
    assert!(!is_cpu_compatible("aarch64", &["neon".into()]));
}

#[test]
fn survey_hardware_reports_cpu_simd_ram_and_serde_roundtrip() {
    let cpu = detect_cpu_info();
    assert!(!cpu.name.trim().is_empty());
    assert_eq!(cpu.arch, std::env::consts::ARCH);
    assert!(cpu.logical_cores >= 1);
    assert!(!cpu.simd_features.is_empty());

    let survey = survey_hardware();
    assert_eq!(survey.os, std::env::consts::OS);
    assert_eq!(survey.cpu.arch, std::env::consts::ARCH);
    assert_eq!(
        survey.recommended_provider,
        recommend_provider(survey.directml_available)
    );

    let sample = HardwareSurvey {
        os: "windows".into(),
        cpu: CpuInfo {
            name: "AMD Ryzen 7 5800X".into(),
            arch: "x86_64".into(),
            logical_cores: 16,
            simd_features: vec!["x86_64".into(), "AVX".into(), "AVX2".into()],
            compatible: true,
        },
        ram_mb: Some(32768),
        vram_mb: Some(12288),
        gpus: vec![GpuInfo {
            name: "NVIDIA GeForce RTX 3060".into(),
            vendor: GpuVendor::Nvidia,
            vram_mb: Some(12288),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        directml_available: true,
        recommended_provider: ExecutionProvider::DirectMl,
    };

    let json = serde_json::to_value(&sample).expect("HardwareSurvey should serialize");
    assert_eq!(json["cpu"]["simdFeatures"][2], "AVX2");
    assert_eq!(json["gpus"][0]["vendor"], "nvidia");
    assert_eq!(json["vramMb"], 12288);

    let decoded: HardwareSurvey =
        serde_json::from_value(json).expect("HardwareSurvey should deserialize");
    assert_eq!(decoded, sample);
}
