use museum_image_generator_lib::model::catalog::{
    ModelDownloadProgressEvent, ModelFeature, ModelFormat, ModelManifest, ModelManifestEntry,
    ModelManifestUpdatedEvent,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::provider::{
    CpuInfo, ExecutionProvider, GpuInfo, GpuVendor, HardwareSurvey,
};
use museum_image_generator_lib::model::settings::{PartialAppSettings, PerformanceProfile};
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::hardware::{
    DirectMlAdapter, select_preferred_directml_adapter,
};
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    DiskSpaceChecker, ModelDownloadEmitter,
};
use museum_image_generator_lib::services::ort_runtime::{
    ActiveExecutionProvider, OrtInferenceError, OrtRuntime, OrtRuntimeConfig, OrtRuntimeCore,
    OrtSessionFactory,
};
use ort::value::Tensor;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-{prefix}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct NoopEmitter;

impl ModelDownloadEmitter for NoopEmitter {
    fn emit_progress(&self, _event: ModelDownloadProgressEvent) {}
    fn emit_manifest_updated(&self, _event: ModelManifestUpdatedEvent) {}
}

struct UnlimitedDiskChecker;

impl DiskSpaceChecker for UnlimitedDiskChecker {
    fn available_bytes(&self, _dir: &Path) -> Result<u64, AppError> {
        Ok(u64::MAX)
    }
}

fn push_varint(buf: &mut Vec<u8>, mut value: u64) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn push_len_delimited(buf: &mut Vec<u8>, field_number: u32, payload: &[u8]) {
    push_varint(buf, ((field_number as u64) << 3) | 2);
    push_varint(buf, payload.len() as u64);
    buf.extend_from_slice(payload);
}

fn push_varint_field(buf: &mut Vec<u8>, field_number: u32, value: u64) {
    push_varint(buf, (field_number as u64) << 3);
    push_varint(buf, value);
}

fn encode_value_info(name: &str, dims: &[u64]) -> Vec<u8> {
    let mut shape = Vec::new();
    for &dim in dims {
        let mut dim_proto = Vec::new();
        push_varint_field(&mut dim_proto, 1, dim);
        push_len_delimited(&mut shape, 1, &dim_proto);
    }

    let mut tensor_type = Vec::new();
    push_varint_field(&mut tensor_type, 1, 1); // FLOAT = 1
    push_len_delimited(&mut tensor_type, 2, &shape);

    let mut type_proto = Vec::new();
    push_len_delimited(&mut type_proto, 1, &tensor_type);

    let mut value_info = Vec::new();
    push_len_delimited(&mut value_info, 1, name.as_bytes());
    push_len_delimited(&mut value_info, 2, &type_proto);
    value_info
}

