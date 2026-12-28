use crate::model::provider::{
    CpuInfo, ExecutionProvider, GpuInfo, GpuVendor, HardwareInfo, HardwareSurvey,
};

const BYTES_PER_MIB: u64 = 1024 * 1024;
const PCI_VENDOR_NVIDIA: u32 = 0x10DE;
const PCI_VENDOR_AMD: u32 = 0x1002;
const PCI_VENDOR_AMD_LEGACY: u32 = 0x1022;
const PCI_VENDOR_INTEL: u32 = 0x8086;

/// Selected hardware GPU adapter targeted by DirectML (`device_id` matches DXGI `EnumAdapters1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectMlAdapter {
    pub device_id: i32,
    pub name: String,
    pub vendor: GpuVendor,
    pub vram_mb: Option<u64>,
}

/// Selects the highest-priority hardware GPU adapter for DirectML execution, excluding software
/// renderers (`Microsoft Basic Render Driver`) and prioritizing the highest dedicated VRAM
/// discrete GPU (e.g. AMD Radeon RX / NVIDIA GeForce RTX) over integrated graphics.
pub fn select_preferred_directml_adapter(survey: &HardwareSurvey) -> Option<DirectMlAdapter> {
    survey
        .gpus
        .iter()
        .enumerate()
        .filter(|(_, gpu)| {
            gpu.hardware_accelerated
                && gpu.vendor != GpuVendor::Software
                && !is_software_display_adapter(&gpu.name)
        })
        .max_by_key(|(idx, gpu)| {
            let vram = gpu.vram_mb.unwrap_or(0);
            let discrete_rank = discrete_gpu_rank(gpu);
            let ordinal = gpu.adapter_index.unwrap_or(*idx as u32);
            (vram, discrete_rank, std::cmp::Reverse(ordinal))
        })
        .map(|(idx, gpu)| DirectMlAdapter {
            device_id: i32::try_from(gpu.adapter_index.unwrap_or(idx as u32)).unwrap_or(0),
            name: gpu.name.clone(),
            vendor: gpu.vendor,
            vram_mb: gpu.vram_mb,
        })
}

fn discrete_gpu_rank(gpu: &GpuInfo) -> u8 {
    let lower = gpu.name.to_ascii_lowercase();
    let looks_integrated = lower.contains("uhd graphics")
        || lower.contains("iris")
        || lower.contains("hd graphics")
        || lower == "amd radeon(tm) graphics"
        || lower == "amd radeon graphics";

    if looks_integrated {
        return 0;
    }

    match gpu.vendor {
        GpuVendor::Nvidia | GpuVendor::Amd => 2,
        GpuVendor::Intel if lower.contains("arc ") => 2,
        GpuVendor::Intel | GpuVendor::Other => 1,
        GpuVendor::Software => 0,
    }
}

/// Computes the recommended execution provider from hardware capabilities.
pub fn recommend_provider(directml_available: bool) -> ExecutionProvider {
    if directml_available {
        ExecutionProvider::DirectMl
    } else {
        ExecutionProvider::Cpu
    }
}

/// Resolves the effective runtime execution provider from the user's configured preference
/// and host DirectML availability.
pub fn resolve_active_ep(
    configured: ExecutionProvider,
    directml_available: bool,
) -> ExecutionProvider {
    match configured {
        ExecutionProvider::Auto => recommend_provider(directml_available),
        ExecutionProvider::DirectMl => {
            if directml_available {
                ExecutionProvider::DirectMl
            } else {
                ExecutionProvider::Cpu
            }
        }
        ExecutionProvider::Cpu => ExecutionProvider::Cpu,
    }
}

/// Probes host hardware capabilities offline with zero external dependencies, resolving
/// `active_ep` from `configured_provider` (`FR-SET-08`).
pub fn detect_hardware_info_with_provider(configured_provider: ExecutionProvider) -> HardwareInfo {
    let survey = survey_hardware();
    let gpu_name = select_preferred_directml_adapter(&survey)
        .map(|adapter| adapter.name)
        .or_else(|| survey.gpus.first().map(|gpu| gpu.name.clone()));
    let active_ep = resolve_active_ep(configured_provider, survey.directml_available);

    HardwareInfo {
        os: survey.os,
        arch: survey.cpu.arch.clone(),
        logical_cores: survey.cpu.logical_cores,
        total_memory_mb: survey.ram_mb,
        gpu_name,
        cpu: survey.cpu,
        ram_mb: survey.ram_mb,
        vram_mb: survey.vram_mb,
        gpus: survey.gpus,
        directml_available: survey.directml_available,
        recommended_provider: survey.recommended_provider,
        active_ep,
    }
}

