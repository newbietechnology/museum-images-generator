use museum_image_generator_lib::model::catalog::{
    ModelDownloadProgressEvent, ModelDownloadStatus, ModelFeature, ModelFormat, ModelInstallStatus,
    ModelManifest, ModelManifestEntry, ModelManifestSource,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::settings::PartialAppSettings;
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    DiskSpaceChecker, ModelDownloadEmitter, SystemDiskSpaceChecker, compute_file_sha256,
    required_disk_bytes,
};
use museum_image_generator_lib::services::model_manager::manifest::{
    ALLOWED_LICENSES, MANIFEST_CACHE_FILENAME, load_effective_manifest, load_embedded_manifest,
    parse_and_validate_manifest, write_manifest_cache,
};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-mm-{label}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct MockDiskChecker {
    available: u64,
}

impl DiskSpaceChecker for MockDiskChecker {
    fn available_bytes(&self, _dir: &Path) -> Result<u64, AppError> {
        Ok(self.available)
    }
}

#[derive(Default)]
struct RecordingEmitter {
    events: Mutex<Vec<ModelDownloadProgressEvent>>,
}

impl RecordingEmitter {
    fn snapshot(&self) -> Vec<ModelDownloadProgressEvent> {
        self.events.lock().expect("lock emitter").clone()
    }
}

impl ModelDownloadEmitter for RecordingEmitter {
    fn emit_progress(&self, event: ModelDownloadProgressEvent) {
        self.events.lock().expect("lock emitter").push(event);
    }
}

struct MockServerConfig {
    payload: Vec<u8>,
    support_range: bool,
    chunk_size: usize,
    chunk_delay: Duration,
}