/// Builds a minimal valid ONNX IR v7 / Opset 11 `Identity` model taking float32 `[1, 4]` input `x`
/// and returning float32 `[1, 4]` output `y` with zero external dependencies.
fn build_minimal_identity_onnx_bytes() -> Vec<u8> {
    let mut node = Vec::new();
    push_len_delimited(&mut node, 1, b"x");
    push_len_delimited(&mut node, 2, b"y");
    push_len_delimited(&mut node, 4, b"Identity");

    let input = encode_value_info("x", &[1, 4]);
    let output = encode_value_info("y", &[1, 4]);

    let mut graph = Vec::new();
    push_len_delimited(&mut graph, 1, &node);
    push_len_delimited(&mut graph, 2, b"identity_graph");
    push_len_delimited(&mut graph, 11, &input);
    push_len_delimited(&mut graph, 12, &output);

    let mut opset = Vec::new();
    push_varint_field(&mut opset, 2, 11);

    let mut model = Vec::new();
    push_varint_field(&mut model, 1, 7); // ir_version = 7
    push_len_delimited(&mut model, 7, &graph);
    push_len_delimited(&mut model, 8, &opset);
    model
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn manifest_entry(
    id: &str,
    format: ModelFormat,
    bytes: &[u8],
    default: bool,
) -> ModelManifestEntry {
    ModelManifestEntry {
        id: id.to_string(),
        name: format!("Test {id}"),
        feature: if format == ModelFormat::Onnx {
            ModelFeature::RemoveBg
        } else {
            ModelFeature::YtContextVlm
        },
        version: "1.0.0".to_string(),
        format,
        url: format!("https://example.invalid/{id}.{}", format.extension()),
        sha256: sha256_hex(bytes),
        size_bytes: bytes.len() as u64,
        license: "MIT".to_string(),
        default,
        min_ram_mb: 512,
        companions: Vec::new(),
    }
}

fn setup_test_env(
    entries: Vec<(ModelManifestEntry, Option<Vec<u8>>)>,
) -> (TempTestDir, ConfigStore, ModelManager) {
    let temp = TempTestDir::new("ort-runtime");
    let settings_path = temp.path().join("settings.json");
    let default_models_dir = temp.path().join("models");
    fs::create_dir_all(&default_models_dir).expect("create default models dir");

    let mut manifest_models = Vec::new();
    for (entry, payload) in entries {
        if let Some(bytes) = payload {
            fs::write(default_models_dir.join(entry.filename()), &bytes)
                .expect("write model weights");
        }
        manifest_models.push(entry);
    }

    let manifest = ModelManifest {
        manifest_version: 1,
        updated_at: "2026-12-26T00:00:00Z".to_string(),
        models: manifest_models,
    };

    let store = ConfigStore::with_defaults(settings_path);
    let manager = ModelManager::with_dependencies(
        store.clone(),
        default_models_dir,
        Some(manifest),
        Arc::new(UnlimitedDiskChecker),
        Arc::new(NoopEmitter),
    );

    (temp, store, manager)
}

#[derive(Debug)]
struct MockSession {
    model_path: PathBuf,
    provider: ActiveExecutionProvider,
    call_count: usize,
}

struct MockFactoryState {
    directml_supported: AtomicBool,
    fail_directml_init: AtomicBool,
    fail_cpu_init: AtomicBool,
    dml_init_attempts: AtomicUsize,
    cpu_init_attempts: AtomicUsize,
    created_providers: Mutex<Vec<(PathBuf, ActiveExecutionProvider)>>,
    created_cpu_threads: Mutex<Vec<Option<usize>>>,
    adapter: Mutex<Option<DirectMlAdapter>>,
}

#[derive(Clone)]
struct MockOrtFactory {
    state: Arc<MockFactoryState>,
}

impl MockOrtFactory {
    fn new(directml_supported: bool, fail_directml_init: bool) -> Self {
        Self {
            state: Arc::new(MockFactoryState {
                directml_supported: AtomicBool::new(directml_supported),
                fail_directml_init: AtomicBool::new(fail_directml_init),
                fail_cpu_init: AtomicBool::new(false),
                dml_init_attempts: AtomicUsize::new(0),
                cpu_init_attempts: AtomicUsize::new(0),
                created_providers: Mutex::new(Vec::new()),
                created_cpu_threads: Mutex::new(Vec::new()),
                adapter: Mutex::new(None),
            }),
        }
    }

    fn with_adapter(self, adapter: DirectMlAdapter) -> Self {
        *self.state.adapter.lock().expect("lock adapter") = Some(adapter);
        self
    }

    fn created_cpu_threads(&self) -> Vec<Option<usize>> {
        self.state
            .created_cpu_threads
            .lock()
            .expect("lock cpu threads")
            .clone()
    }

    fn dml_init_attempts(&self) -> usize {
        self.state.dml_init_attempts.load(Ordering::SeqCst)
    }

    fn cpu_init_attempts(&self) -> usize {
        self.state.cpu_init_attempts.load(Ordering::SeqCst)
    }
}

impl OrtSessionFactory for MockOrtFactory {
    type Session = MockSession;

    fn directml_supported(&self) -> bool {
        self.state.directml_supported.load(Ordering::SeqCst)
    }

    fn directml_adapter(&self) -> Option<DirectMlAdapter> {
        self.state.adapter.lock().expect("lock adapter").clone()
    }

    fn create_session(
        &self,
        model_path: &Path,
        provider: ActiveExecutionProvider,
        config: &OrtRuntimeConfig,
    ) -> Result<Self::Session, String> {
        match provider {
            ActiveExecutionProvider::DirectMl => {
                self.state.dml_init_attempts.fetch_add(1, Ordering::SeqCst);
                if self.state.fail_directml_init.load(Ordering::SeqCst) {
                    return Err("DXGI_ERROR_DEVICE_REMOVED / DirectML OOM".to_string());
                }
            }
            ActiveExecutionProvider::Cpu => {
                self.state.cpu_init_attempts.fetch_add(1, Ordering::SeqCst);
                if self.state.fail_cpu_init.load(Ordering::SeqCst) {
                    return Err("CPU provider init failure".to_string());
                }
            }
        }

        self.state
            .created_providers
            .lock()
            .expect("lock created providers")
            .push((model_path.to_path_buf(), provider));
        self.state
            .created_cpu_threads
            .lock()
            .expect("lock created cpu threads")
            .push(config.cpu_intra_threads);

        Ok(MockSession {
            model_path: model_path.to_path_buf(),
            provider,
            call_count: 0,
        })
    }
}

#[test]
fn real_ort_cpu_session_loads_from_canonical_storage_runs_inference_and_caches() {
    let onnx_bytes = build_minimal_identity_onnx_bytes();
    let entry = manifest_entry("identity-cpu", ModelFormat::Onnx, &onnx_bytes, true);
    let (_temp, store, manager) = setup_test_env(vec![(entry, Some(onnx_bytes))]);

    store
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Cpu),
            ..Default::default()
        })
        .expect("set CPU execution provider");

    let runtime = OrtRuntime::new(store, manager);

    let first = runtime
        .run_session("identity-cpu", |session| {
            let input = Tensor::from_array((
                [1usize, 4usize],
                vec![1.5_f32, -2.0, 3.25, 4.0].into_boxed_slice(),
            ))?;
            let outputs = session.run(ort::inputs!["x" => input])?;
            let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;
            Ok((shape.iter().copied().collect::<Vec<i64>>(), data.to_vec()))
        })
        .expect("real ORT CPU inference should succeed");

    assert_eq!(first.requested_provider, ExecutionProvider::Cpu);
    assert_eq!(first.active_provider, ActiveExecutionProvider::Cpu);
    assert!(!first.fallback_to_cpu);
    assert!(first.fallback_reason.is_none());
    assert_eq!(first.output.0, vec![1, 4]);
    assert_eq!(first.output.1, vec![1.5, -2.0, 3.25, 4.0]);
    assert_eq!(runtime.cached_session_count(), 1);

    let second = runtime
        .run_session("identity-cpu", |session| {
            let input = Tensor::from_array((
                [1usize, 4usize],
                vec![9.0_f32, 8.0, 7.0, 6.0].into_boxed_slice(),
            ))?;
            let outputs = session.run(ort::inputs!["x" => input])?;
            let (_, data) = outputs[0].try_extract_tensor::<f32>()?;
            Ok(data.to_vec())
        })
        .expect("second cached inference should succeed");

    assert_eq!(second.output, vec![9.0, 8.0, 7.0, 6.0]);
    assert_eq!(runtime.cached_session_count(), 1);
}

