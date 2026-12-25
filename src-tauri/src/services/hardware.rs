use crate::model::provider::{ExecutionProvider, HardwareInfo};

/// Computes the recommended execution provider from hardware capabilities.
pub fn recommend_provider(directml_available: bool) -> ExecutionProvider {
    if directml_available {
        ExecutionProvider::DirectMl
    } else {
        ExecutionProvider::Cpu
    }
}

/// Probes host hardware capabilities offline with zero external dependencies.
///
/// Reports OS, CPU architecture, logical core count, total physical RAM (MB),
/// primary hardware GPU adapter name, DirectML readiness, and recommended provider.
pub fn detect_hardware_info() -> HardwareInfo {
    let os = std::env::consts::OS.to_string();
    let arch = std::env::consts::ARCH.to_string();
    let logical_cores = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    let total_memory_mb = detect_total_memory_mb();
    let (gpu_name, has_hardware_gpu) = detect_primary_gpu();
    let directml_available = detect_directml_available(has_hardware_gpu);
    let recommended_provider = recommend_provider(directml_available);

    HardwareInfo {
        os,
        arch,
        logical_cores,
        total_memory_mb,
        gpu_name,
        directml_available,
        recommended_provider,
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
        Some(status.ull_total_phys / (1024 * 1024))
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