struct MockHttpServer {
    base_url: String,
    request_count: Arc<AtomicUsize>,
    range_headers: Arc<Mutex<Vec<Option<String>>>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockHttpServer {
    fn start(config: MockServerConfig) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback listener");
        listener
            .set_nonblocking(true)
            .expect("set nonblocking listener");
        let addr = listener.local_addr().expect("listener addr");

        let request_count = Arc::new(AtomicUsize::new(0));
        let range_headers = Arc::new(Mutex::new(Vec::new()));
        let shutdown = Arc::new(AtomicBool::new(false));

        let req_count_clone = Arc::clone(&request_count);
        let range_clone = Arc::clone(&range_headers);
        let shutdown_clone = Arc::clone(&shutdown);
        let config = Arc::new(config);

        let handle = thread::spawn(move || {
            while !shutdown_clone.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

                        let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
                        let mut range_value: Option<String> = None;
                        let mut line = String::new();
                        let mut first = true;

                        while let Ok(read) = reader.read_line(&mut line) {
                            if read == 0 || line == "\r\n" || line == "\n" {
                                break;
                            }
                            if !first {
                                let trimmed = line.trim();
                                if let Some((k, v)) = trimmed.split_once(':')
                                    && k.eq_ignore_ascii_case("range")
                                {
                                    range_value = Some(v.trim().to_string());
                                }
                            }
                            first = false;
                            line.clear();
                        }

                        req_count_clone.fetch_add(1, Ordering::SeqCst);
                        range_clone
                            .lock()
                            .expect("lock ranges")
                            .push(range_value.clone());

                        let parsed_start = if config.support_range {
                            range_value
                                .as_deref()
                                .and_then(|v| v.strip_prefix("bytes="))
                                .and_then(|v| v.strip_suffix('-'))
                                .and_then(|v| v.parse::<usize>().ok())
                        } else {
                            None
                        };

                        let (status_line, slice): (&str, &[u8]) = match parsed_start {
                            Some(start) if start < config.payload.len() => {
                                ("HTTP/1.1 206 Partial Content", &config.payload[start..])
                            }
                            Some(_) => ("HTTP/1.1 416 Range Not Satisfiable", &[]),
                            None => ("HTTP/1.1 200 OK", &config.payload[..]),
                        };

                        let headers = format!(
                            "{status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            slice.len()
                        );
                        if stream.write_all(headers.as_bytes()).is_err() {
                            continue;
                        }

                        let chunk_size = config.chunk_size.max(1);
                        for chunk in slice.chunks(chunk_size) {
                            if stream.write_all(chunk).is_err() {
                                break;
                            }
                            let _ = stream.flush();
                            if !config.chunk_delay.is_zero() {
                                thread::sleep(config.chunk_delay);
                            }
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://127.0.0.1:{}", addr.port()),
            request_count,
            range_headers,
            shutdown,
            handle: Some(handle),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.base_url)
    }

    fn requests(&self) -> usize {
        self.request_count.load(Ordering::SeqCst)
    }

    fn recorded_ranges(&self) -> Vec<Option<String>> {
        self.range_headers.lock().expect("lock ranges").clone()
    }
}

impl Drop for MockHttpServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let dir = TempDirGuard::new("hash");
    let file = dir.path().join("payload.bin");
    fs::write(&file, bytes).expect("write hash fixture");
    compute_file_sha256(&file).expect("compute sha256")
}

fn test_manifest(url: String, payload: &[u8], sha256: String) -> ModelManifest {
    ModelManifest {
        manifest_version: 1,
        updated_at: "2026-12-25T15:30:00Z".to_string(),
        models: vec![
            ModelManifestEntry {
                id: "birefnet-lite".to_string(),
                name: "BiRefNet-lite".to_string(),
                feature: ModelFeature::RemoveBg,
                version: "1.0.0".to_string(),
                format: ModelFormat::Onnx,
                url: url.clone(),
                sha256: sha256.clone(),
                size_bytes: payload.len() as u64,
                license: "MIT".to_string(),
                default: true,
                min_ram_mb: 4096,
            },
            ModelManifestEntry {
                id: "isnet-general".to_string(),
                name: "IS-Net General".to_string(),
                feature: ModelFeature::RemoveBg,
                version: "1.0.0".to_string(),
                format: ModelFormat::Onnx,
                url,
                sha256,
                size_bytes: payload.len() as u64,
                license: "Apache-2.0".to_string(),
                default: false,
                min_ram_mb: 2048,
            },
        ],
    }
}

#[test]
fn embedded_manifest_loads_valid_osi_catalog_and_excludes_banned_models() {
    let manifest = load_embedded_manifest().expect("embedded manifest must be valid");
    assert!(manifest.manifest_version >= 1);
    assert!(!manifest.updated_at.trim().is_empty());
    assert!(!manifest.models.is_empty());

    for entry in &manifest.models {
        assert!(
            ALLOWED_LICENSES.contains(&entry.license.as_str()),
            "model {} has unexpected license {}",
            entry.id,
            entry.license
        );
        let lowered = format!("{} {} {}", entry.id, entry.name, entry.url).to_ascii_lowercase();
        assert!(!lowered.contains("rmbg-1.4"));
        assert!(!lowered.contains("rmbg-2.0"));
        assert!(!lowered.contains("briaai/rmbg"));
    }
}

#[test]
fn manifest_cache_overrides_embedded_only_when_valid_and_newer() {
    let tmp = TempDirGuard::new("manifest-cache");
    let embedded = load_embedded_manifest().expect("embedded manifest");

    // 1. Missing cache falls back to embedded.
    let initial = load_effective_manifest(tmp.path()).expect("load embedded fallback");
    assert_eq!(initial.source, ModelManifestSource::Embedded);
    assert_eq!(initial.manifest.manifest_version, embedded.manifest_version);

    // 2. Older/equal cached version does not override embedded.
    let mut equal_version = embedded.clone();
    equal_version.updated_at = "2026-12-26T00:00:00Z".to_string();
    write_manifest_cache(tmp.path(), &equal_version).expect("write equal cache");
    let resolved = load_effective_manifest(tmp.path()).expect("load with equal cache");
    assert_eq!(resolved.source, ModelManifestSource::Embedded);

    // 3. Strictly newer valid cached manifest wins.
    let mut newer = embedded.clone();
    newer.manifest_version = embedded.manifest_version + 1;
    newer.updated_at = "2026-12-27T00:00:00Z".to_string();
    write_manifest_cache(tmp.path(), &newer).expect("write newer cache");
    let resolved = load_effective_manifest(tmp.path()).expect("load with newer cache");
    assert_eq!(resolved.source, ModelManifestSource::Cache);
    assert_eq!(resolved.manifest.manifest_version, newer.manifest_version);

    // 4. Corrupt / non-compliant cached manifest falls back to embedded safely.
    let mut banned = newer.clone();
    banned.manifest_version += 1;
    banned.models[0].id = "rmbg-2.0".to_string();
    let banned_json = serde_json::to_string(&banned).expect("serialize banned");
    assert!(matches!(
        parse_and_validate_manifest(&banned_json),
        Err(AppError::ErrValidation(_))
    ));
    fs::write(tmp.path().join(MANIFEST_CACHE_FILENAME), banned_json).expect("write banned cache");
    let fallback = load_effective_manifest(tmp.path()).expect("fallback on banned cache");
    assert_eq!(fallback.source, ModelManifestSource::Embedded);

    // 5. Disallowed license is rejected.
    let mut bad_license = newer.clone();
    bad_license.models[0].license = "CC-BY-NC-4.0".to_string();
    let bad_license_json = serde_json::to_string(&bad_license).expect("serialize bad license");
    assert!(matches!(
        parse_and_validate_manifest(&bad_license_json),
        Err(AppError::ErrValidation(_))
    ));
}

#[tokio::test]
async fn download_model_streams_verifies_sha256_emits_progress_and_promotes_atomically() {
    let tmp = TempDirGuard::new("fresh-download");
    let payload: Vec<u8> = (0..(128 * 1024)).map(|i| (i % 251) as u8).collect();
    let digest = sha256_bytes(&payload);

    let server = MockHttpServer::start(MockServerConfig {
        payload: payload.clone(),
        support_range: true,
        chunk_size: 16 * 1024,
        chunk_delay: Duration::ZERO,
    });

    let store = ConfigStore::with_defaults(tmp.path().join("settings.json"));
    let models_dir = tmp.path().join("models");
    let emitter = Arc::new(RecordingEmitter::default());
    let manifest = test_manifest(server.url("birefnet-lite.onnx"), &payload, digest);

    let manager = ModelManager::with_dependencies(
        store,
        models_dir.clone(),
        Some(manifest),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        emitter.clone(),
    );

    let installed = manager
        .download_model("birefnet-lite")
        .await
        .expect("fresh download succeeds");

    assert_eq!(installed, models_dir.join("birefnet-lite.onnx"));
    assert!(installed.exists());
    assert!(!models_dir.join("birefnet-lite.onnx.part").exists());
    assert_eq!(fs::read(&installed).expect("read installed"), payload);

    let events = emitter.snapshot();
    assert!(
        events
            .iter()
            .any(|e| e.status == ModelDownloadStatus::Downloading)
    );
    assert!(
        events
            .iter()
            .any(|e| e.status == ModelDownloadStatus::Verifying)
    );
    assert_eq!(
        events.last().map(|e| e.status),
        Some(ModelDownloadStatus::Completed)
    );

    let models = manager.list_models().expect("list models");
    let birefnet = models
        .iter()
        .find(|m| m.id == "birefnet-lite")
        .expect("find birefnet");
    assert_eq!(birefnet.status, ModelInstallStatus::Installed);
    assert_eq!(birefnet.bytes_on_disk, payload.len() as u64);
    assert!(birefnet.installed_path.is_some());
}

#[tokio::test]
async fn download_model_resumes_from_existing_part_using_http_range_206() {
    let tmp = TempDirGuard::new("resume-206");
    let payload: Vec<u8> = (0..(96 * 1024)).map(|i| ((i * 7) % 256) as u8).collect();
    let digest = sha256_bytes(&payload);
    let split_at = 40 * 1024;

    let server = MockHttpServer::start(MockServerConfig {
        payload: payload.clone(),
        support_range: true,
        chunk_size: 8 * 1024,
        chunk_delay: Duration::ZERO,
    });

    let store = ConfigStore::with_defaults(tmp.path().join("settings.json"));
    let models_dir = tmp.path().join("models");
    fs::create_dir_all(&models_dir).expect("create models dir");
    fs::write(
        models_dir.join("birefnet-lite.onnx.part"),
        &payload[..split_at],
    )
    .expect("seed partial file");

    let emitter = Arc::new(RecordingEmitter::default());
    let manifest = test_manifest(server.url("birefnet-lite.onnx"), &payload, digest);

    let manager = ModelManager::with_dependencies(
        store,
        models_dir.clone(),
        Some(manifest),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        emitter,
    );

    let installed = manager
        .download_model("birefnet-lite")
        .await
        .expect("resumed download succeeds");

    assert_eq!(fs::read(&installed).expect("read resumed file"), payload);
    assert_eq!(
        server.recorded_ranges(),
        vec![Some(format!("bytes={split_at}-"))]
    );
}

#[tokio::test]
async fn download_model_restarts_cleanly_when_server_ignores_range_with_200() {
    let tmp = TempDirGuard::new("resume-200-fallback");
    let payload: Vec<u8> = (0..(64 * 1024)).map(|i| ((i * 3) % 256) as u8).collect();
    let digest = sha256_bytes(&payload);

    let server = MockHttpServer::start(MockServerConfig {
        payload: payload.clone(),
        support_range: false,
        chunk_size: 16 * 1024,
        chunk_delay: Duration::ZERO,
    });

    let store = ConfigStore::with_defaults(tmp.path().join("settings.json"));
    let models_dir = tmp.path().join("models");
    fs::create_dir_all(&models_dir).expect("create models dir");
    fs::write(models_dir.join("birefnet-lite.onnx.part"), &payload[..1024])
        .expect("seed partial file");

    let emitter = Arc::new(RecordingEmitter::default());
    let manifest = test_manifest(server.url("birefnet-lite.onnx"), &payload, digest);

    let manager = ModelManager::with_dependencies(
        store,
        models_dir.clone(),
        Some(manifest),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        emitter,
    );

    let installed = manager
        .download_model("birefnet-lite")
        .await
        .expect("fallback 200 download succeeds");

    assert_eq!(fs::read(&installed).expect("read file"), payload);
}

#[tokio::test]
async fn download_model_deletes_part_immediately_on_sha256_mismatch() {
    let tmp = TempDirGuard::new("sha-mismatch");
    let payload = b"corrupted model payload bytes".to_vec();
    let wrong_digest = "a".repeat(64);

    let server = MockHttpServer::start(MockServerConfig {
        payload: payload.clone(),
        support_range: true,
        chunk_size: 1024,
        chunk_delay: Duration::ZERO,
    });

    let store = ConfigStore::with_defaults(tmp.path().join("settings.json"));
    let models_dir = tmp.path().join("models");
    let emitter = Arc::new(RecordingEmitter::default());
    let manifest = test_manifest(server.url("birefnet-lite.onnx"), &payload, wrong_digest);

    let manager = ModelManager::with_dependencies(
        store,
        models_dir.clone(),
        Some(manifest),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        emitter.clone(),
    );

    let err = manager
        .download_model("birefnet-lite")
        .await
        .expect_err("mismatch must fail");

    assert_eq!(err, AppError::ErrModelChecksum("birefnet-lite".to_string()));
    assert!(!models_dir.join("birefnet-lite.onnx.part").exists());
    assert!(!models_dir.join("birefnet-lite.onnx").exists());

    let last = emitter.snapshot().pop().expect("terminal event");
    assert_eq!(last.status, ModelDownloadStatus::Failed);
    assert_eq!(last.error_code.as_deref(), Some("ErrModelChecksum"));
}

#[tokio::test]
async fn download_model_enforces_1_2x_disk_space_guard() {
    let tmp = TempDirGuard::new("disk-guard");
    let payload: Vec<u8> = vec![42u8; 2 * 1024 * 1024];
    let digest = sha256_bytes(&payload);
    let required = required_disk_bytes(payload.len() as u64);

    let server = MockHttpServer::start(MockServerConfig {
        payload: payload.clone(),
        support_range: true,
        chunk_size: 64 * 1024,
        chunk_delay: Duration::ZERO,
    });

    let store = ConfigStore::with_defaults(tmp.path().join("settings.json"));
    let models_dir = tmp.path().join("models");
    let emitter = Arc::new(RecordingEmitter::default());
    let manifest = test_manifest(server.url("birefnet-lite.onnx"), &payload, digest);

    let manager = ModelManager::with_dependencies(
        store,
        models_dir,
        Some(manifest),
        Arc::new(MockDiskChecker {
            available: required - 1,
        }),
        emitter.clone(),
    );

    let err = manager
        .download_model("birefnet-lite")
        .await
        .expect_err("insufficient disk space must fail before HTTP");

    assert!(matches!(err, AppError::ErrDiskSpace { needed_mb } if needed_mb >= 3));
    assert_eq!(server.requests(), 0);
    let last = emitter.snapshot().pop().expect("terminal event");
    assert_eq!(last.status, ModelDownloadStatus::Failed);
    assert_eq!(last.error_code.as_deref(), Some("ErrDiskSpace"));
}

#[tokio::test]
async fn cancel_model_download_aborts_active_stream_and_preserves_part_for_resume() {
    let tmp = TempDirGuard::new("cancel-resume");
    let payload: Vec<u8> = (0..(64 * 1024)).map(|i| (i % 199) as u8).collect();
    let digest = sha256_bytes(&payload);

    let slow_server = MockHttpServer::start(MockServerConfig {
        payload: payload.clone(),
        support_range: true,
        chunk_size: 4 * 1024,
        chunk_delay: Duration::from_millis(40),
    });

    let store = ConfigStore::with_defaults(tmp.path().join("settings.json"));
    let models_dir = tmp.path().join("models");
    let emitter = Arc::new(RecordingEmitter::default());
    let manifest = test_manifest(
        slow_server.url("birefnet-lite.onnx"),
        &payload,
        digest.clone(),
    );

    let manager = ModelManager::with_dependencies(
        store.clone(),
        models_dir.clone(),
        Some(manifest),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        emitter.clone(),
    );

    let manager_clone = manager.clone();
    let dl_task = tokio::spawn(async move { manager_clone.download_model("birefnet-lite").await });

    // Wait briefly for the first chunks to arrive, then cancel.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        manager
            .cancel_model_download("birefnet-lite")
            .expect("cancel call")
    );

