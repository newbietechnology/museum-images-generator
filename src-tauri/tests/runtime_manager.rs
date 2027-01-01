use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::provider::{
    CpuInfo, ExecutionProvider, GpuInfo, GpuVendor, HardwareSurvey,
};
use museum_image_generator_lib::model::runtime::{
    RuntimeBackendType, RuntimeChannel, RuntimeCompatibility, RuntimeDownloadProgressEvent,
    RuntimeDownloadStatus, RuntimeFormat, RuntimeInstallStatus, RuntimeManifest,
    RuntimeManifestEntry,
};
use museum_image_generator_lib::services::model_manager::download::DiskSpaceChecker;
use museum_image_generator_lib::services::runtime_manager::{
    DefaultRuntimeArchiveExtractor, RuntimeArchiveExtractor, RuntimeDownloadEmitter,
    RuntimeManager, RuntimeManagerDependencies, evaluate_runtime_compatibility,
    load_embedded_runtime_manifest, parse_and_validate_runtime_manifest, recommend_runtime_backend,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-rt-{label}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("temp dir should be created");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct FixedDiskChecker(u64);

impl DiskSpaceChecker for FixedDiskChecker {
    fn available_bytes(&self, _dir: &Path) -> Result<u64, AppError> {
        Ok(self.0)
    }
}

#[derive(Default)]
struct RecordingEmitter {
    events: Mutex<Vec<RuntimeDownloadProgressEvent>>,
}

impl RecordingEmitter {
    fn snapshot(&self) -> Vec<RuntimeDownloadProgressEvent> {
        self.events.lock().expect("lock").clone()
    }
}

impl RuntimeDownloadEmitter for RecordingEmitter {
    fn emit_progress(&self, event: RuntimeDownloadProgressEvent) {
        self.events.lock().expect("lock").push(event);
    }
}

struct CountingExtractor {
    calls: Arc<AtomicUsize>,
    inner: DefaultRuntimeArchiveExtractor,
}

impl RuntimeArchiveExtractor for CountingExtractor {
    fn extract(
        &self,
        verified_artifact: &Path,
        target_dir: &Path,
        entry: &RuntimeManifestEntry,
    ) -> Result<PathBuf, AppError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.extract(verified_artifact, target_dir, entry)
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Builds a minimal valid uncompressed (stored, method 0) ZIP archive containing `entries`.
fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]); // local file header signature
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // compression method: stored (0)
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&0u32.to_le_bytes()); // crc32 (unused by stored extractor)
        out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // compressed size
        out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // uncompressed size
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes()); // filename len
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);
    }
    out
}

fn mock_survey(gpus: Vec<GpuInfo>, simd: Vec<&str>, compatible_cpu: bool) -> HardwareSurvey {
    let has_hw = gpus.iter().any(|g| g.hardware_accelerated);
    let vram_mb = gpus
        .iter()
        .filter(|g| g.hardware_accelerated)
        .filter_map(|g| g.vram_mb)
        .max();
    HardwareSurvey {
        os: "windows".into(),
        cpu: CpuInfo {
            name: "Test x86_64 CPU".into(),
            arch: if compatible_cpu { "x86_64" } else { "aarch64" }.into(),
            logical_cores: 8,
            simd_features: simd.into_iter().map(String::from).collect(),
            compatible: compatible_cpu,
        },
        ram_mb: Some(16384),
        vram_mb,
        gpus,
        directml_available: has_hw,
        recommended_provider: if has_hw {
            ExecutionProvider::DirectMl
        } else {
            ExecutionProvider::Cpu
        },
    }
}

async fn spawn_range_http_server(payload: Vec<u8>) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let url = format!("http://{addr}/runtime.zip");

    let handle = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let payload = payload.clone();
            tokio::spawn(async move {
                let mut req_buf = [0u8; 4096];
                let n = socket.read(&mut req_buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&req_buf[..n]);

                let range_start = req.lines().find_map(|line| {
                    let lower = line.to_ascii_lowercase();
                    if let Some(rest) = lower.strip_prefix("range: bytes=") {
                        let start_str = rest.split('-').next()?.trim();
                        start_str.parse::<usize>().ok()
                    } else {
                        None
                    }
                });

                if let Some(start) = range_start {
                    if start >= payload.len() {
                        let header = "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = socket.write_all(header.as_bytes()).await;
                    } else {
                        let slice = &payload[start..];
                        let header = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                            slice.len(),
                            start,
                            payload.len() - 1,
                            payload.len()
                        );
                        let _ = socket.write_all(header.as_bytes()).await;
                        let _ = socket.write_all(slice).await;
                    }
                } else {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len()
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(&payload).await;
                }
            });
        }
    });

    (url, handle)
}

#[test]
fn embedded_runtime_manifest_is_valid_and_covers_all_four_backends() {
    let manifest = load_embedded_runtime_manifest().expect("embedded runtime manifest valid");
    assert!(manifest.manifest_version >= 1);

    for channel in [RuntimeChannel::Stable, RuntimeChannel::Beta] {
        let backends: Vec<_> = manifest
            .runtimes
            .iter()
            .filter(|r| r.channel == channel)
            .map(|r| r.backend_type)
            .collect();
        assert!(backends.contains(&RuntimeBackendType::Cpu));
        assert!(backends.contains(&RuntimeBackendType::Vulkan));
        assert!(backends.contains(&RuntimeBackendType::Rocm));
        assert!(backends.contains(&RuntimeBackendType::Cuda));
    }
}