/// Probes host hardware capabilities offline using `ExecutionProvider::Auto`.
pub fn detect_hardware_info() -> HardwareInfo {
    detect_hardware_info_with_provider(ExecutionProvider::Auto)
}

/// Runs the extended offline host hardware survey (`FR-SET-08`, `M2-AI-04`):
/// CPU brand/architecture/SIMD flags, RAM/VRAM capacity, GPU vendor/VRAM list,
/// DirectML readiness, and recommended execution provider.
pub fn survey_hardware() -> HardwareSurvey {
    let os = std::env::consts::OS.to_string();
    let cpu = detect_cpu_info();
    let ram_mb = detect_total_memory_mb();
    let gpus = survey_gpus();

    let has_hardware_gpu = gpus.iter().any(|gpu| gpu.hardware_accelerated);
    let vram_mb = gpus
        .iter()
        .filter(|gpu| gpu.hardware_accelerated)
        .filter_map(|gpu| gpu.vram_mb)
        .max();
    let directml_available = detect_directml_available(has_hardware_gpu);
    let recommended_provider = recommend_provider(directml_available);

    HardwareSurvey {
        os,
        cpu,
        ram_mb,
        vram_mb,
        gpus,
        directml_available,
        recommended_provider,
    }
}

/// Probes host CPU identity, architecture, and supported SIMD instruction sets offline.
pub fn detect_cpu_info() -> CpuInfo {
    let arch = std::env::consts::ARCH.to_string();
    let logical_cores = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    let name = detect_cpu_brand_name();
    let simd_features = detect_cpu_simd_features();
    let compatible = is_cpu_compatible(&arch, &simd_features);

    CpuInfo {
        name,
        arch,
        logical_cores,
        simd_features,
        compatible,
    }
}

/// Returns `true` when the host CPU meets v1.0 x86_64 execution requirements.
pub fn is_cpu_compatible(arch: &str, simd_features: &[String]) -> bool {
    arch.eq_ignore_ascii_case("x86_64")
        || simd_features
            .iter()
            .any(|feat| feat.eq_ignore_ascii_case("x86_64"))
}

/// Classifies a GPU adapter's vendor using optional PCI vendor ID and adapter name.
pub fn classify_gpu_vendor(vendor_id: Option<u32>, name: &str) -> GpuVendor {
    if is_software_display_adapter(name) {
        return GpuVendor::Software;
    }

    if let Some(id) = vendor_id {
        match id {
            PCI_VENDOR_NVIDIA => return GpuVendor::Nvidia,
            PCI_VENDOR_AMD | PCI_VENDOR_AMD_LEGACY => return GpuVendor::Amd,
            PCI_VENDOR_INTEL => return GpuVendor::Intel,
            _ => {}
        }
    }

    let lower = name.trim().to_ascii_lowercase();
    if lower.contains("nvidia")
        || lower.contains("geforce")
        || lower.contains("quadro")
        || lower.contains("tesla")
        || lower.contains("rtx ")
        || lower.contains("gtx ")
    {
        GpuVendor::Nvidia
    } else if lower.contains("amd")
        || lower.contains("radeon")
        || lower.contains("firepro")
        || lower.contains("rx ")
    {
        GpuVendor::Amd
    } else if lower.contains("intel")
        || lower.contains("uhd graphics")
        || lower.contains("iris")
        || lower.contains("arc ")
    {
        GpuVendor::Intel
    } else {
        GpuVendor::Other
    }
}

/// Returns `true` when `name` identifies a Windows software/virtual fallback display driver
/// rather than a hardware-accelerated GPU adapter.
pub fn is_software_display_adapter(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower.contains("microsoft basic display")
        || lower.contains("microsoft basic render")
        || lower.contains("microsoft remote display")
}