#[test]
fn real_ort_auto_mode_runs_on_directml_or_falls_back_cleanly_to_cpu() {
    let onnx_bytes = build_minimal_identity_onnx_bytes();
    let entry = manifest_entry("identity-auto", ModelFormat::Onnx, &onnx_bytes, true);
    let (_temp, store, manager) = setup_test_env(vec![(entry, Some(onnx_bytes))]);

    let runtime = OrtRuntime::new(store, manager);

    let outcome = runtime
        .run_session("identity-auto", |session| {
            let input = Tensor::from_array((
                [1usize, 4usize],
                vec![10.0_f32, 20.0, 30.0, 40.0].into_boxed_slice(),
            ))?;
            let outputs = session.run(ort::inputs!["x" => input])?;
            let (_, data) = outputs[0].try_extract_tensor::<f32>()?;
            Ok(data.to_vec())
        })
        .expect("Auto mode inference should succeed via DirectML or CPU fallback");

    assert_eq!(outcome.requested_provider, ExecutionProvider::Auto);
    assert_eq!(outcome.output, vec![10.0, 20.0, 30.0, 40.0]);
    match outcome.active_provider {
        ActiveExecutionProvider::DirectMl => {
            assert!(!outcome.fallback_to_cpu);
            assert!(outcome.fallback_reason.is_none());
        }
        ActiveExecutionProvider::Cpu => {
            assert!(outcome.fallback_to_cpu);
            assert!(outcome.fallback_reason.is_some());
        }
    }
    assert_eq!(runtime.cached_session_count(), 1);
}

#[test]
fn real_ort_missing_model_and_non_onnx_model_return_typed_errors() {
    let onnx_bytes = build_minimal_identity_onnx_bytes();
    let gguf_bytes = b"GGUF\x03\x00\x00\x00dummy-gguf".to_vec();

    let missing_entry = manifest_entry("missing-model", ModelFormat::Onnx, &onnx_bytes, true);
    let gguf_entry = manifest_entry("vlm-model", ModelFormat::Gguf, &gguf_bytes, true);
    let (_temp, store, manager) =
        setup_test_env(vec![(missing_entry, None), (gguf_entry, Some(gguf_bytes))]);

    let runtime = OrtRuntime::new(store, manager);

    let missing_err = runtime
        .run_session("missing-model", |_| Ok(()))
        .expect_err("uninstalled model must return ErrModelMissing");
    assert!(matches!(missing_err, AppError::ErrModelMissing(_)));

    let non_onnx_err = runtime
        .run_session("vlm-model", |_| Ok(()))
        .expect_err("GGUF model must be rejected by ort_runtime");
    assert!(matches!(non_onnx_err, AppError::ErrValidation(_)));

    let empty_err = runtime
        .run_session("   ", |_| Ok(()))
        .expect_err("blank model ID must fail validation");
    assert!(matches!(empty_err, AppError::ErrValidation(_)));
}

#[test]
fn real_ort_canonical_model_storage_dir_migration_uses_new_path() {
    let onnx_bytes = build_minimal_identity_onnx_bytes();
    let entry = manifest_entry("identity-migrate", ModelFormat::Onnx, &onnx_bytes, true);
    let (temp, store, manager) = setup_test_env(vec![(entry, Some(onnx_bytes))]);

    store
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Cpu),
            ..Default::default()
        })
        .expect("set CPU provider");

    let runtime = OrtRuntime::new(store, manager.clone());

    let _ = runtime
        .run_session("identity-migrate", |session| {
            let input = Tensor::from_array((
                [1usize, 4usize],
                vec![1.0_f32, 2.0, 3.0, 4.0].into_boxed_slice(),
            ))?;
            let outputs = session.run(ort::inputs!["x" => input])?;
            let (_, data) = outputs[0].try_extract_tensor::<f32>()?;
            Ok(data.to_vec())
        })
        .expect("initial inference in default dir");

    assert_eq!(runtime.unload_all(), 1);
    assert_eq!(runtime.cached_session_count(), 0);

    let migrated_dir = temp.path().join("custom-models");
    manager
        .update_settings_with_migration(PartialAppSettings {
            model_storage_dir: Some(Some(migrated_dir.to_string_lossy().into_owned())),
            ..Default::default()
        })
        .expect("migrate canonical model_storage_dir");

    let outcome = runtime
        .run_session("identity-migrate", |session| {
            let input = Tensor::from_array((
                [1usize, 4usize],
                vec![5.0_f32, 6.0, 7.0, 8.0].into_boxed_slice(),
            ))?;
            let outputs = session.run(ort::inputs!["x" => input])?;
            let (_, data) = outputs[0].try_extract_tensor::<f32>()?;
            Ok(data.to_vec())
        })
        .expect("inference from migrated canonical storage dir");

    assert_eq!(outcome.output, vec![5.0, 6.0, 7.0, 8.0]);
    let cached = runtime.cached_sessions();
    assert_eq!(cached.len(), 1);
    assert!(
        cached[0].model_path.starts_with(&migrated_dir),
        "expected cached session path {:?} inside migrated dir {:?}",
        cached[0].model_path,
        migrated_dir
    );
}

