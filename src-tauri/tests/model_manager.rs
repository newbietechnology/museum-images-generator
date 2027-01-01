use museum_image_generator_lib::model::catalog::{
    ModelCompanionFile, ModelDownloadProgressEvent, ModelDownloadStatus, ModelFeature, ModelFormat,
    ModelInstallStatus, ModelManifest, ModelManifestEntry, ModelManifestSource,
    ModelManifestUpdatedEvent,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::settings::{PartialAppSettings, ThemeMode};
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    DiskSpaceChecker, ModelDownloadEmitter, SystemDiskSpaceChecker, compute_file_sha256,
    required_disk_bytes,
};
use museum_image_generator_lib::services::model_manager::import::{
    IMPORTED_MODELS_FILENAME, LOCAL_IMPORT_LICENSE,
};
use museum_image_generator_lib::services::model_manager::manifest::{
    ALLOWED_LICENSES, MANIFEST_CACHE_FILENAME, MAX_REMOTE_MANIFEST_BYTES, PUBLIC_MANIFEST_URL,
    load_effective_manifest, load_embedded_manifest, parse_and_validate_manifest,
    write_manifest_cache,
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
    manifest_events: Mutex<Vec<ModelManifestUpdatedEvent>>,
}

impl RecordingEmitter {
    fn snapshot(&self) -> Vec<ModelDownloadProgressEvent> {
        self.events.lock().expect("lock emitter").clone()
    }

    fn manifest_snapshot(&self) -> Vec<ModelManifestUpdatedEvent> {
        self.manifest_events
            .lock()
            .expect("lock manifest emitter")
            .clone()
    }
}

impl ModelDownloadEmitter for RecordingEmitter {
    fn emit_progress(&self, event: ModelDownloadProgressEvent) {
        self.events.lock().expect("lock emitter").push(event);
    }