#[cfg(target_arch = "x86_64")]
fn detect_cpu_brand_name() -> String {
    use std::arch::x86_64::__cpuid;

    let max_ext = __cpuid(0x8000_0000).eax;
    if max_ext < 0x8000_0004 {
        return "x86_64 CPU".to_string();
    }

    let mut brand_bytes = [0u8; 48];
    for (idx, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004]
        .into_iter()
        .enumerate()
    {
        let res = __cpuid(leaf);
        let offset = idx * 16;
        brand_bytes[offset..offset + 4].copy_from_slice(&res.eax.to_le_bytes());
        brand_bytes[offset + 4..offset + 8].copy_from_slice(&res.ebx.to_le_bytes());
        brand_bytes[offset + 8..offset + 12].copy_from_slice(&res.ecx.to_le_bytes());
        brand_bytes[offset + 12..offset + 16].copy_from_slice(&res.edx.to_le_bytes());
    }

    let end = brand_bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(brand_bytes.len());
    let cleaned = String::from_utf8_lossy(&brand_bytes[..end])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    if cleaned.is_empty() {
        "x86_64 CPU".to_string()
    } else {
        cleaned
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn detect_cpu_brand_name() -> String {
    format!("{} CPU", std::env::consts::ARCH)
}

#[cfg(target_arch = "x86_64")]
fn detect_cpu_simd_features() -> Vec<String> {
    let mut features = vec!["x86_64".to_string()];
    if std::arch::is_x86_feature_detected!("sse4.2") {
        features.push("SSE4.2".to_string());
    }
    if std::arch::is_x86_feature_detected!("avx") {
        features.push("AVX".to_string());
    }
    if std::arch::is_x86_feature_detected!("avx2") {
        features.push("AVX2".to_string());
    }
    if std::arch::is_x86_feature_detected!("fma") {
        features.push("FMA".to_string());
    }
    features
}

#[cfg(not(target_arch = "x86_64"))]
fn detect_cpu_simd_features() -> Vec<String> {
    vec![std::env::consts::ARCH.to_string()]
}

#[cfg(windows)]
fn detect_total_memory_mb() -> Option<u64> {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    unsafe extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }

    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };

    // SAFETY: `status` is properly initialized with `dw_length == size_of::<MemoryStatusEx>()`
    // and remains valid for the duration of the synchronous Win32 API call.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok != 0 && status.ull_total_phys > 0 {
        Some(status.ull_total_phys / BYTES_PER_MIB)
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn detect_total_memory_mb() -> Option<u64> {
    let content = std::fs::read_to_string("/proc/meminfo").ok()?;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb / 1024);
        }
    }
    None
}

#[cfg(all(not(windows), not(target_os = "linux")))]
fn detect_total_memory_mb() -> Option<u64> {
    None
}

#[cfg(windows)]
fn survey_gpus() -> Vec<GpuInfo> {
    let dxgi_gpus = survey_gpus_dxgi();
    if !dxgi_gpus.is_empty() {
        return dxgi_gpus;
    }

    let (primary, has_hw) = detect_primary_gpu();
    match primary {
        Some(name) => {
            let vendor = classify_gpu_vendor(None, &name);
            vec![GpuInfo {
                name,
                vendor,
                vram_mb: None,
                hardware_accelerated: has_hw && vendor != GpuVendor::Software,
                adapter_index: None,
            }]
        }
        None => Vec::new(),
    }
}

#[cfg(not(windows))]
fn survey_gpus() -> Vec<GpuInfo> {
    Vec::new()
}