#[test]
fn directml_init_failure_falls_back_to_cpu_and_cpu_mode_skips_directml() {
    let payload = b"onnx-stub".to_vec();
    let entry = manifest_entry("seg-model", ModelFormat::Onnx, &payload, true);
    let (_temp, store, manager) = setup_test_env(vec![(entry, Some(payload))]);

    let factory = MockOrtFactory::new(true, true);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager,
        OrtRuntimeConfig::default(),
        factory.clone(),
    );

    // Auto mode attempts DirectML, fails init, falls back cleanly to CPU.
    let auto_outcome = runtime
        .run_session("seg-model", |session| {
            session.call_count += 1;
            Ok((session.provider, session.call_count))
        })
        .expect("Auto mode should fall back to CPU when DirectML init fails");

    assert_eq!(auto_outcome.requested_provider, ExecutionProvider::Auto);
    assert_eq!(auto_outcome.active_provider, ActiveExecutionProvider::Cpu);
    assert!(auto_outcome.fallback_to_cpu);
    assert!(
        auto_outcome
            .fallback_reason
            .as_deref()
            .is_some_and(|r| r.contains("DirectML OOM"))
    );
    assert_eq!(auto_outcome.output, (ActiveExecutionProvider::Cpu, 1));
    assert_eq!(factory.dml_init_attempts(), 1);
    assert_eq!(factory.cpu_init_attempts(), 1);

    // Explicit CPU mode must never touch DirectML and should reuse the cached CPU session.
    store
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Cpu),
            ..Default::default()
        })
        .expect("switch settings to CPU only");

    let cpu_outcome = runtime
        .run_session("seg-model", |session| {
            session.call_count += 1;
            Ok((session.provider, session.call_count))
        })
        .expect("CPU mode should reuse cached CPU session");

    assert_eq!(cpu_outcome.requested_provider, ExecutionProvider::Cpu);
    assert_eq!(cpu_outcome.active_provider, ActiveExecutionProvider::Cpu);
    assert!(!cpu_outcome.fallback_to_cpu);
    assert!(cpu_outcome.fallback_reason.is_none());
    assert_eq!(cpu_outcome.output, (ActiveExecutionProvider::Cpu, 2));
    assert_eq!(factory.dml_init_attempts(), 1);
    assert_eq!(factory.cpu_init_attempts(), 1);
}

#[test]
fn directml_runtime_gpu_error_evicts_session_and_retries_on_cpu() {
    let payload = b"onnx-stub".to_vec();
    let entry = manifest_entry("upscale-model", ModelFormat::Onnx, &payload, true);
    let (_temp, store, manager) = setup_test_env(vec![(entry, Some(payload))]);

    let factory = MockOrtFactory::new(true, false);
    let runtime =
        OrtRuntimeCore::with_factory(store, manager, OrtRuntimeConfig::default(), factory.clone());

    let outcome =
        runtime
            .run_session_with_provider("upscale-model", ExecutionProvider::Auto, |session| {
                match session.provider {
                    ActiveExecutionProvider::DirectMl => Err(OrtInferenceError::Execution(
                        "DirectML GPU OOM during Execute".to_string(),
                    )),
                    ActiveExecutionProvider::Cpu => {
                        session.call_count += 1;
                        Ok((session.model_path.clone(), session.call_count))
                    }
                }
            })
            .expect("runtime DirectML GPU error in Auto mode should retry cleanly on CPU");

    assert_eq!(outcome.requested_provider, ExecutionProvider::Auto);
    assert_eq!(outcome.active_provider, ActiveExecutionProvider::Cpu);
    assert!(outcome.fallback_to_cpu);
    assert!(
        outcome
            .fallback_reason
            .as_deref()
            .is_some_and(|r| r.contains("DirectML GPU OOM"))
    );
    assert_eq!(outcome.output.1, 1);
    assert_eq!(factory.dml_init_attempts(), 1);
    assert_eq!(factory.cpu_init_attempts(), 1);

    // Broken DirectML session must be evicted so only the healthy CPU session remains cached.
    let cached = runtime.cached_sessions();
    assert_eq!(cached.len(), 1);
    assert_eq!(cached[0].provider, ActiveExecutionProvider::Cpu);
}