    let result = dl_task.await.expect("join download task");
    assert_eq!(result, Err(AppError::ErrCancelled));
    assert!(!models_dir.join("birefnet-lite.onnx").exists());

    let part_path = models_dir.join("birefnet-lite.onnx.part");
    assert!(part_path.exists());
    let partial_len = fs::metadata(&part_path).expect("part meta").len();
    assert!(partial_len > 0 && partial_len < payload.len() as u64);

    // Subsequent cancel returns false when no download is active.
    assert!(
        !manager
            .cancel_model_download("birefnet-lite")
            .expect("idle cancel")
    );

    // Resume against a fast server using the preserved `.part` file.
    let fast_server = MockHttpServer::start(MockServerConfig {
        payload: payload.clone(),
        support_range: true,
        chunk_size: 16 * 1024,
        chunk_delay: Duration::ZERO,
    });
    let resume_manager = ModelManager::with_dependencies(
        store,
        models_dir.clone(),
        Some(test_manifest(
            fast_server.url("birefnet-lite.onnx"),
            &payload,
            digest,
        )),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        emitter,
    );

    let resumed = resume_manager
        .download_model("birefnet-lite")
        .await
        .expect("resume after cancel succeeds");
    assert_eq!(fs::read(&resumed).expect("read final"), payload);
    assert_eq!(
        fast_server.recorded_ranges(),
        vec![Some(format!("bytes={partial_len}-"))]
    );
}