#[cfg(windows)]
fn survey_gpus_dxgi() -> Vec<GpuInfo> {
    use std::ffi::c_void;

    const DXGI_ERROR_NOT_FOUND: i32 = 0x887A_0002_u32 as i32;
    const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;
    const MAX_DXGI_ADAPTERS: u32 = 32;

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct Luid {
        low_part: u32,
        high_part: i32,
    }

    #[repr(C)]
    struct DxgiAdapterDesc1 {
        description: [u16; 128],
        vendor_id: u32,
        device_id: u32,
        sub_sys_id: u32,
        revision: u32,
        dedicated_video_memory: usize,
        dedicated_system_memory: usize,
        shared_system_memory: usize,
        adapter_luid: Luid,
        flags: u32,
    }

    #[repr(C)]
    struct IUnknownVtbl {
        _query_interface: *const c_void,
        _add_ref: *const c_void,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
    }

    #[repr(C)]
    struct IDxgiFactory1Vtbl {
        base: IUnknownVtbl,
        _set_private_data: *const c_void,
        _set_private_data_interface: *const c_void,
        _get_private_data: *const c_void,
        _get_parent: *const c_void,
        _enum_adapters: *const c_void,
        _make_window_association: *const c_void,
        _get_window_association: *const c_void,
        _create_swap_chain: *const c_void,
        _create_software_adapter: *const c_void,
        enum_adapters1: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32,
    }

    #[repr(C)]
    struct IDxgiAdapter1Vtbl {
        base: IUnknownVtbl,
        _set_private_data: *const c_void,
        _set_private_data_interface: *const c_void,
        _get_private_data: *const c_void,
        _get_parent: *const c_void,
        _enum_outputs: *const c_void,
        _get_desc: *const c_void,
        _check_interface_support: *const c_void,
        get_desc1: unsafe extern "system" fn(*mut c_void, *mut DxgiAdapterDesc1) -> i32,
    }

    type CreateDxgiFactory1Fn = unsafe extern "system" fn(*const Guid, *mut *mut c_void) -> i32;

    // IID_IDXGIFactory1 = {770aae78-f26f-4dba-a829-253c83d1b387}
    const IID_IDXGI_FACTORY1: Guid = Guid {
        data1: 0x770a_ae78,
        data2: 0xf26f,
        data3: 0x4dba,
        data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
    };

    unsafe extern "system" {
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const i8) -> *const c_void;
        fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
    }

    let dll_name: Vec<u16> = "dxgi.dll\0".encode_utf16().collect();
    // SAFETY: `dll_name` is null-terminated UTF-16; handle is released with `FreeLibrary`.
    let module = unsafe { LoadLibraryW(dll_name.as_ptr()) };
    if module.is_null() {
        return Vec::new();
    }

    let mut gpus = Vec::new();
    let proc_name = b"CreateDXGIFactory1\0";
    // SAFETY: `module` is valid and `proc_name` is a null-terminated ASCII symbol name.
    let symbol = unsafe { GetProcAddress(module, proc_name.as_ptr().cast()) };
    if !symbol.is_null() {
        // SAFETY: `CreateDXGIFactory1` matches the documented Win32 DXGI signature.
        let create_factory: CreateDxgiFactory1Fn = unsafe { std::mem::transmute(symbol) };
        let mut factory_ptr: *mut c_void = std::ptr::null_mut();
        // SAFETY: `IID_IDXGI_FACTORY1` and `factory_ptr` are valid stack addresses.
        let hr = unsafe { create_factory(&IID_IDXGI_FACTORY1, &mut factory_ptr) };

        if hr >= 0 && !factory_ptr.is_null() {
            // SAFETY: COM object pointer starts with a pointer to its vtable.
            let factory_vtbl = unsafe { *(factory_ptr as *const *const IDxgiFactory1Vtbl) };

            for index in 0..MAX_DXGI_ADAPTERS {
                let mut adapter_ptr: *mut c_void = std::ptr::null_mut();
                // SAFETY: Calling `IDXGIFactory1::EnumAdapters1` on a valid COM factory pointer.
                let enum_hr = unsafe {
                    ((*factory_vtbl).enum_adapters1)(factory_ptr, index, &mut adapter_ptr)
                };
                if enum_hr == DXGI_ERROR_NOT_FOUND || enum_hr < 0 || adapter_ptr.is_null() {
                    break;
                }

                // SAFETY: COM adapter pointer starts with a pointer to `IDxgiAdapter1Vtbl`.
                let adapter_vtbl = unsafe { *(adapter_ptr as *const *const IDxgiAdapter1Vtbl) };
                let mut desc = std::mem::MaybeUninit::<DxgiAdapterDesc1>::zeroed();
                // SAFETY: Calling `IDXGIAdapter1::GetDesc1` with an initialized output buffer.
                let desc_hr =
                    unsafe { ((*adapter_vtbl).get_desc1)(adapter_ptr, desc.as_mut_ptr()) };

                if desc_hr >= 0 {
                    // SAFETY: `GetDesc1` succeeded (`S_OK`), initializing `desc`.
                    let desc = unsafe { desc.assume_init() };
                    let end = desc
                        .description
                        .iter()
                        .position(|&ch| ch == 0)
                        .unwrap_or(desc.description.len());
                    let name = String::from_utf16_lossy(&desc.description[..end])
                        .trim()
                        .to_string();

                    if !name.is_empty() {
                        let is_software = (desc.flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0
                            || is_software_display_adapter(&name);
                        let vendor = if is_software {
                            GpuVendor::Software
                        } else {
                            classify_gpu_vendor(Some(desc.vendor_id), &name)
                        };
                        let vram_bytes = desc.dedicated_video_memory as u64;
                        let vram_mb = if vram_bytes > 0 {
                            Some(vram_bytes / BYTES_PER_MIB)
                        } else {
                            None
                        };

                        let entry = GpuInfo {
                            name,
                            vendor,
                            vram_mb,
                            hardware_accelerated: !is_software && vendor != GpuVendor::Software,
                            adapter_index: Some(index),
                        };
                        let already_seen = gpus.iter().any(|existing: &GpuInfo| {
                            existing.name == entry.name
                                && existing.vendor == entry.vendor
                                && existing.vram_mb == entry.vram_mb
                                && existing.hardware_accelerated == entry.hardware_accelerated
                        });
                        if !already_seen {
                            gpus.push(entry);
                        }
                    }
                }

                // SAFETY: Release the COM reference returned by `EnumAdapters1`.
                unsafe {
                    ((*adapter_vtbl).base.release)(adapter_ptr);
                }
            }

            // SAFETY: Release the COM reference returned by `CreateDXGIFactory1`.
            unsafe {
                ((*factory_vtbl).base.release)(factory_ptr);
            }
        }
    }

    // SAFETY: Release the `dxgi.dll` module handle loaded above.
    unsafe {
        FreeLibrary(module);
    }

    gpus
}