#[test]
fn non_execution_app_error_propagates_without_cpu_fallback() {
    let payload = b"onnx-stub".to_vec();
    let entry = manifest_entry("cancel-model", ModelFormat::Onnx, &payload, true);
    let (_temp, store, manager) = setup_test_env(vec![(entry, Some(payload))]);

    let factory = MockOrtFactory::new(true, false);
    let runtime =
        OrtRuntimeCore::with_factory(store, manager, OrtRuntimeConfig::default(), factory.clone());

    let err = runtime
        .run_session_with_provider("cancel-model", ExecutionProvider::Auto, |_| {
            Err::<(), OrtInferenceError>(OrtInferenceError::App(AppError::ErrCancelled))
        })
        .expect_err("cancellation error must propagate immediately");

    assert_eq!(err, AppError::ErrCancelled);
    assert_eq!(factory.dml_init_attempts(), 1);
    assert_eq!(factory.cpu_init_attempts(), 0);
}

#[test]
fn lru_cache_evicts_oldest_idle_session_and_active_lease_blocks_delete() {
    let payload = b"onnx-stub".to_vec();
    let entry_a = manifest_entry("model-a", ModelFormat::Onnx, &payload, true);
    let entry_b = manifest_entry("model-b", ModelFormat::Onnx, &payload, false);
    let entry_c = manifest_entry("model-c", ModelFormat::Onnx, &payload, false);
    let (_temp, store, manager) = setup_test_env(vec![
        (entry_a, Some(payload.clone())),
        (entry_b, Some(payload.clone())),
        (entry_c, Some(payload)),
    ]);

    store
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Cpu),
            ..Default::default()
        })
        .expect("set CPU provider");

    let factory = MockOrtFactory::new(false, false);
    let runtime = OrtRuntimeCore::with_factory(
        store,
        manager.clone(),
        OrtRuntimeConfig {
            max_cached_sessions: 2,
            idle_timeout: Duration::from_secs(120),
            cpu_intra_threads: Some(2),
        },
        factory,
    );

    // Load A, load B, touch A so B becomes least-recently-used, then load C -> B must be evicted.
    let _ = runtime.run_session("model-a", |_| Ok(())).expect("load A");
    let _ = runtime.run_session("model-b", |_| Ok(())).expect("load B");
    let _ = runtime.run_session("model-a", |_| Ok(())).expect("touch A");
    let _ = runtime.run_session("model-c", |_| Ok(())).expect("load C");

    let mut cached_ids: Vec<String> = runtime
        .cached_sessions()
        .into_iter()
        .map(|info| info.model_id)
        .collect();
    cached_ids.sort();
    assert_eq!(
        cached_ids,
        vec!["model-a".to_string(), "model-c".to_string()]
    );

    // Hold model-a in an active inference thread and verify delete_model and unload_model are blocked.
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let worker_runtime = runtime.clone();
    let worker_entered = Arc::clone(&entered);
    let worker_release = Arc::clone(&release);

    let handle = std::thread::spawn(move || {
        worker_runtime
            .run_session("model-a", |_| {
                worker_entered.wait();
                worker_release.wait();
                Ok(())
            })
            .expect("worker inference completes")
    });

    entered.wait();

    assert_eq!(
        runtime.unload_model("model-a"),
        0,
        "active session must not be unloaded while running"
    );
    let delete_err = manager
        .delete_model("model-a")
        .expect_err("delete_model must be blocked while OrtRuntime holds ModelLease");
    assert!(matches!(delete_err, AppError::ErrValidation(_)));

    release.wait();
    handle.join().expect("join worker thread");

    // Once inference finishes, unloading idle session + deleting model succeeds cleanly.
    assert_eq!(runtime.unload_model("model-a"), 1);
    manager
        .delete_model("model-a")
        .expect("delete_model should succeed after inference ends and idle cache unloads");
}

#[tokio::test]
async fn idle_reaper_unloads_expired_sessions_automatically() {
    let payload = b"onnx-stub".to_vec();
    let entry = manifest_entry("idle-model", ModelFormat::Onnx, &payload, true);
    let (_temp, store, manager) = setup_test_env(vec![(entry, Some(payload))]);

    let factory = MockOrtFactory::new(false, false);
    let runtime = OrtRuntimeCore::with_factory(
        store,
        manager,
        OrtRuntimeConfig {
            max_cached_sessions: 2,
            idle_timeout: Duration::from_millis(60),
            cpu_intra_threads: Some(2),
        },
        factory,
    );

    let _ = runtime
        .run_session_with_provider("idle-model", ExecutionProvider::Cpu, |_| Ok(()))
        .expect("cache idle-model");
    assert_eq!(runtime.cached_session_count(), 1);

    // Deterministic check before timeout must keep the session warm.
    assert_eq!(runtime.unload_idle_sessions_at(Instant::now()), 0);
    assert_eq!(runtime.cached_session_count(), 1);

    let cancel = CancellationToken::new();
    let reaper = runtime.spawn_idle_reaper(Duration::from_millis(20), cancel.clone());

    let deadline = Instant::now() + Duration::from_secs(2);
    while runtime.cached_session_count() > 0 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    cancel.cancel();
    reaper.await.expect("reaper task exits cleanly");
    assert_eq!(
        runtime.cached_session_count(),
        0,
        "idle reaper should have unloaded expired session"
    );
}