#[tokio::test]
async fn delete_model_blocks_while_leased_and_succeeds_after_lease_drop() {
    let tmp = TempDirGuard::new("lease-delete");
    let payload = b"valid onnx bytes for lease test".to_vec();
    let digest = sha256_bytes(&payload);

    let store = ConfigStore::with_defaults(tmp.path().join("settings.json"));
    let models_dir = tmp.path().join("models");
    fs::create_dir_all(&models_dir).expect("create models dir");
    let model_file = models_dir.join("birefnet-lite.onnx");
    fs::write(&model_file, &payload).expect("write installed model");

    let manager = ModelManager::with_dependencies(
        store,
        models_dir,
        Some(test_manifest(
            "https://huggingface.co/example/model.onnx".to_string(),
            &payload,
            digest,
        )),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        Arc::new(RecordingEmitter::default()),
    );

    let lease = manager
        .acquire_model_lease("birefnet-lite")
        .expect("acquire lease");
    assert_eq!(lease.model_id(), "birefnet-lite");

    let err = manager
        .delete_model("birefnet-lite")
        .expect_err("delete must be blocked while leased");
    assert!(matches!(err, AppError::ErrValidation(_)));
    assert!(model_file.exists());

    drop(lease);

    manager
        .delete_model("birefnet-lite")
        .expect("delete succeeds once lease drops");
    assert!(!model_file.exists());

    let models = manager.list_models().expect("list models");
    let birefnet = models
        .iter()
        .find(|m| m.id == "birefnet-lite")
        .expect("find birefnet");
    assert_eq!(birefnet.status, ModelInstallStatus::NotInstalled);
    assert_eq!(birefnet.bytes_on_disk, 0);
}