#[cfg(windows)]
fn detect_primary_gpu() -> (Option<String>, bool) {
    const DISPLAY_DEVICE_ACTIVE: u32 = 0x0000_0001;
    const DISPLAY_DEVICE_PRIMARY_DEVICE: u32 = 0x0000_0004;
    const DISPLAY_DEVICE_MIRRORING_DRIVER: u32 = 0x0000_0008;
    const MAX_DISPLAY_ENUM_COUNT: u32 = 64;

    #[repr(C)]
    struct DisplayDeviceW {
        cb: u32,
        device_name: [u16; 32],
        device_string: [u16; 128],
        state_flags: u32,
        device_id: [u16; 128],
        device_key: [u16; 128],
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayDevicesW(
            lp_device: *const u16,
            i_dev_num: u32,
            lp_display_device: *mut DisplayDeviceW,
            dw_flags: u32,
        ) -> i32;
    }

    let mut primary_hw: Option<String> = None;
    let mut active_hw: Option<String> = None;
    let mut any_hw: Option<String> = None;
    let mut fallback_sw: Option<String> = None;

    for dev_num in 0..MAX_DISPLAY_ENUM_COUNT {
        let mut device = DisplayDeviceW {
            cb: std::mem::size_of::<DisplayDeviceW>() as u32,
            device_name: [0; 32],
            device_string: [0; 128],
            state_flags: 0,
            device_id: [0; 128],
            device_key: [0; 128],
        };

        // SAFETY: `device` is zero-initialized with `cb == size_of::<DisplayDeviceW>()`,
        // `lp_device` is null to enumerate display adapters, and `EnumDisplayDevicesW`
        // only writes within `device`.
        let ok = unsafe { EnumDisplayDevicesW(std::ptr::null(), dev_num, &mut device, 0) };
        if ok == 0 {
            break;
        }

        if (device.state_flags & DISPLAY_DEVICE_MIRRORING_DRIVER) != 0 {
            continue;
        }

        let end = device
            .device_string
            .iter()
            .position(|&ch| ch == 0)
            .unwrap_or(device.device_string.len());
        let name = String::from_utf16_lossy(&device.device_string[..end])
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }

        if is_software_display_adapter(&name) {
            if fallback_sw.is_none() {
                fallback_sw = Some(name);
            }
            continue;
        }

        if (device.state_flags & DISPLAY_DEVICE_PRIMARY_DEVICE) != 0 && primary_hw.is_none() {
            primary_hw = Some(name.clone());
        }
        if (device.state_flags & DISPLAY_DEVICE_ACTIVE) != 0 && active_hw.is_none() {
            active_hw = Some(name.clone());
        }
        if any_hw.is_none() {
            any_hw = Some(name);
        }
    }

    if let Some(hw) = primary_hw.or(active_hw).or(any_hw) {
        (Some(hw), true)
    } else {
        (fallback_sw, false)
    }
}

#[cfg(not(windows))]
fn detect_primary_gpu() -> (Option<String>, bool) {
    (None, false)
}

#[cfg(windows)]
fn detect_directml_available(has_hardware_gpu: bool) -> bool {
    if !has_hardware_gpu {
        return false;
    }

    unsafe extern "system" {
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut std::ffi::c_void;
        fn FreeLibrary(h_lib_module: *mut std::ffi::c_void) -> i32;
    }

    let wide: Vec<u16> = "d3d12.dll\0".encode_utf16().collect();
    // SAFETY: `wide` is a valid null-terminated UTF-16 string; if `LoadLibraryW` returns
    // a non-null module handle we immediately release it with `FreeLibrary`.
    let handle = unsafe { LoadLibraryW(wide.as_ptr()) };
    if !handle.is_null() {
        unsafe {
            FreeLibrary(handle);
        }
        true
    } else {
        false
    }
}

#[cfg(not(windows))]
fn detect_directml_available(_has_hardware_gpu: bool) -> bool {
    false
}