#[test]
fn directml_failure_trips_circuit_breaker_for_auto_and_resets_cleanly() {
    let payload = b"onnx-cb".to_vec();
    let entry = manifest_entry("cb-model", ModelFormat::Onnx, &payload, true);
    let (_temp, store, manager) = setup_test_env(vec![(entry, Some(payload))]);

    let factory = MockOrtFactory::new(true, true);
    let runtime =
        OrtRuntimeCore::with_factory(store, manager, OrtRuntimeConfig::default(), factory.clone());

    let first = runtime
        .run_session("cb-model", |_| Ok(1))
        .expect("first auto call falls back to CPU");
    assert_eq!(first.active_provider, ActiveExecutionProvider::Cpu);
    assert!(first.fallback_to_cpu);
    assert_eq!(factory.dml_init_attempts(), 1);
    assert!(runtime.is_directml_degraded());

    // Second Auto call must skip re-probing broken DirectML.
    let second = runtime
        .run_session("cb-model", |_| Ok(2))
        .expect("second auto call routes directly to CPU");
    assert_eq!(second.active_provider, ActiveExecutionProvider::Cpu);
    assert!(second.fallback_to_cpu);
    assert_eq!(
        factory.dml_init_attempts(),
        1,
        "degraded DirectML must not be re-attempted on subsequent Auto calls"
    );

    // Resetting provider health (e.g. after settings change) allows DirectML retry.
    factory
        .state
        .fail_directml_init
        .store(false, Ordering::SeqCst);
    runtime.reset_provider_health();
    assert!(!runtime.is_directml_degraded());

    let third = runtime
        .run_session("cb-model", |_| Ok(3))
        .expect("third auto call recovers DirectML after reset");
    assert_eq!(third.active_provider, ActiveExecutionProvider::DirectMl);
    assert!(!third.fallback_to_cpu);
    assert_eq!(factory.dml_init_attempts(), 2);
}

#[test]
fn performance_profile_isolates_cache_keys_and_scales_lru_and_threads() {
    let p_a = b"onnx-prof-a".to_vec();
    let p_b = b"onnx-prof-b".to_vec();
    let entries = vec![
        (
            manifest_entry("prof-a", ModelFormat::Onnx, &p_a, true),
            Some(p_a),
        ),
        (
            manifest_entry("prof-b", ModelFormat::Onnx, &p_b, false),
            Some(p_b),
        ),
    ];
    let (_temp, store, manager) = setup_test_env(entries);
    store
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Cpu),
            performance_profile: Some(PerformanceProfile::Eco),
            ..Default::default()
        })
        .expect("configure eco CPU");

    let factory = MockOrtFactory::new(false, false);
    let runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager,
        OrtRuntimeConfig::default(),
        factory.clone(),
    );

    // Eco allows at most 1 cached session.
    let _ = runtime
        .run_session("prof-a", |_| Ok(()))
        .expect("load A eco");
    let _ = runtime
        .run_session("prof-b", |_| Ok(()))
        .expect("load B eco");
    assert_eq!(runtime.cached_session_count(), 1);
    assert_eq!(runtime.cached_sessions()[0].model_id, "prof-b");
    assert_eq!(
        runtime.cached_sessions()[0].profile,
        PerformanceProfile::Eco
    );

    // Switching to Ultra uses a distinct cache key and allows up to 3 cached sessions.
    store
        .update(PartialAppSettings {
            performance_profile: Some(PerformanceProfile::Ultra),
            ..Default::default()
        })
        .expect("switch to ultra");
    let _ = runtime
        .run_session("prof-b", |_| Ok(()))
        .expect("load B ultra");
    let _ = runtime
        .run_session("prof-a", |_| Ok(()))
        .expect("load A ultra");
    assert_eq!(runtime.cached_session_count(), 3);

    let threads = factory.created_cpu_threads();
    assert!(threads.len() >= 4);
    let eco_threads = threads[0].expect("eco threads resolved");
    let ultra_threads = threads[2].expect("ultra threads resolved");
    assert!(eco_threads <= ultra_threads);
}

#[test]
fn select_preferred_directml_adapter_picks_highest_vram_discrete_gpu() {
    let survey = HardwareSurvey {
        os: "windows".into(),
        cpu: CpuInfo {
            name: "AMD Ryzen 7 9700X".into(),
            arch: "x86_64".into(),
            logical_cores: 16,
            simd_features: vec!["x86_64".into(), "AVX2".into()],
            compatible: true,
        },
        ram_mb: Some(32768),
        vram_mb: Some(16384),
        gpus: vec![
            GpuInfo {
                name: "Microsoft Basic Render Driver".into(),
                vendor: GpuVendor::Software,
                vram_mb: None,
                hardware_accelerated: false,
                adapter_index: Some(0),
            },
            GpuInfo {
                name: "AMD Radeon(TM) Graphics".into(),
                vendor: GpuVendor::Amd,
                vram_mb: Some(512),
                hardware_accelerated: true,
                adapter_index: Some(1),
            },
            GpuInfo {
                name: "AMD Radeon RX 9060 XT".into(),
                vendor: GpuVendor::Amd,
                vram_mb: Some(16384),
                hardware_accelerated: true,
                adapter_index: Some(2),
            },
        ],
        directml_available: true,
        recommended_provider: ExecutionProvider::DirectMl,
    };

    let selected = select_preferred_directml_adapter(&survey).expect("select discrete GPU");
    assert_eq!(selected.device_id, 2);
    assert_eq!(selected.name, "AMD Radeon RX 9060 XT");
    assert_eq!(selected.vendor, GpuVendor::Amd);
    assert_eq!(selected.vram_mb, Some(16384));
}