#[test]
fn set_default_model_and_canonical_storage_dir_persist_via_config_store() {
    let tmp = TempDirGuard::new("defaults-and-storage");
    let settings_path = tmp.path().join("settings.json");
    let store = ConfigStore::with_defaults(settings_path.clone());
    let default_models_dir = tmp.path().join("default_models");
    let custom_models_dir = tmp.path().join("custom_models");
    fs::create_dir_all(&custom_models_dir).expect("create custom dir");

    let payload = b"canonical path check".to_vec();
    let digest = sha256_bytes(&payload);
    let manifest = test_manifest(
        "https://huggingface.co/example/model.onnx".to_string(),
        &payload,
        digest,
    );

    let manager = ModelManager::with_dependencies(
        store.clone(),
        default_models_dir.clone(),
        Some(manifest),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        Arc::new(RecordingEmitter::default()),
    );

    // Unset `model_storage_dir` resolves to fallback `$APPDATA/models/`.
    assert_eq!(
        manager.resolve_storage_dir().expect("fallback dir"),
        default_models_dir
    );

    // Updating canonical `model_storage_dir` in `ConfigStore` redirects model lookups.
    store
        .update(PartialAppSettings {
            model_storage_dir: Some(Some(custom_models_dir.to_string_lossy().into_owned())),
            ..Default::default()
        })
        .expect("update model_storage_dir");
    assert_eq!(
        manager.resolve_storage_dir().expect("custom dir"),
        custom_models_dir
    );

    let installed_in_custom = custom_models_dir.join("isnet-general.onnx");
    fs::write(&installed_in_custom, &payload).expect("write model in custom dir");
    assert_eq!(
        manager
            .resolve_installed_model_path("isnet-general")
            .expect("resolve installed model"),
        installed_in_custom
    );
    assert!(matches!(
        manager.resolve_installed_model_path("birefnet-lite"),
        Err(AppError::ErrModelMissing(_))
    ));

    // Rejects mismatched feature slot.
    assert!(matches!(
        manager.set_default_model("upscale", "isnet-general"),
        Err(AppError::ErrValidation(_))
    ));

    // Persists active default override cleanly.
    manager
        .set_default_model("remove_bg", "isnet-general")
        .expect("set default model");

    let models = manager.list_models().expect("list models");
    let isnet = models
        .iter()
        .find(|m| m.id == "isnet-general")
        .expect("find isnet");
    let birefnet = models
        .iter()
        .find(|m| m.id == "birefnet-lite")
        .expect("find birefnet");
    assert!(isnet.is_active_default);
    assert!(!birefnet.is_active_default);

    let reloaded = ConfigStore::load_or_default(settings_path).expect("reload config");
    assert_eq!(
        reloaded
            .get()
            .expect("get settings")
            .default_models
            .get("remove_bg")
            .map(String::as_str),
        Some("isnet-general")
    );
}

#[test]
fn system_disk_space_checker_reports_positive_bytes_on_temp_dir() {
    let tmp = TempDirGuard::new("sys-disk");
    let nested = tmp.path().join("nonexistent_subdir/deep");
    let checker = SystemDiskSpaceChecker;
    let available = checker
        .available_bytes(&nested)
        .expect("system disk check should walk to existing ancestor");
    assert!(available > 0);
}