    fn emit_manifest_updated(&self, event: ModelManifestUpdatedEvent) {
        self.manifest_events
            .lock()
            .expect("lock manifest emitter")
            .push(event);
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
                companions: Vec::new(),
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
                companions: Vec::new(),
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

fn sample_valid_onnx_bytes() -> Vec<u8> {
    // Valid ONNX ModelProto prefix: field 1 (ir_version=9) + field 2 (producer_name="test").
    let mut bytes = vec![0x08, 0x09, 0x12, 0x04];
    bytes.extend_from_slice(b"test");
    bytes.extend_from_slice(&[0x3a, 0x04, 0x0a, 0x02, 0x67, 0x31]);
    bytes
}

fn sample_valid_gguf_bytes() -> Vec<u8> {
    // Valid GGUF v3 header: magic "GGUF", version=3u32 LE, tensor_count=0u64, metadata_kv=0u64.
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(b"GGUF");
    bytes.extend_from_slice(&3u32.to_le_bytes());
    bytes.extend_from_slice(&0u64.to_le_bytes());
    bytes.extend_from_slice(&0u64.to_le_bytes());
    bytes.extend_from_slice(b"museum-local-vlm-weights");
    bytes
}

#[tokio::test]
async fn import_local_onnx_and_gguf_models_registers_lists_defaults_and_deletes() {
    let tmp = TempDirGuard::new("local-import");
    let settings_path = tmp.path().join("config/settings.json");
    let models_dir = tmp.path().join("models");
    let imports_src_dir = tmp.path().join("external");
    fs::create_dir_all(&imports_src_dir).expect("create external dir");

    let onnx_bytes = sample_valid_onnx_bytes();
    let gguf_bytes = sample_valid_gguf_bytes();
    let onnx_src = imports_src_dir.join("Custom BiRefNet v2.onnx");
    let gguf_src = imports_src_dir.join("Custom SmolVLM.gguf");
    fs::write(&onnx_src, &onnx_bytes).expect("write onnx fixture");
    fs::write(&gguf_src, &gguf_bytes).expect("write gguf fixture");

    let store = ConfigStore::load_or_default(settings_path.clone()).expect("init store");
    let manifest_payload = b"curated-placeholder".to_vec();
    let manifest = test_manifest(
        "https://huggingface.co/example/model.onnx".to_string(),
        &manifest_payload,
        sha256_bytes(&manifest_payload),
    );
    let manager = ModelManager::with_dependencies(
        store,
        models_dir.clone(),
        Some(manifest),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        Arc::new(RecordingEmitter::default()),
    );

    let imported_onnx = manager
        .import_model("remove_bg", &onnx_src.to_string_lossy())
        .expect("import local onnx");
    assert_eq!(imported_onnx.feature, ModelFeature::RemoveBg);
    assert_eq!(imported_onnx.format, ModelFormat::Onnx);
    assert_eq!(imported_onnx.license, LOCAL_IMPORT_LICENSE);
    assert_eq!(imported_onnx.status, ModelInstallStatus::Installed);
    assert_eq!(imported_onnx.sha256, sha256_bytes(&onnx_bytes));
    assert_eq!(imported_onnx.size_bytes, onnx_bytes.len() as u64);
    assert_eq!(imported_onnx.bytes_on_disk, onnx_bytes.len() as u64);
    assert!(imported_onnx.id.starts_with("local-custom-birefnet-v2-"));
    assert!(
        PathBuf::from(
            imported_onnx
                .installed_path
                .as_deref()
                .expect("installed path")
        )
        .is_file()
    );

    let imported_gguf = manager
        .import_model("yt_context_vlm", &gguf_src.to_string_lossy())
        .expect("import local gguf");
    assert_eq!(imported_gguf.feature, ModelFeature::YtContextVlm);
    assert_eq!(imported_gguf.format, ModelFormat::Gguf);
    assert_eq!(imported_gguf.sha256, sha256_bytes(&gguf_bytes));

    // Both imported models appear in list_models and resolve via canonical storage path.
    let models = manager.list_models().expect("list models");
    assert!(models.iter().any(|m| m.id == imported_onnx.id));
    assert!(models.iter().any(|m| m.id == imported_gguf.id));

    let resolved_onnx = manager
        .resolve_installed_model_path(&imported_onnx.id)
        .expect("resolve imported onnx");
    assert_eq!(resolved_onnx.parent(), Some(models_dir.as_path()));

    // Local imports cannot be downloaded from remote URLs.
    assert!(matches!(
        manager.download_model(&imported_onnx.id).await,
        Err(AppError::ErrValidation(_))
    ));

    // Imported model can be assigned as active default for its feature slot.
    manager
        .set_default_model("remove_bg", &imported_onnx.id)
        .expect("set imported model as default");
    let listed_after_default = manager.list_models().expect("list after default");
    let active = listed_after_default
        .iter()
        .find(|m| m.id == imported_onnx.id)
        .expect("find imported onnx");
    assert!(active.is_active_default);

    // Deleting imported model removes weight, registry entry, and clears stale default override.
    manager
        .delete_model(&imported_onnx.id)
        .expect("delete imported onnx");
    assert!(!resolved_onnx.exists());
    assert!(matches!(
        manager.resolve_installed_model_path(&imported_onnx.id),
        Err(AppError::ErrModelMissing(_))
    ));

    let reloaded = ConfigStore::load_or_default(settings_path).expect("reload settings");
    assert!(
        !reloaded
            .get()
            .expect("get settings")
            .default_models
            .contains_key("remove_bg")
    );
}

#[test]
fn import_model_rejects_invalid_extensions_headers_features_and_low_disk() {
    let tmp = TempDirGuard::new("local-import-err");
    let settings_path = tmp.path().join("config/settings.json");
    let models_dir = tmp.path().join("models");
    let ext_dir = tmp.path().join("external");
    fs::create_dir_all(&ext_dir).expect("create external dir");

    let store = ConfigStore::load_or_default(settings_path).expect("init store");
    let manifest_payload = b"curated".to_vec();
    let manifest = test_manifest(
        "https://huggingface.co/example/model.onnx".to_string(),
        &manifest_payload,
        sha256_bytes(&manifest_payload),
    );
    let manager = ModelManager::with_dependencies(
        store.clone(),
        models_dir.clone(),
        Some(manifest.clone()),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        Arc::new(RecordingEmitter::default()),
    );

    // Unsupported extension.
    let txt_path = ext_dir.join("model.txt");
    fs::write(&txt_path, sample_valid_onnx_bytes()).expect("write txt");
    assert!(matches!(
        manager.import_model("remove_bg", &txt_path.to_string_lossy()),
        Err(AppError::ErrValidation(_))
    ));

    // Empty .onnx file.
    let empty_onnx = ext_dir.join("empty.onnx");
    fs::write(&empty_onnx, b"").expect("write empty");
    assert!(matches!(
        manager.import_model("remove_bg", &empty_onnx.to_string_lossy()),
        Err(AppError::ErrValidation(_))
    ));

    // Corrupt .onnx header (HTML / plain JSON).
    let fake_onnx = ext_dir.join("fake.onnx");
    fs::write(&fake_onnx, b"<html>not an onnx model</html>").expect("write fake onnx");
    assert!(matches!(
        manager.import_model("remove_bg", &fake_onnx.to_string_lossy()),
        Err(AppError::ErrValidation(_))
    ));

    // Corrupt .gguf header (wrong magic + unsupported version).
    let bad_gguf = ext_dir.join("bad.gguf");
    fs::write(&bad_gguf, b"NOT_GGUF_HEADER_AT_ALL_012345").expect("write bad gguf");
    assert!(matches!(
        manager.import_model("yt_context_vlm", &bad_gguf.to_string_lossy()),
        Err(AppError::ErrValidation(_))
    ));

    let bad_ver_gguf = ext_dir.join("bad_ver.gguf");
    let mut bad_ver_bytes = b"GGUF".to_vec();
    bad_ver_bytes.extend_from_slice(&99u32.to_le_bytes());
    bad_ver_bytes.extend_from_slice(&[0u8; 16]);
    fs::write(&bad_ver_gguf, &bad_ver_bytes).expect("write bad version gguf");
    assert!(matches!(
        manager.import_model("yt_context_vlm", &bad_ver_gguf.to_string_lossy()),
        Err(AppError::ErrValidation(_))
    ));

    // Mismatched feature/format (.gguf for remove_bg, .onnx for yt_context_vlm).
    let valid_onnx = ext_dir.join("valid.onnx");
    let valid_gguf = ext_dir.join("valid.gguf");
    fs::write(&valid_onnx, sample_valid_onnx_bytes()).expect("write valid onnx");
    fs::write(&valid_gguf, sample_valid_gguf_bytes()).expect("write valid gguf");
    assert!(matches!(
        manager.import_model("remove_bg", &valid_gguf.to_string_lossy()),
        Err(AppError::ErrValidation(_))
    ));
    assert!(matches!(
        manager.import_model("yt_context_vlm", &valid_onnx.to_string_lossy()),
        Err(AppError::ErrValidation(_))
    ));

    // Insufficient disk space guard (< 1.2x file size).
    let tight_manager = ModelManager::with_dependencies(
        store,
        models_dir,
        Some(manifest),
        Arc::new(MockDiskChecker { available: 8 }),
        Arc::new(RecordingEmitter::default()),
    );
    assert!(matches!(
        tight_manager.import_model("remove_bg", &valid_onnx.to_string_lossy()),
        Err(AppError::ErrDiskSpace { needed_mb: 1 })
    ));
}

#[test]
fn migrate_storage_dir_copies_verifies_curated_and_imported_models_and_preserves_cache() {
    let tmp = TempDirGuard::new("migrate-ok");
    let settings_path = tmp.path().join("config/settings.json");
    let default_dir = tmp.path().join("appdata_models");
    let custom_dir = tmp.path().join("drive_d_models");
    let ext_dir = tmp.path().join("external");
    fs::create_dir_all(&default_dir).expect("create default dir");
    fs::create_dir_all(&ext_dir).expect("create external dir");

    let curated_bytes = b"verified-curated-model-weights-data".to_vec();
    let manifest = test_manifest(
        "https://huggingface.co/example/model.onnx".to_string(),
        &curated_bytes,
        sha256_bytes(&curated_bytes),
    );
    fs::write(default_dir.join("birefnet-lite.onnx"), &curated_bytes).expect("write curated");
    fs::write(default_dir.join(MANIFEST_CACHE_FILENAME), b"{}").expect("write cache marker");
    fs::write(default_dir.join("unrelated_user_note.txt"), b"keep me").expect("write user note");

    let store = ConfigStore::load_or_default(settings_path.clone()).expect("init store");
    let manager = ModelManager::with_dependencies(
        store,
        default_dir.clone(),
        Some(manifest),
        Arc::new(MockDiskChecker {
            available: 500 * 1024 * 1024,
        }),
        Arc::new(RecordingEmitter::default()),
    );

    let local_src = ext_dir.join("custom_upscaler.onnx");
    fs::write(&local_src, sample_valid_onnx_bytes()).expect("write local onnx");
    let imported = manager
        .import_model("upscale", &local_src.to_string_lossy())
        .expect("import local model");

    // Migrate to custom folder alongside another setting change in one atomic patch.
    let updated = manager
        .update_settings_with_migration(PartialAppSettings {
            theme: Some(ThemeMode::Dark),
            model_storage_dir: Some(Some(custom_dir.to_string_lossy().into_owned())),
            ..Default::default()
        })
        .expect("migrate to custom dir");

    assert_eq!(updated.theme, ThemeMode::Dark);
    assert_eq!(
        updated.model_storage_dir.as_deref(),
        Some(custom_dir.to_string_lossy().as_ref())
    );

    // Curated + imported models moved and verified in custom_dir.
    let migrated_curated = custom_dir.join("birefnet-lite.onnx");
    let migrated_imported = custom_dir.join(format!("{}.onnx", imported.id));
    assert!(migrated_curated.is_file());
    assert!(migrated_imported.is_file());
    assert!(custom_dir.join(IMPORTED_MODELS_FILENAME).is_file());
    assert_eq!(
        compute_file_sha256(&migrated_curated).expect("hash migrated curated"),
        sha256_bytes(&curated_bytes)
    );

    // Old copies cleaned up, while manifest_cache.json & unrelated files stayed untouched.
    assert!(!default_dir.join("birefnet-lite.onnx").exists());
    assert!(!default_dir.join(format!("{}.onnx", imported.id)).exists());
    assert!(!default_dir.join(IMPORTED_MODELS_FILENAME).exists());
    assert!(default_dir.join(MANIFEST_CACHE_FILENAME).is_file());
    assert!(default_dir.join("unrelated_user_note.txt").is_file());

    // Lookups resolve to the new canonical storage folder.
    assert_eq!(
        manager
            .resolve_installed_model_path("birefnet-lite")
            .expect("resolve curated"),
        migrated_curated
    );
    assert_eq!(
        manager
            .resolve_installed_model_path(&imported.id)
            .expect("resolve imported"),
        migrated_imported
    );

    // Resetting `model_storage_dir` back to `None` migrates models back to `$APPDATA/models/`.
    let reset = manager
        .migrate_storage_dir(None)
        .expect("migrate back to default");
    assert_eq!(reset.model_storage_dir, None);
    assert!(default_dir.join("birefnet-lite.onnx").is_file());
    assert!(default_dir.join(format!("{}.onnx", imported.id)).is_file());
    assert!(!migrated_curated.exists());

    // Persisted settings.json reflects the reset.
    let reloaded = ConfigStore::load_or_default(settings_path).expect("reload settings");
    assert_eq!(reloaded.get().expect("get").model_storage_dir, None);
}

#[test]
fn migrate_storage_dir_guards_overlap_low_disk_active_lease_and_reindexes_destination() {
    let tmp = TempDirGuard::new("migrate-guards");
    let settings_path = tmp.path().join("config/settings.json");
    let default_dir = tmp.path().join("models");
    let target_dir = tmp.path().join("target_models");
    fs::create_dir_all(&default_dir).expect("create default dir");
    fs::create_dir_all(&target_dir).expect("create target dir");

    let curated_bytes = vec![42u8; 4096];
    let manifest = test_manifest(
        "https://huggingface.co/example/model.onnx".to_string(),
        &curated_bytes,
        sha256_bytes(&curated_bytes),
    );
    fs::write(default_dir.join("birefnet-lite.onnx"), &curated_bytes).expect("write curated");

    let store = ConfigStore::load_or_default(settings_path).expect("init store");
    let manager = ModelManager::with_dependencies(
        store.clone(),
        default_dir.clone(),
        Some(manifest.clone()),
        Arc::new(MockDiskChecker {
            available: 500 * 1024 * 1024,
        }),
        Arc::new(RecordingEmitter::default()),
    );

    // Rejects nested target folder inside current storage folder.
    let nested = default_dir.join("nested_child");
    assert!(matches!(
        manager.migrate_storage_dir(Some(nested.to_string_lossy().into_owned())),
        Err(AppError::ErrValidation(_))
    ));

    // Rejects target path that is an existing file.
    let file_target = tmp.path().join("not_a_dir.bin");
    fs::write(&file_target, b"file").expect("write file");
    assert!(matches!(
        manager.migrate_storage_dir(Some(file_target.to_string_lossy().into_owned())),
        Err(AppError::ErrValidation(_))
    ));

    // Rejects migration while an active ModelLease is held.
    let lease = manager
        .acquire_model_lease("birefnet-lite")
        .expect("acquire lease");
    assert!(matches!(
        manager.migrate_storage_dir(Some(target_dir.to_string_lossy().into_owned())),
        Err(AppError::ErrValidation(_))
    ));
    drop(lease);

    // Rejects migration when target drive has insufficient disk space (< 1.2x).
    let low_disk_manager = ModelManager::with_dependencies(
        store.clone(),
        default_dir.clone(),
        Some(manifest.clone()),
        Arc::new(MockDiskChecker { available: 1024 }),
        Arc::new(RecordingEmitter::default()),
    );
    assert!(matches!(
        low_disk_manager.migrate_storage_dir(Some(target_dir.to_string_lossy().into_owned())),
        Err(AppError::ErrDiskSpace { needed_mb: 1 })
    ));
    // Source file and settings remain completely untouched after disk-space rejection.
    assert!(default_dir.join("birefnet-lite.onnx").is_file());
    assert_eq!(store.get().expect("settings").model_storage_dir, None);

    // If destination already has the identical verified file, migration re-indexes cleanly
    // with zero extra copy bytes required.
    fs::write(target_dir.join("birefnet-lite.onnx"), &curated_bytes).expect("pre-populate dest");
    let reindexed = low_disk_manager
        .migrate_storage_dir(Some(target_dir.to_string_lossy().into_owned()))
        .expect("reindex identical file in target");
    assert_eq!(
        reindexed.model_storage_dir.as_deref(),
        Some(target_dir.to_string_lossy().as_ref())
    );
    assert!(target_dir.join("birefnet-lite.onnx").is_file());
    assert!(!default_dir.join("birefnet-lite.onnx").exists());
}

type RecordedHeaders = Vec<Vec<(String, String)>>;

struct MockManifestServer {
    base_url: String,
    received_headers: Arc<Mutex<RecordedHeaders>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockManifestServer {
    fn start(status_line: &'static str, body: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind manifest mock listener");
        listener
            .set_nonblocking(true)
            .expect("set nonblocking manifest listener");
        let addr = listener.local_addr().expect("manifest listener addr");

        let received_headers = Arc::new(Mutex::new(Vec::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let headers_clone = Arc::clone(&received_headers);
        let shutdown_clone = Arc::clone(&shutdown);

        let handle = thread::spawn(move || {
            while !shutdown_clone.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

                        let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
                        let mut line = String::new();
                        let mut first = true;
                        let mut req_headers = Vec::new();

                        while let Ok(read) = reader.read_line(&mut line) {
                            if read == 0 || line == "\r\n" || line == "\n" {
                                break;
                            }
                            if !first && let Some((k, v)) = line.trim().split_once(':') {
                                req_headers
                                    .push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                            }
                            first = false;
                            line.clear();
                        }

                        headers_clone
                            .lock()
                            .expect("lock manifest headers")
                            .push(req_headers);

                        let response_head = format!(
                            "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        if stream.write_all(response_head.as_bytes()).is_ok() {
                            let _ = stream.write_all(&body);
                            let _ = stream.flush();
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
            received_headers,
            shutdown,
            handle: Some(handle),
        }
    }

    fn url(&self) -> String {
        format!("{}/src-tauri/resources/model_manifest.json", self.base_url)
    }

    fn recorded_headers(&self) -> RecordedHeaders {
        self.received_headers
            .lock()
            .expect("lock manifest headers")
            .clone()
    }
}

impl Drop for MockManifestServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn build_manifest_with_version(version: u32, extra_model_id: Option<&str>) -> ModelManifest {
    let mut manifest = load_embedded_manifest().expect("load embedded manifest");
    manifest.manifest_version = version;
    manifest.updated_at = "2026-12-26T00:00:00Z".to_string();
    if let Some(id) = extra_model_id {
        manifest.models.push(ModelManifestEntry {
            id: id.to_string(),
            name: format!("Remote Synced Model {id}"),
            feature: ModelFeature::EraseObject,
            version: "2.0.0".to_string(),
            format: ModelFormat::Onnx,
            url: format!("https://huggingface.co/example/{id}.onnx"),
            sha256: "b".repeat(64),
            size_bytes: 31_457_280,
            license: "MIT".to_string(),
            default: true,
            min_ram_mb: 4096,
            companions: Vec::new(),
        });
    }
    manifest
}

#[tokio::test]
async fn remote_manifest_sync_promotes_newer_version_atomically_and_emits_event() {
    let tmp = TempDirGuard::new("remote-sync-promote");
    let settings_path = tmp.path().join("config/settings.json");
    let default_dir = tmp.path().join("models");
    let embedded = load_embedded_manifest().expect("embedded manifest");

    let remote_manifest =
        build_manifest_with_version(embedded.manifest_version + 1, Some("migan-inpaint"));
    let expected_count = remote_manifest.models.len();
    let payload = serde_json::to_vec(&remote_manifest).expect("serialize remote manifest");
    let server = MockManifestServer::start("HTTP/1.1 200 OK", payload);

    let store = ConfigStore::load_or_default(settings_path).expect("init store");
    let emitter = Arc::new(RecordingEmitter::default());
    let manager = ModelManager::with_dependencies(
        store,
        default_dir.clone(),
        None,
        Arc::new(MockDiskChecker {
            available: 500 * 1024 * 1024,
        }),
        emitter.clone(),
    );

    let result = manager
        .sync_remote_manifest_from(&server.url())
        .await
        .expect("remote sync should succeed");

    assert!(result.updated);
    assert_eq!(result.resolved.source, ModelManifestSource::Remote);
    assert_eq!(
        result.resolved.manifest.manifest_version,
        embedded.manifest_version + 1
    );
    assert_eq!(result.resolved.manifest.models.len(), expected_count);

    // Public sync must never send any Authorization header.
    let requests = server.recorded_headers();
    assert_eq!(requests.len(), 1);
    assert!(
        !requests[0]
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("authorization")),
        "remote manifest sync must remain unauthenticated"
    );

    // Cache file written atomically with zero leftover temp files.
    let cache_path = default_dir.join(MANIFEST_CACHE_FILENAME);
    assert!(cache_path.is_file());
    let leftover_tmp = fs::read_dir(&default_dir)
        .expect("read models dir")
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"));
    assert!(!leftover_tmp, "no leftover .tmp files after atomic write");

    // Emitted `model://manifest-updated` event matches the promoted manifest.
    let manifest_events = emitter.manifest_snapshot();
    assert_eq!(manifest_events.len(), 1);
    assert_eq!(
        manifest_events[0],
        ModelManifestUpdatedEvent {
            manifest_version: embedded.manifest_version + 1,
            updated_at: "2026-12-26T00:00:00Z".to_string(),
            source: ModelManifestSource::Remote,
            model_count: expected_count,
        }
    );

    // Subsequent offline loads & list_models() immediately see the promoted cache.
    let reloaded = manager.load_manifest().expect("reload manifest");
    assert_eq!(reloaded.source, ModelManifestSource::Cache);
    assert_eq!(
        reloaded.manifest.manifest_version,
        embedded.manifest_version + 1
    );

    let listed = manager.list_models().expect("list models");
    assert!(
        listed.iter().any(|model| model.id == "migan-inpaint"),
        "newly synced model should appear in list_models"
    );
}

#[tokio::test]
async fn remote_manifest_sync_skips_equal_or_older_version_without_overwriting_cache() {
    let tmp = TempDirGuard::new("remote-sync-no-downgrade");
    let settings_path = tmp.path().join("config/settings.json");
    let default_dir = tmp.path().join("models");
    let embedded = load_embedded_manifest().expect("embedded manifest");

    let cached_v3 =
        build_manifest_with_version(embedded.manifest_version + 2, Some("cached-latest-model"));
    write_manifest_cache(&default_dir, &cached_v3).expect("seed v3 cache");

    let store = ConfigStore::load_or_default(settings_path).expect("init store");
    let emitter = Arc::new(RecordingEmitter::default());
    let manager = ModelManager::with_dependencies(
        store,
        default_dir.clone(),
        None,
        Arc::new(MockDiskChecker {
            available: 500 * 1024 * 1024,
        }),
        emitter.clone(),
    );

    // Equal version does not overwrite cache or emit an update event.
    let equal_manifest =
        build_manifest_with_version(embedded.manifest_version + 2, Some("different-equal"));
    let equal_server = MockManifestServer::start(
        "HTTP/1.1 200 OK",
        serde_json::to_vec(&equal_manifest).expect("serialize equal"),
    );
    let equal_res = manager
        .sync_remote_manifest_from(&equal_server.url())
        .await
        .expect("equal sync succeeds as no-op");
    assert!(!equal_res.updated);
    assert_eq!(equal_res.resolved.source, ModelManifestSource::Cache);
    assert_eq!(
        equal_res.resolved.manifest.manifest_version,
        embedded.manifest_version + 2
    );

    // Older version (downgrade attempt) is ignored and preserves existing cache.
    let older_manifest =
        build_manifest_with_version(embedded.manifest_version + 1, Some("stale-downgrade"));
    let older_server = MockManifestServer::start(
        "HTTP/1.1 200 OK",
        serde_json::to_vec(&older_manifest).expect("serialize older"),
    );
    let older_res = manager
        .sync_remote_manifest_from(&older_server.url())
        .await
        .expect("older sync succeeds as no-op");
    assert!(!older_res.updated);
    assert_eq!(older_res.resolved.source, ModelManifestSource::Cache);
    assert!(
        older_res
            .resolved
            .manifest
            .models
            .iter()
            .any(|m| m.id == "cached-latest-model")
    );
    assert!(emitter.manifest_snapshot().is_empty());
}

#[tokio::test]
async fn remote_manifest_sync_rejects_invalid_catalog_preserving_cache() {
    let tmp = TempDirGuard::new("remote-sync-validation");
    let settings_path = tmp.path().join("config/settings.json");
    let default_dir = tmp.path().join("models");
    let embedded = load_embedded_manifest().expect("embedded manifest");

    let seeded =
        build_manifest_with_version(embedded.manifest_version + 1, Some("trusted-cached-model"));
    write_manifest_cache(&default_dir, &seeded).expect("seed valid cache");

    let store = ConfigStore::load_or_default(settings_path).expect("init store");
    let emitter = Arc::new(RecordingEmitter::default());
    let manager = ModelManager::with_dependencies(
        store,
        default_dir.clone(),
        None,
        Arc::new(MockDiskChecker {
            available: 500 * 1024 * 1024,
        }),
        emitter.clone(),
    );

    let mut bad_license = build_manifest_with_version(embedded.manifest_version + 5, None);
    bad_license.models[0].license = "GPL-3.0".to_string();

    let mut banned_rmbg = build_manifest_with_version(embedded.manifest_version + 5, None);
    banned_rmbg.models[0].id = "rmbg-2-0".to_string();
    banned_rmbg.models[0].name = "RMBG-2.0".to_string();

    let mut bad_sha = build_manifest_with_version(embedded.manifest_version + 5, None);
    bad_sha.models[0].sha256 = "A".repeat(64);

    let mut bad_model_url = build_manifest_with_version(embedded.manifest_version + 5, None);
    bad_model_url.models[0].url = "http://example.com/untrusted.onnx".to_string();

    let invalid_payloads = vec![
        b"{not-valid-json".to_vec(),
        serde_json::to_vec(&bad_license).expect("serialize bad license"),
        serde_json::to_vec(&banned_rmbg).expect("serialize banned rmbg"),
        serde_json::to_vec(&bad_sha).expect("serialize bad sha"),
        serde_json::to_vec(&bad_model_url).expect("serialize bad url"),
    ];

    for payload in invalid_payloads {
        let server = MockManifestServer::start("HTTP/1.1 200 OK", payload);
        let err = manager
            .sync_remote_manifest_from(&server.url())
            .await
            .expect_err("invalid remote manifest must be rejected");
        assert!(
            matches!(err, AppError::ErrValidation(_)),
            "expected ErrValidation, got {err:?}"
        );
    }

    // Prior valid cache remained untouched and zero update events were emitted.
    let effective = load_effective_manifest(&default_dir).expect("reload intact cache");
    assert_eq!(effective.source, ModelManifestSource::Cache);
    assert_eq!(
        effective.manifest.manifest_version,
        embedded.manifest_version + 1
    );
    assert!(
        effective
            .manifest
            .models
            .iter()
            .any(|m| m.id == "trusted-cached-model")
    );
    assert!(emitter.manifest_snapshot().is_empty());
}

#[tokio::test]
async fn remote_manifest_sync_enforces_url_scheme_size_cap_and_maps_network_errors() {
    assert_eq!(
        PUBLIC_MANIFEST_URL,
        "https://raw.githubusercontent.com/newbietechnology/museum-images-generator/main/src-tauri/resources/model_manifest.json"
    );

    let tmp = TempDirGuard::new("remote-sync-network");
    let settings_path = tmp.path().join("config/settings.json");
    let default_dir = tmp.path().join("models");

    let store = ConfigStore::load_or_default(settings_path).expect("init store");
    let emitter = Arc::new(RecordingEmitter::default());
    let manager = ModelManager::with_dependencies(
        store,
        default_dir.clone(),
        None,
        Arc::new(MockDiskChecker {
            available: 500 * 1024 * 1024,
        }),
        emitter.clone(),
    );

    // Non-HTTPS public URL rejected before network I/O.
    assert!(matches!(
        manager
            .sync_remote_manifest_from("http://raw.githubusercontent.com/example/manifest.json")
            .await,
        Err(AppError::ErrValidation(_))
    ));

    // Oversized body (> MAX_REMOTE_MANIFEST_BYTES) rejected cleanly.
    let oversized_server =
        MockManifestServer::start("HTTP/1.1 200 OK", vec![b' '; MAX_REMOTE_MANIFEST_BYTES + 1]);
    assert!(matches!(
        manager
            .sync_remote_manifest_from(&oversized_server.url())
            .await,
        Err(AppError::ErrValidation(_))
    ));

    // Non-200 HTTP response maps to ErrNetworkOffline.
    let unavailable_server = MockManifestServer::start(
        "HTTP/1.1 503 Service Unavailable",
        b"upstream error".to_vec(),
    );
    assert_eq!(
        manager
            .sync_remote_manifest_from(&unavailable_server.url())
            .await,
        Err(AppError::ErrNetworkOffline)
    );

    // Closed loopback port (simulating offline/unreachable host) maps to ErrNetworkOffline.
    let unused_listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let closed_port = unused_listener.local_addr().expect("local addr").port();
    drop(unused_listener);
    let unreachable_url = format!("http://127.0.0.1:{closed_port}/model_manifest.json");
    assert_eq!(
        manager.sync_remote_manifest_from(&unreachable_url).await,
        Err(AppError::ErrNetworkOffline)
    );

    assert!(!default_dir.join(MANIFEST_CACHE_FILENAME).exists());
    assert!(emitter.manifest_snapshot().is_empty());
}

#[test]
fn ensure_canonical_storage_dir_persists_default_and_preserves_custom_path() {
    use museum_image_generator_lib::services::config_store::SETTINGS_FILENAME;

    let dir = TempDirGuard::new("canonical-storage");
    let settings_path = dir.path().join(SETTINGS_FILENAME);
    let default_dir = dir.path().join("appdata-models");
    let custom_dir = dir.path().join("custom-models");

    let store = ConfigStore::load_or_default(settings_path.clone()).expect("init store");
    let manager = ModelManager::with_dependencies(
        store.clone(),
        default_dir.clone(),
        None,
        Arc::new(MockDiskChecker {
            available: 1024 * 1024 * 1024,
        }),
        Arc::new(RecordingEmitter::default()),
    );

    // Unset `model_storage_dir` is persisted to `$APPDATA/models/` on startup sync.
    let resolved = manager
        .ensure_canonical_storage_dir()
        .expect("persist canonical default");
    assert_eq!(resolved, default_dir);

    let reloaded = ConfigStore::load_or_default(settings_path.clone())
        .expect("reload settings")
        .get()
        .expect("get reloaded");
    assert_eq!(
        reloaded.model_storage_dir.as_deref(),
        Some(default_dir.to_string_lossy().as_ref())
    );

    // Custom `model_storage_dir` is preserved intact.
    store
        .update(PartialAppSettings {
            model_storage_dir: Some(Some(custom_dir.to_string_lossy().into_owned())),
            ..Default::default()
        })
        .expect("set custom dir");
    let preserved = manager
        .ensure_canonical_storage_dir()
        .expect("preserve custom dir");
    assert_eq!(preserved, custom_dir);
}

#[tokio::test]
async fn companion_files_download_verify_gate_installed_status_and_delete_cleanly() {
    let dir = TempDirGuard::new("companions");
    let settings_path = dir.path().join("settings.json");
    let models_dir = dir.path().join("models");
    fs::create_dir_all(&models_dir).expect("models dir");

    let primary_bytes = b"FLUX2-KLEIN-GGUF-BYTES".to_vec();
    let llm_bytes = b"QWEN3-4B-GGUF-BYTES".to_vec();
    let vae_bytes = b"FLUX2-VAE-SAFETENSORS-BYTES".to_vec();

    let primary_tmp = dir.path().join("p.bin");
    let llm_tmp = dir.path().join("l.bin");
    let vae_tmp = dir.path().join("v.bin");
    fs::write(&primary_tmp, &primary_bytes).expect("write p");
    fs::write(&llm_tmp, &llm_bytes).expect("write l");
    fs::write(&vae_tmp, &vae_bytes).expect("write v");

    let primary_sha = compute_file_sha256(&primary_tmp).expect("sha p");
    let llm_sha = compute_file_sha256(&llm_tmp).expect("sha l");
    let vae_sha = compute_file_sha256(&vae_tmp).expect("sha v");

    let srv_primary = MockManifestServer::start("HTTP/1.1 200 OK", primary_bytes.clone());
    let srv_llm = MockManifestServer::start("HTTP/1.1 200 OK", llm_bytes.clone());
    let srv_vae = MockManifestServer::start("HTTP/1.1 200 OK", vae_bytes.clone());

    let manifest = ModelManifest {
        manifest_version: 99,
        updated_at: "2027-01-01T00:00:00Z".to_string(),
        models: vec![ModelManifestEntry {
            id: "flux2-klein-4b-q4km".to_string(),
            name: "FLUX.2-klein-4B (Q4_K_M)".to_string(),
            feature: ModelFeature::YtGenerative,
            version: "a09d5bb51ac4".to_string(),
            format: ModelFormat::Gguf,
            url: srv_primary.url(),
            sha256: primary_sha,
            size_bytes: primary_bytes.len() as u64,
            license: "Apache-2.0".to_string(),
            default: true,
            min_ram_mb: 8192,
            companions: vec![
                ModelCompanionFile {
                    filename: "Qwen3-4B-Q4_K_M.gguf".to_string(),
                    url: srv_llm.url(),
                    sha256: llm_sha,
                    size_bytes: llm_bytes.len() as u64,
                },
                ModelCompanionFile {
                    filename: "flux2-vae.safetensors".to_string(),
                    url: srv_vae.url(),
                    sha256: vae_sha,
                    size_bytes: vae_bytes.len() as u64,
                },
            ],
        }],
    };

    let store = ConfigStore::load_or_default(settings_path).expect("init store");
    let emitter = Arc::new(RecordingEmitter::default());
    let manager = ModelManager::with_dependencies(
        store,
        models_dir.clone(),
        Some(manifest),
        Arc::new(MockDiskChecker {
            available: 100 * 1024 * 1024,
        }),
        emitter.clone(),
    );

    // Primary file alone without companions must NOT report Installed.
    fs::write(models_dir.join("flux2-klein-4b-q4km.gguf"), &primary_bytes).expect("seed primary");
    let partial_list = manager.list_models().expect("list partial");
    assert_eq!(partial_list[0].status, ModelInstallStatus::NotInstalled);
    assert_eq!(
        partial_list[0].size_bytes,
        (primary_bytes.len() + llm_bytes.len() + vae_bytes.len()) as u64
    );
    assert!(
        manager
            .resolve_installed_model_path("flux2-klein-4b-q4km")
            .is_err()
    );

    // Downloading completes the missing companions and marks Installed.
    let installed_path = manager
        .download_model("flux2-klein-4b-q4km")
        .await
        .expect("download companions");
    assert_eq!(installed_path, models_dir.join("flux2-klein-4b-q4km.gguf"));
    assert!(models_dir.join("Qwen3-4B-Q4_K_M.gguf").is_file());
    assert!(models_dir.join("flux2-vae.safetensors").is_file());

    let ready_list = manager.list_models().expect("list ready");
    assert_eq!(ready_list[0].status, ModelInstallStatus::Installed);
    assert_eq!(
        ready_list[0].bytes_on_disk,
        (primary_bytes.len() + llm_bytes.len() + vae_bytes.len()) as u64
    );

    // Deleting removes primary and unshared companion files.
    manager
        .delete_model("flux2-klein-4b-q4km")
        .expect("delete model + companions");
    assert!(!models_dir.join("flux2-klein-4b-q4km.gguf").exists());
    assert!(!models_dir.join("Qwen3-4B-Q4_K_M.gguf").exists());
    assert!(!models_dir.join("flux2-vae.safetensors").exists());
}