#[test]
fn explicit_directml_errors_surface_without_silent_cpu_fallback() {
    let payload = b"onnx-dml-strict".to_vec();
    let entry = manifest_entry("strict-dml", ModelFormat::Onnx, &payload, true);
    let (_temp, store, manager) = setup_test_env(vec![(entry, Some(payload))]);

    let adapter = DirectMlAdapter {
        device_id: 2,
        name: "AMD Radeon RX 9060 XT".into(),
        vendor: GpuVendor::Amd,
        vram_mb: Some(16384),
    };

    // 1. Successful explicit DirectML exposes adapter name and device_id.
    let ok_factory = MockOrtFactory::new(true, false).with_adapter(adapter.clone());
    let ok_runtime = OrtRuntimeCore::with_factory(
        store.clone(),
        manager.clone(),
        OrtRuntimeConfig::default(),
        ok_factory.clone(),
    );
    let ok_outcome = ok_runtime
        .run_session_with_provider("strict-dml", ExecutionProvider::DirectMl, |_| Ok(42))
        .expect("explicit DirectML succeeds");
    assert_eq!(
        ok_outcome.active_provider,
        ActiveExecutionProvider::DirectMl
    );
    assert_eq!(
        ok_outcome.adapter_name.as_deref(),
        Some("AMD Radeon RX 9060 XT")
    );
    assert_eq!(ok_outcome.device_id, Some(2));
    assert!(!ok_outcome.fallback_to_cpu);
    assert_eq!(ok_factory.cpu_init_attempts(), 0);

    // 2. DirectML runtime error under explicit DirectML returns ErrGpuExecution without CPU fallback.
    let rt_err = ok_runtime
        .run_session_with_provider("strict-dml", ExecutionProvider::DirectMl, |_| {
            Err::<(), OrtInferenceError>(OrtInferenceError::Execution(
                "DXGI_ERROR_DEVICE_HUNG".into(),
            ))
        })
        .expect_err("explicit DirectML must not silently fall back to CPU");
    match rt_err {
        AppError::ErrGpuExecution(msg) => {
            assert!(msg.contains("AMD Radeon RX 9060 XT"), "msg: {msg}");
            assert!(msg.contains("device_id=2"), "msg: {msg}");
            assert!(msg.contains("DXGI_ERROR_DEVICE_HUNG"), "msg: {msg}");
        }
        other => panic!("expected ErrGpuExecution, got {other:?}"),
    }
    assert_eq!(ok_factory.cpu_init_attempts(), 0);

    // 3. DirectML init failure under explicit DirectML returns ErrGpuExecution without CPU fallback.
    let fail_factory = MockOrtFactory::new(true, true).with_adapter(adapter);
    let fail_runtime = OrtRuntimeCore::with_factory(
        store,
        manager,
        OrtRuntimeConfig::default(),
        fail_factory.clone(),
    );
    let init_err = fail_runtime
        .run_session_with_provider("strict-dml", ExecutionProvider::DirectMl, |_| Ok(()))
        .expect_err("explicit DirectML init error must surface");
    assert!(matches!(init_err, AppError::ErrGpuExecution(_)));
    assert_eq!(fail_factory.cpu_init_attempts(), 0);
}

#[test]
fn model_input_error_does_not_trip_circuit_breaker_and_cpu_error_is_not_gpu_error() {
    let payload = b"onnx-shape".to_vec();
    let entry = manifest_entry("shape-model", ModelFormat::Onnx, &payload, true);
    let (_temp, store, manager) = setup_test_env(vec![(entry, Some(payload))]);

    let factory = MockOrtFactory::new(true, false);
    let runtime =
        OrtRuntimeCore::with_factory(store, manager, OrtRuntimeConfig::default(), factory.clone());

    // Shape mismatch in Auto mode returns ErrValidation and must NOT trip DirectML circuit breaker.
    let shape_err = runtime
        .run_session_with_provider("shape-model", ExecutionProvider::Auto, |_| {
            Err::<(), OrtInferenceError>(OrtInferenceError::Execution(
                "Got invalid dimensions for input: input for the following indices index: 2 Got: 512 Expected: 128"
                    .into(),
            ))
        })
        .expect_err("shape mismatch must fail with ErrValidation");
    assert!(matches!(shape_err, AppError::ErrValidation(_)));
    assert!(
        !runtime.is_directml_degraded(),
        "model input shape error must not trip DirectML circuit breaker"
    );
    assert_eq!(factory.cpu_init_attempts(), 0);

    // Execution error in explicit CPU mode must NOT return ErrGpuExecution.
    let cpu_err = runtime
        .run_session_with_provider("shape-model", ExecutionProvider::Cpu, |_| {
            Err::<(), OrtInferenceError>(OrtInferenceError::Execution(
                "CPU kernel execution error".into(),
            ))
        })
        .expect_err("CPU execution error must fail");
    assert!(matches!(cpu_err, AppError::ErrImageDecode(_)));
}