#[test]
fn manifest_validation_rejects_bad_sha_license_and_path_traversal() {
    let bad_sha = r#"{
        "manifest_version": 1,
        "updated_at": "2026-12-26T00:00:00Z",
        "runtimes": [{
            "id": "llama-cpp-cpu-win-x64",
            "name": "CPU",
            "format": "gguf",
            "backend_type": "cpu",
            "channel": "stable",
            "version": "b1",
            "description": "d",
            "release_notes": "r",
            "url": "https://example.com/a.zip",
            "sha256": "not-a-sha",
            "size_bytes": 100,
            "license": "MIT",
            "archive_filename": "a.zip",
            "entrypoint_binary": "llama-server.exe"
        }]
    }"#;
    assert!(matches!(
        parse_and_validate_runtime_manifest(bad_sha),
        Err(AppError::ErrValidation(_))
    ));

    let bad_license = bad_sha
        .replace("not-a-sha", &"a".repeat(64))
        .replace("MIT", "Proprietary");
    assert!(matches!(
        parse_and_validate_runtime_manifest(&bad_license),
        Err(AppError::ErrValidation(_))
    ));

    let bad_id = bad_sha
        .replace("not-a-sha", &"a".repeat(64))
        .replace("llama-cpp-cpu-win-x64", "../evil");
    assert!(matches!(
        parse_and_validate_runtime_manifest(&bad_id),
        Err(AppError::ErrValidation(_))
    ));
}