#[test]
fn graph_shape_inference_error_returns_validation_and_degradation_is_scoped_per_model() {
    struct SelectiveFactory;
    impl OrtSessionFactory for SelectiveFactory {
        type Session = MockSession;

        fn directml_supported(&self) -> bool {
            true
        }

        fn create_session(
            &self,
            model_path: &Path,
            provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            let name = model_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name.contains("broken-dft") {
                return Err(
                    "Node (DFT_20) Op (DFT) [ShapeInferenceError] one-sided DFT requires real input (last dimension must be 1)"
                        .to_string(),
                );
            }
            if name.contains("dml-bad") && provider == ActiveExecutionProvider::DirectMl {
                return Err("DirectML 5D MatMul 80070057 The parameter is incorrect.".to_string());
            }
            Ok(MockSession {
                model_path: model_path.to_path_buf(),
                provider,
                call_count: 0,
            })
        }
    }

    let payload = b"onnx-selective".to_vec();
    let entries = vec![
        (
            manifest_entry("broken-dft", ModelFormat::Onnx, &payload, false),
            Some(payload.clone()),
        ),
        (
            manifest_entry("dml-bad", ModelFormat::Onnx, &payload, false),
            Some(payload.clone()),
        ),
        (
            manifest_entry("dml-good", ModelFormat::Onnx, &payload, true),
            Some(payload),
        ),
    ];
    let (_temp, store, manager) = setup_test_env(entries);
    let runtime = OrtRuntimeCore::with_factory(
        store,
        manager,
        OrtRuntimeConfig::default(),
        SelectiveFactory,
    );

    // 1. Broken ONNX graph fails with ErrValidation (never ErrGpuExecution/ErrImageDecode)
    //    on DirectML, Auto, and CPU without tripping DirectML degradation.
    for ep in [
        ExecutionProvider::DirectMl,
        ExecutionProvider::Auto,
        ExecutionProvider::Cpu,
    ] {
        let err = runtime
            .run_session_with_provider("broken-dft", ep, |_| Ok(()))
            .expect_err("broken DFT graph must return ErrValidation");
        assert!(
            matches!(err, AppError::ErrValidation(_)),
            "expected ErrValidation for {ep:?}, got {err:?}"
        );
    }
    assert!(!runtime.is_directml_degraded());

    // 2. DirectML failure on `dml-bad` falls back to CPU for `dml-bad` ONLY,
    //    leaving `dml-good` running on DirectML.
    let bad_out = runtime
        .run_session_with_provider("dml-bad", ExecutionProvider::Auto, |s| Ok(s.provider))
        .expect("dml-bad falls back to CPU");
    assert_eq!(bad_out.active_provider, ActiveExecutionProvider::Cpu);
    assert!(bad_out.fallback_to_cpu);
    assert!(runtime.is_model_directml_degraded("dml-bad"));
    assert!(!runtime.is_model_directml_degraded("dml-good"));

    let good_out = runtime
        .run_session_with_provider("dml-good", ExecutionProvider::Auto, |s| Ok(s.provider))
        .expect("dml-good still runs on DirectML");
    assert_eq!(good_out.active_provider, ActiveExecutionProvider::DirectMl);
    assert!(!good_out.fallback_to_cpu);
}

#[test]
fn auto_mode_falls_back_to_cpu_on_directml_failed_to_load_model_error() {
    struct DmlLoadFailFactory;
    impl OrtSessionFactory for DmlLoadFailFactory {
        type Session = MockSession;

        fn directml_supported(&self) -> bool {
            true
        }

        fn create_session(
            &self,
            model_path: &Path,
            provider: ActiveExecutionProvider,
            _config: &OrtRuntimeConfig,
        ) -> Result<Self::Session, String> {
            if provider == ActiveExecutionProvider::DirectMl {
                return Err(
                    "Failed to load ONNX session (directml): Failed to load model on D3D12 device"
                        .to_string(),
                );
            }
            Ok(MockSession {
                model_path: model_path.to_path_buf(),
                provider,
                call_count: 0,
            })
        }
    }

    let payload = b"onnx-dml-load-fallback".to_vec();
    let entry = manifest_entry("dml-load-model", ModelFormat::Onnx, &payload, true);
    let (_temp, store, manager) = setup_test_env(vec![(entry, Some(payload))]);
    let runtime = OrtRuntimeCore::with_factory(
        store,
        manager,
        OrtRuntimeConfig::default(),
        DmlLoadFailFactory,
    );

    let outcome = runtime
        .run_session_with_provider(
            "dml-load-model",
            ExecutionProvider::Auto,
            |s| Ok(s.provider),
        )
        .expect("Auto mode must fall back cleanly to CPU when DirectML fails to load model");
    assert_eq!(outcome.active_provider, ActiveExecutionProvider::Cpu);
    assert!(outcome.fallback_to_cpu);
}