#[test]
fn hardware_compatibility_matrix_matches_gpu_vendor_vram_and_simd() {
    let manifest = load_embedded_runtime_manifest().expect("manifest");
    let stable: Vec<_> = manifest
        .runtimes
        .iter()
        .filter(|e| e.channel == RuntimeChannel::Stable)
        .collect();

    let nvidia_survey = mock_survey(
        vec![GpuInfo {
            name: "NVIDIA GeForce RTX 4070".into(),
            vendor: GpuVendor::Nvidia,
            vram_mb: Some(12288),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        vec!["x86_64", "AVX", "AVX2"],
        true,
    );

    for entry in &stable {
        let (compat, _) = evaluate_runtime_compatibility(entry, &nvidia_survey);
        match entry.backend_type {
            RuntimeBackendType::Cpu | RuntimeBackendType::Vulkan | RuntimeBackendType::Cuda => {
                assert_eq!(compat, RuntimeCompatibility::Compatible)
            }
            RuntimeBackendType::Rocm => assert_eq!(compat, RuntimeCompatibility::NonCompatible),
        }
    }

    let low_vram_amd = mock_survey(
        vec![GpuInfo {
            name: "AMD Radeon RX 550".into(),
            vendor: GpuVendor::Amd,
            vram_mb: Some(2048),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        vec!["x86_64", "AVX"],
        true,
    );

    let rocm = stable
        .iter()
        .find(|e| e.backend_type == RuntimeBackendType::Rocm)
        .expect("rocm");
    let (compat, reason) = evaluate_runtime_compatibility(rocm, &low_vram_amd);
    assert_eq!(compat, RuntimeCompatibility::NonCompatible);
    assert!(reason.expect("reason").contains("VRAM"));
}

#[tokio::test]
async fn resumable_download_verifies_sha256_extracts_stored_zip_and_enforces_lease() {
    let temp = TempDirGuard::new("resume-ok");
    let zip_bytes = build_stored_zip(&[("llama-server.exe", b"MOCK-LLAMA-BINARY-v1")]);
    let expected_sha = sha256_hex(&zip_bytes);
    let (url, server) = spawn_range_http_server(zip_bytes.clone()).await;

    let entry = RuntimeManifestEntry {
        id: "llama-cpp-cpu-win-x64".into(),
        name: "CPU llama.cpp (Windows)".into(),
        format: RuntimeFormat::Gguf,
        backend_type: RuntimeBackendType::Cpu,
        channel: RuntimeChannel::Stable,
        version: "b5420".into(),
        description: "CPU runtime".into(),
        release_notes: "Initial release".into(),
        url,
        sha256: expected_sha,
        size_bytes: zip_bytes.len() as u64,
        license: "MIT".into(),
        archive_filename: "cpu.zip".into(),
        entrypoint_binary: "llama-server.exe".into(),
        required_simd: vec!["x86_64".into()],
        min_vram_mb: 0,
    };

    // Pre-seed a partial `.part` file to verify HTTP Range 206 resume.
    let downloads_dir = temp.path.join(".downloads");
    fs::create_dir_all(&downloads_dir).expect("downloads dir");
    let part_path = downloads_dir.join(entry.part_filename());
    fs::write(&part_path, &zip_bytes[..16]).expect("seed partial file");

    let emitter = Arc::new(RecordingEmitter::default());
    let extract_calls = Arc::new(AtomicUsize::new(0));
    let manager = RuntimeManager::with_dependencies(
        temp.path.clone(),
        RuntimeManagerDependencies {
            manifest_override: Some(RuntimeManifest {
                manifest_version: 1,
                updated_at: "2026-12-26T00:00:00Z".into(),
                runtimes: vec![entry.clone()],
            }),
            hardware_override: Some(mock_survey(vec![], vec!["x86_64", "AVX2"], true)),
            disk_checker: Arc::new(FixedDiskChecker(1024 * 1024 * 1024)),
            emitter: emitter.clone(),
            extractor: Arc::new(CountingExtractor {
                calls: Arc::clone(&extract_calls),
                inner: DefaultRuntimeArchiveExtractor,
            }),
            http_client: reqwest::Client::new(),
        },
    );

    let installed = manager
        .install_runtime(&entry.id, Some(RuntimeChannel::Stable))
        .await
        .expect("resumed install should succeed");

    assert_eq!(installed.status, RuntimeInstallStatus::Installed);
    assert_eq!(installed.installed_version.as_deref(), Some("b5420"));
    assert_eq!(extract_calls.load(Ordering::SeqCst), 1);
    assert!(!part_path.exists(), ".part should be cleaned after install");

    let entrypoint = PathBuf::from(installed.entrypoint_path.expect("entrypoint path"));
    assert!(entrypoint.is_file());
    assert_eq!(
        fs::read(&entrypoint).expect("read binary"),
        b"MOCK-LLAMA-BINARY-v1"
    );

    let statuses: Vec<_> = emitter.snapshot().into_iter().map(|e| e.status).collect();
    assert!(statuses.contains(&RuntimeDownloadStatus::Downloading));
    assert!(statuses.contains(&RuntimeDownloadStatus::Verifying));
    assert!(statuses.contains(&RuntimeDownloadStatus::Extracting));
    assert_eq!(statuses.last(), Some(&RuntimeDownloadStatus::Completed));

    // Active lease blocks deletion until dropped.
    let lease = manager
        .acquire_lease(&entry.id)
        .expect("lease should succeed");
    assert!(matches!(
        manager.delete_runtime(&entry.id),
        Err(AppError::ErrValidation(_))
    ));
    drop(lease);

    manager
        .delete_runtime(&entry.id)
        .expect("delete should succeed after lease drop");
    assert!(
        manager
            .get_installed_runtime(&entry.id)
            .expect("query")
            .is_none()
    );

    server.abort();
}

#[tokio::test]
async fn sha256_mismatch_deletes_part_and_never_invokes_extractor() {
    let temp = TempDirGuard::new("bad-sha");
    let tampered_bytes = build_stored_zip(&[("llama-server.exe", b"TAMPERED-BINARY")]);
    let (url, server) = spawn_range_http_server(tampered_bytes.clone()).await;

    let entry = RuntimeManifestEntry {
        id: "llama-cpp-cpu-win-x64".into(),
        name: "CPU llama.cpp (Windows)".into(),
        format: RuntimeFormat::Gguf,
        backend_type: RuntimeBackendType::Cpu,
        channel: RuntimeChannel::Stable,
        version: "b5420".into(),
        description: "CPU runtime".into(),
        release_notes: "notes".into(),
        url,
        sha256: "0".repeat(64), // deliberate mismatch
        size_bytes: tampered_bytes.len() as u64,
        license: "MIT".into(),
        archive_filename: "cpu.zip".into(),
        entrypoint_binary: "llama-server.exe".into(),
        required_simd: vec!["x86_64".into()],
        min_vram_mb: 0,
    };

    let extract_calls = Arc::new(AtomicUsize::new(0));
    let emitter = Arc::new(RecordingEmitter::default());
    let manager = RuntimeManager::with_dependencies(
        temp.path.clone(),
        RuntimeManagerDependencies {
            manifest_override: Some(RuntimeManifest {
                manifest_version: 1,
                updated_at: "2026-12-26T00:00:00Z".into(),
                runtimes: vec![entry.clone()],
            }),
            hardware_override: Some(mock_survey(vec![], vec!["x86_64"], true)),
            disk_checker: Arc::new(FixedDiskChecker(1024 * 1024 * 1024)),
            emitter: emitter.clone(),
            extractor: Arc::new(CountingExtractor {
                calls: Arc::clone(&extract_calls),
                inner: DefaultRuntimeArchiveExtractor,
            }),
            http_client: reqwest::Client::new(),
        },
    );

    let err = manager
        .install_runtime(&entry.id, Some(RuntimeChannel::Stable))
        .await
        .expect_err("tampered archive must be rejected");
    assert_eq!(err, AppError::ErrModelChecksum(entry.id.clone()));
    assert_eq!(
        extract_calls.load(Ordering::SeqCst),
        0,
        "extractor must NEVER run on unverified artifacts"
    );
    assert!(
        !temp
            .path
            .join(".downloads")
            .join(entry.part_filename())
            .exists(),
        "tampered .part file must be deleted immediately"
    );

    server.abort();
}

#[tokio::test]
async fn disk_space_guard_and_update_checker_work_across_channels() {
    let temp = TempDirGuard::new("disk-and-updates");
    let bin_bytes = b"RAW-BINARY-PAYLOAD".to_vec();
    let sha = sha256_hex(&bin_bytes);
    let (url, server) = spawn_range_http_server(bin_bytes.clone()).await;

    let stable_v1 = RuntimeManifestEntry {
        id: "llama-cpp-cpu-win-x64".into(),
        name: "CPU llama.cpp".into(),
        format: RuntimeFormat::Gguf,
        backend_type: RuntimeBackendType::Cpu,
        channel: RuntimeChannel::Stable,
        version: "b5420".into(),
        description: "CPU".into(),
        release_notes: "v1".into(),
        url: url.clone(),
        sha256: sha.clone(),
        size_bytes: bin_bytes.len() as u64,
        license: "MIT".into(),
        archive_filename: "cpu.bin".into(),
        entrypoint_binary: "llama-server.exe".into(),
        required_simd: vec!["x86_64".into()],
        min_vram_mb: 0,
    };

    // 1. Insufficient disk space (< 1.2x) fails cleanly before transfer.
    let low_disk_mgr = RuntimeManager::with_dependencies(
        temp.path.clone(),
        RuntimeManagerDependencies {
            manifest_override: Some(RuntimeManifest {
                manifest_version: 1,
                updated_at: "2026-12-26T00:00:00Z".into(),
                runtimes: vec![stable_v1.clone()],
            }),
            hardware_override: Some(mock_survey(vec![], vec!["x86_64"], true)),
            disk_checker: Arc::new(FixedDiskChecker(1)),
            emitter: Arc::new(RecordingEmitter::default()),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );
    assert!(matches!(
        low_disk_mgr
            .install_runtime(&stable_v1.id, Some(RuntimeChannel::Stable))
            .await,
        Err(AppError::ErrDiskSpace { .. })
    ));

    // 2. Install v1, then check Beta channel updates (different version -> update_available = true).
    let mut beta_v2 = stable_v1.clone();
    beta_v2.channel = RuntimeChannel::Beta;
    beta_v2.version = "b5510-beta".into();
    beta_v2.release_notes = "Beta update".into();

    let manager = RuntimeManager::with_dependencies(
        temp.path.clone(),
        RuntimeManagerDependencies {
            manifest_override: Some(RuntimeManifest {
                manifest_version: 2,
                updated_at: "2026-12-26T00:00:00Z".into(),
                runtimes: vec![stable_v1.clone(), beta_v2.clone()],
            }),
            hardware_override: Some(mock_survey(vec![], vec!["x86_64"], true)),
            disk_checker: Arc::new(FixedDiskChecker(1024 * 1024)),
            emitter: Arc::new(RecordingEmitter::default()),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );

    manager
        .install_runtime(&stable_v1.id, Some(RuntimeChannel::Stable))
        .await
        .expect("install v1");

    let stable_updates = manager
        .check_updates(RuntimeChannel::Stable, None)
        .await
        .expect("stable updates");
    assert_eq!(stable_updates.len(), 1);
    assert!(!stable_updates[0].update_available);

    let beta_updates = manager
        .check_updates(RuntimeChannel::Beta, None)
        .await
        .expect("beta updates");
    assert_eq!(beta_updates.len(), 1);
    assert!(beta_updates[0].update_available);
    assert_eq!(beta_updates[0].installed_version.as_deref(), Some("b5420"));
    assert_eq!(beta_updates[0].latest_version, "b5510-beta");

    server.abort();
}

#[tokio::test]
async fn set_active_runtime_validates_install_and_persists_in_config_store() {
    use museum_image_generator_lib::commands::runtimes::set_active_runtime_in_store;
    use museum_image_generator_lib::services::config_store::{ConfigStore, SETTINGS_FILENAME};

    let temp = TempDirGuard::new("set-active-runtime");
    let zip_bytes = build_stored_zip(&[("llama-server.exe", b"binary-cpu-active")]);
    let (url, server) = spawn_range_http_server(zip_bytes.clone()).await;

    let cpu_entry = RuntimeManifestEntry {
        id: "llama-cpp-cpu-win-x64".into(),
        name: "CPU llama.cpp".into(),
        format: RuntimeFormat::Gguf,
        backend_type: RuntimeBackendType::Cpu,
        channel: RuntimeChannel::Stable,
        version: "b5420".into(),
        description: "CPU".into(),
        release_notes: "v1".into(),
        url,
        sha256: sha256_hex(&zip_bytes),
        size_bytes: zip_bytes.len() as u64,
        license: "MIT".into(),
        archive_filename: "cpu.zip".into(),
        entrypoint_binary: "llama-server.exe".into(),
        required_simd: vec!["x86_64".into()],
        min_vram_mb: 0,
    };

    let manager = RuntimeManager::with_dependencies(
        temp.path.join("runtimes"),
        RuntimeManagerDependencies {
            manifest_override: Some(RuntimeManifest {
                manifest_version: 1,
                updated_at: "2026-12-26T00:00:00Z".into(),
                runtimes: vec![cpu_entry.clone()],
            }),
            hardware_override: Some(mock_survey(vec![], vec!["x86_64"], true)),
            disk_checker: Arc::new(FixedDiskChecker(1024 * 1024)),
            emitter: Arc::new(RecordingEmitter::default()),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );
    let store =
        ConfigStore::load_or_default(temp.path.join(SETTINGS_FILENAME)).expect("init config store");

    // Unsupported format and uninstalled runtime are rejected cleanly.
    assert!(matches!(
        set_active_runtime_in_store(&manager, &store, "onnx", &cpu_entry.id),
        Err(AppError::ErrValidation(_))
    ));
    assert!(matches!(
        set_active_runtime_in_store(&manager, &store, "gguf", &cpu_entry.id),
        Err(AppError::ErrModelMissing(_))
    ));

    // After installation, setting active runtime persists in settings.json and reflects in list_runtimes.
    manager
        .install_runtime(&cpu_entry.id, Some(RuntimeChannel::Stable))
        .await
        .expect("install cpu runtime");

    let updated = set_active_runtime_in_store(&manager, &store, "GGUF", &cpu_entry.id)
        .expect("set active runtime");
    assert_eq!(
        updated.active_runtimes.get("gguf").map(String::as_str),
        Some(cpu_entry.id.as_str())
    );

    let listed = manager
        .list_runtimes(
            Some(RuntimeChannel::Stable),
            updated.active_runtimes.get("gguf").map(String::as_str),
        )
        .expect("list runtimes");
    assert_eq!(listed.len(), 1);
    assert!(listed[0].is_active);

    server.abort();
}

#[test]
fn embedded_manifest_pins_verified_b13718_and_b13721_assets() {
    use museum_image_generator_lib::model::catalog::{ModelFeature, ModelFormat};
    use museum_image_generator_lib::services::model_manager::manifest::load_embedded_manifest;

    let manifest = load_embedded_runtime_manifest().expect("embedded manifest should parse");
    assert!(manifest.manifest_version >= 3);
    assert_eq!(manifest.runtimes.len(), 10);

    let stable_rocm = manifest
        .runtimes
        .iter()
        .find(|entry| {
            entry.id == "llama-cpp-rocm-win-x64" && entry.channel == RuntimeChannel::Stable
        })
        .expect("stable ROCm entry");
    assert_eq!(stable_rocm.version, "b13718");
    assert!(
        stable_rocm
            .url
            .contains("llama-b13718-bin-win-rocm-10.0-x64.zip")
    );

    let beta_cpu = manifest
        .runtimes
        .iter()
        .find(|entry| entry.id == "llama-cpp-cpu-win-x64" && entry.channel == RuntimeChannel::Beta)
        .expect("beta CPU entry");
    assert_eq!(beta_cpu.version, "b13721");
    assert!(beta_cpu.url.contains("llama-b13721-bin-win-cpu-x64.zip"));

    let whisper_cpu = manifest
        .runtimes
        .iter()
        .find(|entry| {
            entry.id == "whisper-cpp-cpu-win-x64" && entry.channel == RuntimeChannel::Stable
        })
        .expect("stable whisper CPU entry");
    assert_eq!(whisper_cpu.format, RuntimeFormat::Whisper);
    assert_eq!(whisper_cpu.backend_type, RuntimeBackendType::Cpu);
    assert_eq!(whisper_cpu.version, "b5907");
    assert_eq!(whisper_cpu.entrypoint_binary, "whisper-cli.exe");

    let whisper_cuda = manifest
        .runtimes
        .iter()
        .find(|entry| {
            entry.id == "whisper-cpp-cuda-win-x64" && entry.channel == RuntimeChannel::Stable
        })
        .expect("stable whisper CUDA entry");
    assert_eq!(whisper_cuda.format, RuntimeFormat::Whisper);
    assert_eq!(whisper_cuda.backend_type, RuntimeBackendType::Cuda);
    assert_eq!(whisper_cuda.version, "b5907");
    assert_eq!(whisper_cuda.entrypoint_binary, "whisper-cli.exe");

    for entry in &manifest.runtimes {
        assert_ne!(
            entry.sha256,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    let model_manifest = load_embedded_manifest().expect("embedded model manifest should parse");
    assert!(model_manifest.manifest_version >= 7);
    let whisper_tiny = model_manifest
        .models
        .iter()
        .find(|m| m.id == "whisper-tiny")
        .expect("whisper-tiny in model manifest");
    assert_eq!(whisper_tiny.feature, ModelFeature::YtTranscript);
    assert_eq!(whisper_tiny.format, ModelFormat::Ggml);
    assert_eq!(whisper_tiny.license, "MIT");
    assert!(whisper_tiny.default);

    let whisper_base = model_manifest
        .models
        .iter()
        .find(|m| m.id == "whisper-base")
        .expect("whisper-base in model manifest");
    assert_eq!(whisper_base.feature, ModelFeature::YtTranscript);
    assert_eq!(whisper_base.format, ModelFormat::Ggml);
    assert_eq!(whisper_base.license, "MIT");
    assert!(!whisper_base.default);
}

#[tokio::test]
async fn http_404_download_returns_actionable_validation_error() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local addr");
    let server = tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let _ = socket
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
        }
    });

    let temp = TempDirGuard::new("http-404");
    let cpu_entry = RuntimeManifestEntry {
        id: "llama-cpp-cpu-win-x64".into(),
        name: "CPU llama.cpp (Windows)".into(),
        format: RuntimeFormat::Gguf,
        backend_type: RuntimeBackendType::Cpu,
        channel: RuntimeChannel::Stable,
        version: "b13718".into(),
        description: "CPU runtime".into(),
        release_notes: "Notes".into(),
        url: format!("http://{addr}/missing.zip"),
        sha256: "a".repeat(64),
        size_bytes: 1024,
        license: "MIT".into(),
        archive_filename: "missing.zip".into(),
        entrypoint_binary: "llama-server.exe".into(),
        required_simd: vec!["x86_64".into()],
        min_vram_mb: 0,
    };

    let manager = RuntimeManager::with_dependencies(
        temp.path.join("runtimes"),
        RuntimeManagerDependencies {
            manifest_override: Some(RuntimeManifest {
                manifest_version: 2,
                updated_at: "2026-12-26T10:00:00Z".into(),
                runtimes: vec![cpu_entry.clone()],
            }),
            hardware_override: Some(mock_survey(vec![], vec!["x86_64"], true)),
            disk_checker: Arc::new(FixedDiskChecker(1024 * 1024)),
            emitter: Arc::new(RecordingEmitter::default()),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );

    let err = manager
        .install_runtime(&cpu_entry.id, Some(RuntimeChannel::Stable))
        .await
        .expect_err("404 should fail");
    match err {
        AppError::ErrValidation(msg) => {
            assert!(msg.contains("404"), "unexpected message: {msg}");
            assert!(
                msg.contains("release asset not found on server"),
                "unexpected message: {msg}"
            );
        }
        other => panic!("expected ErrValidation for HTTP 404, got {other:?}"),
    }

    server.abort();
}

#[test]
fn recommend_runtime_backend_aligns_with_gpu_vendor_vram_and_compute_mode() {
    let nvidia_survey = mock_survey(
        vec![GpuInfo {
            name: "NVIDIA GeForce RTX 4060".into(),
            vendor: GpuVendor::Nvidia,
            vram_mb: Some(8192),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        vec!["x86_64", "AVX2"],
        true,
    );
    assert_eq!(
        recommend_runtime_backend(&nvidia_survey, ExecutionProvider::Auto),
        RuntimeBackendType::Cuda
    );
    assert_eq!(
        recommend_runtime_backend(&nvidia_survey, ExecutionProvider::Cpu),
        RuntimeBackendType::Cpu
    );

    let amd_survey = mock_survey(
        vec![GpuInfo {
            name: "AMD Radeon RX 7700 XT".into(),
            vendor: GpuVendor::Amd,
            vram_mb: Some(12288),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        vec!["x86_64", "AVX2"],
        true,
    );
    assert_eq!(
        recommend_runtime_backend(&amd_survey, ExecutionProvider::Auto),
        RuntimeBackendType::Rocm
    );

    let intel_survey = mock_survey(
        vec![GpuInfo {
            name: "Intel Iris Xe Graphics".into(),
            vendor: GpuVendor::Intel,
            vram_mb: Some(2048),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        vec!["x86_64", "AVX2"],
        true,
    );
    assert_eq!(
        recommend_runtime_backend(&intel_survey, ExecutionProvider::Auto),
        RuntimeBackendType::Vulkan
    );

    let cpu_only_survey = mock_survey(vec![], vec!["x86_64"], false);
    assert_eq!(
        recommend_runtime_backend(&cpu_only_survey, ExecutionProvider::Auto),
        RuntimeBackendType::Cpu
    );
}

#[tokio::test]
async fn resolve_active_runtime_honors_cpu_mode_and_gpu_fallback() {
    use museum_image_generator_lib::model::settings::AppSettings;

    let archive = build_stored_zip(&[("llama-server.exe", b"stub-bin")]);
    let sha = sha256_hex(&archive);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let archive_clone = archive.clone();
    let server = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let payload = archive_clone.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(&payload).await;
            });
        }
    });

    let temp = TempDirGuard::new("resolve-active");
    let cpu_entry = RuntimeManifestEntry {
        id: "llama-cpp-cpu-win-x64".into(),
        name: "CPU llama.cpp".into(),
        format: RuntimeFormat::Gguf,
        backend_type: RuntimeBackendType::Cpu,
        channel: RuntimeChannel::Stable,
        version: "b13718".into(),
        description: "CPU".into(),
        release_notes: "Notes".into(),
        url: format!("http://{addr}/cpu.zip"),
        sha256: sha.clone(),
        size_bytes: archive.len() as u64,
        license: "MIT".into(),
        archive_filename: "cpu.zip".into(),
        entrypoint_binary: "llama-server.exe".into(),
        required_simd: vec!["x86_64".into()],
        min_vram_mb: 0,
    };
    let cuda_entry = RuntimeManifestEntry {
        id: "llama-cpp-cuda-win-x64".into(),
        name: "CUDA llama.cpp".into(),
        backend_type: RuntimeBackendType::Cuda,
        url: format!("http://{addr}/cuda.zip"),
        archive_filename: "cuda.zip".into(),
        min_vram_mb: 4096,
        ..cpu_entry.clone()
    };

    let whisper_cpu_entry = RuntimeManifestEntry {
        id: "whisper-cpp-cpu-win-x64".into(),
        name: "CPU whisper.cpp".into(),
        format: RuntimeFormat::Whisper,
        backend_type: RuntimeBackendType::Cpu,
        url: format!("http://{addr}/whisper-cpu.zip"),
        archive_filename: "whisper-cpu.zip".into(),
        entrypoint_binary: "whisper-cli.exe".into(),
        min_vram_mb: 0,
        ..cpu_entry.clone()
    };
    let whisper_cuda_entry = RuntimeManifestEntry {
        id: "whisper-cpp-cuda-win-x64".into(),
        name: "CUDA whisper.cpp".into(),
        backend_type: RuntimeBackendType::Cuda,
        url: format!("http://{addr}/whisper-cuda.zip"),
        archive_filename: "whisper-cuda.zip".into(),
        min_vram_mb: 2048,
        ..whisper_cpu_entry.clone()
    };
    let whisper_archive = build_stored_zip(&[("Release/whisper-cli.exe", b"stub-whisper-bin")]);
    let whisper_sha = sha256_hex(&whisper_archive);
    let mut whisper_cpu_entry = whisper_cpu_entry;
    whisper_cpu_entry.sha256 = whisper_sha.clone();
    whisper_cpu_entry.size_bytes = whisper_archive.len() as u64;
    let mut whisper_cuda_entry = whisper_cuda_entry;
    whisper_cuda_entry.sha256 = whisper_sha;
    whisper_cuda_entry.size_bytes = whisper_archive.len() as u64;

    let nvidia_survey = mock_survey(
        vec![GpuInfo {
            name: "NVIDIA GeForce RTX 4070".into(),
            vendor: GpuVendor::Nvidia,
            vram_mb: Some(12288),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        vec!["x86_64", "AVX2"],
        true,
    );

    let manager = RuntimeManager::with_dependencies(
        temp.path.join("runtimes"),
        RuntimeManagerDependencies {
            manifest_override: Some(RuntimeManifest {
                manifest_version: 3,
                updated_at: "2027-01-01T00:00:00Z".into(),
                runtimes: vec![
                    cpu_entry.clone(),
                    cuda_entry.clone(),
                    whisper_cpu_entry.clone(),
                    whisper_cuda_entry.clone(),
                ],
            }),
            hardware_override: Some(nvidia_survey),
            disk_checker: Arc::new(FixedDiskChecker(10 * 1024 * 1024)),
            emitter: Arc::new(RecordingEmitter::default()),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );

    manager
        .install_runtime(&cpu_entry.id, Some(RuntimeChannel::Stable))
        .await
        .expect("install cpu");

    // Only CPU installed on NVIDIA host: falls back cleanly to CPU with fallback_to_cpu = true.
    let mut settings = AppSettings::default();
    let fallback = manager
        .resolve_active_runtime(RuntimeFormat::Gguf, &settings)
        .expect("resolve fallback");
    assert_eq!(fallback.pack.id, cpu_entry.id);
    assert_eq!(fallback.recommended_backend, RuntimeBackendType::Cuda);
    assert!(fallback.fallback_to_cpu);

    // Install CUDA: hardware ranking selects CUDA pack even when ONNX ExecutionProvider is Cpu!
    manager
        .install_runtime(&cuda_entry.id, Some(RuntimeChannel::Stable))
        .await
        .expect("install cuda");
    settings.execution_provider = ExecutionProvider::Cpu;
    let decoupled_gpu = manager
        .resolve_active_runtime(RuntimeFormat::Gguf, &settings)
        .expect("resolve decoupled cuda");
    assert_eq!(decoupled_gpu.pack.id, cuda_entry.id);
    assert!(!decoupled_gpu.fallback_to_cpu);

    // Explicitly active CPU pack in Settings -> Runtime wins even when ONNX EP is DirectMl!
    settings.execution_provider = ExecutionProvider::DirectMl;
    settings
        .active_runtimes
        .insert("gguf".to_string(), cpu_entry.id.clone());
    let active_cpu = manager
        .resolve_active_runtime(RuntimeFormat::Gguf, &settings)
        .expect("resolve active cpu");
    assert_eq!(active_cpu.pack.id, cpu_entry.id);

    // Explicitly active CUDA pack wins even when ONNX EP is Cpu; resolve_cpu_fallback_runtime still finds CPU!
    settings.execution_provider = ExecutionProvider::Cpu;
    settings
        .active_runtimes
        .insert("gguf".to_string(), cuda_entry.id.clone());
    let active_cuda = manager
        .resolve_active_runtime(RuntimeFormat::Gguf, &settings)
        .expect("resolve active cuda");
    assert_eq!(active_cuda.pack.id, cuda_entry.id);
    let cpu_fallback = manager
        .resolve_cpu_fallback_runtime(RuntimeFormat::Gguf, RuntimeChannel::Stable)
        .expect("resolve cpu fallback pack");
    assert_eq!(cpu_fallback.id, cpu_entry.id);

    // Verify nested zip entrypoint (`Release/whisper-cli.exe`) extraction & Whisper decoupled active resolution.
    let whisper_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let whisper_addr = whisper_listener.local_addr().expect("addr");
    let w_bytes = whisper_archive.clone();
    let w_server = tokio::spawn(async move {
        while let Ok((mut socket, _)) = whisper_listener.accept().await {
            let payload = w_bytes.clone();
            tokio::spawn(async move {
                let mut req = [0u8; 512];
                let _ = socket.read(&mut req).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(&payload).await;
            });
        }
    });
    let mut w_cpu = whisper_cpu_entry;
    w_cpu.url = format!("http://{whisper_addr}/whisper-cpu.zip");
    let mut w_cuda = whisper_cuda_entry;
    w_cuda.url = format!("http://{whisper_addr}/whisper-cuda.zip");
    let w_manager = RuntimeManager::with_dependencies(
        temp.path.join("whisper_runtimes"),
        RuntimeManagerDependencies {
            manifest_override: Some(RuntimeManifest {
                manifest_version: 3,
                updated_at: "2027-01-01T00:00:00Z".into(),
                runtimes: vec![w_cpu.clone(), w_cuda.clone()],
            }),
            hardware_override: Some(mock_survey(
                vec![GpuInfo {
                    name: "NVIDIA GeForce RTX 4070".into(),
                    vendor: GpuVendor::Nvidia,
                    vram_mb: Some(12288),
                    hardware_accelerated: true,
                    adapter_index: Some(0),
                }],
                vec!["x86_64", "AVX2"],
                true,
            )),
            disk_checker: Arc::new(FixedDiskChecker(10 * 1024 * 1024)),
            emitter: Arc::new(RecordingEmitter::default()),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );
    let installed_w_cuda = w_manager
        .install_runtime(&w_cuda.id, Some(RuntimeChannel::Stable))
        .await
        .expect("install nested whisper cuda zip");
    let nested_entry = installed_w_cuda
        .entrypoint_path
        .as_deref()
        .expect("nested whisper entrypoint");
    assert!(nested_entry.ends_with("whisper-cli.exe"));
    assert_eq!(
        Path::new(nested_entry)
            .parent()
            .and_then(|dir| dir.file_name()),
        Some(std::ffi::OsStr::new("Release")),
        "nested ZIP path must preserve Release/ folder"
    );
    w_manager
        .install_runtime(&w_cpu.id, Some(RuntimeChannel::Stable))
        .await
        .expect("install nested whisper cpu zip");

    // Whisper follows Settings -> Runtime active pack independent of ONNX ExecutionProvider,
    // and still resolves Stable Whisper packs when runtime_update_channel is switched to Beta.
    let mut w_settings = AppSettings {
        execution_provider: ExecutionProvider::Cpu,
        runtime_update_channel: RuntimeChannel::Beta,
        ..AppSettings::default()
    };
    let w_beta_fallback = w_manager
        .resolve_active_runtime(RuntimeFormat::Whisper, &w_settings)
        .expect("whisper resolves Stable CUDA even when channel is Beta and ONNX EP is Cpu");
    assert_eq!(w_beta_fallback.pack.id, w_cuda.id);

    let w_cpu_beta_fb = w_manager
        .resolve_cpu_fallback_runtime(RuntimeFormat::Whisper, RuntimeChannel::Beta)
        .expect("cpu fallback resolves Stable whisper CPU pack when channel is Beta");
    assert_eq!(w_cpu_beta_fb.id, w_cpu.id);

    w_settings.execution_provider = ExecutionProvider::DirectMl;
    w_settings
        .active_runtimes
        .insert("whisper".to_string(), w_cpu.id.clone());
    let w_active_cpu = w_manager
        .resolve_active_runtime(RuntimeFormat::Whisper, &w_settings)
        .expect("whisper honors active CPU pack even when ONNX EP is DirectMl");
    assert_eq!(w_active_cpu.pack.id, w_cpu.id);

    // On a 3 GB NVIDIA laptop (< 4096 MB -> recommends Vulkan), Whisper CUDA (min_vram_mb=2048)
    // must still be selected over CPU when no Vulkan Whisper pack exists.
    let low_vram_nvidia_manager = RuntimeManager::with_dependencies(
        temp.path.join("whisper_runtimes"),
        RuntimeManagerDependencies {
            manifest_override: Some(RuntimeManifest {
                manifest_version: 3,
                updated_at: "2027-01-01T00:00:00Z".into(),
                runtimes: vec![w_cpu.clone(), w_cuda.clone()],
            }),
            hardware_override: Some(mock_survey(
                vec![GpuInfo {
                    name: "NVIDIA GeForce GTX 1060 3GB".into(),
                    vendor: GpuVendor::Nvidia,
                    vram_mb: Some(3072),
                    hardware_accelerated: true,
                    adapter_index: Some(0),
                }],
                vec!["x86_64", "AVX2"],
                true,
            )),
            disk_checker: Arc::new(FixedDiskChecker(10 * 1024 * 1024)),
            emitter: Arc::new(RecordingEmitter::default()),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );
    let low_vram_sel = low_vram_nvidia_manager
        .resolve_active_runtime(RuntimeFormat::Whisper, &AppSettings::default())
        .expect("3 GB NVIDIA host must still pick compatible 2 GB CUDA whisper pack");
    assert_eq!(low_vram_sel.pack.id, w_cuda.id);

    w_server.abort();
    server.abort();
}
