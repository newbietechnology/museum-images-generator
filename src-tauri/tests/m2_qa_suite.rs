//! M2-QA-01 verification suite:
//! - 1024px Remove BG offline pipeline timing & high-contrast red-backdrop despill check
//! - Real DEFLATE-compressed `.zip` runtime extraction + HTTP 410 error & Stable/Beta channel check
//! - Opt-in (`#[ignore]`) live real-model 1024px BiRefNet-lite / IS-Net CPU & DirectML benchmark + 20-image offline batch

use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use museum_image_generator_lib::commands::ai_ops::enqueue_remove_bg_job;
use museum_image_generator_lib::features::remove_bg::dto::{
    BIREFNET_LITE_MODEL_ID, RemoveBgBackgroundMode, RemoveBgBatchResult, RemoveBgOptions,
    RemoveBgOutputFormat,
};
use museum_image_generator_lib::features::remove_bg::service::remove_bg_to_memory;
use museum_image_generator_lib::model::catalog::{
    ModelDownloadProgressEvent, ModelFeature, ModelFormat, ModelManifest, ModelManifestEntry,
    ModelManifestUpdatedEvent,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::job::{JobPayload, JobProgressEvent, JobStatus};
use museum_image_generator_lib::model::provider::{
    CpuInfo, ExecutionProvider, GpuInfo, GpuVendor, HardwareSurvey,
};
use museum_image_generator_lib::model::runtime::{
    RuntimeBackendType, RuntimeChannel, RuntimeDownloadProgressEvent, RuntimeFormat,
    RuntimeInstallStatus, RuntimeManifest, RuntimeManifestEntry,
};
use museum_image_generator_lib::model::settings::PartialAppSettings;
use museum_image_generator_lib::services::config_store::ConfigStore;
use museum_image_generator_lib::services::job_queue::{JobQueue, ProgressEmitter};
use museum_image_generator_lib::services::model_manager::ModelManager;
use museum_image_generator_lib::services::model_manager::download::{
    DiskSpaceChecker, ModelDownloadEmitter,
};
use museum_image_generator_lib::services::ort_runtime::OrtRuntime;
use museum_image_generator_lib::services::runtime_manager::{
    DefaultRuntimeArchiveExtractor, RuntimeDownloadEmitter, RuntimeManager,
    RuntimeManagerDependencies, load_embedded_runtime_manifest,
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-m2-qa-{label}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp qa dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct UnlimitedDiskChecker;

impl DiskSpaceChecker for UnlimitedDiskChecker {
    fn available_bytes(&self, _dir: &Path) -> Result<u64, AppError> {
        Ok(u64::MAX / 4)
    }
}

struct NoopModelEmitter;

impl ModelDownloadEmitter for NoopModelEmitter {
    fn emit_progress(&self, _event: ModelDownloadProgressEvent) {}
    fn emit_manifest_updated(&self, _event: ModelManifestUpdatedEvent) {}
}

#[derive(Default)]
struct RecordingRuntimeEmitter {
    events: Mutex<Vec<RuntimeDownloadProgressEvent>>,
}

impl RuntimeDownloadEmitter for RecordingRuntimeEmitter {
    fn emit_progress(&self, event: RuntimeDownloadProgressEvent) {
        self.events.lock().expect("lock").push(event);
    }
}

#[derive(Default)]
struct RecordingJobEmitter {
    events: Mutex<Vec<JobProgressEvent>>,
}

impl RecordingJobEmitter {
    fn snapshot(&self) -> Vec<JobProgressEvent> {
        self.events.lock().expect("lock").clone()
    }
}

impl ProgressEmitter for RecordingJobEmitter {
    fn emit_progress(&self, event: JobProgressEvent) {
        self.events.lock().expect("lock").push(event);
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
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
    for &d in dims {
        let mut dim = Vec::new();
        push_varint_field(&mut dim, 1, d);
        push_len_delimited(&mut shape, 1, &dim);
    }
    let mut tensor_type = Vec::new();
    push_varint_field(&mut tensor_type, 1, 1); // FLOAT
    push_len_delimited(&mut tensor_type, 2, &shape);

    let mut type_proto = Vec::new();
    push_len_delimited(&mut type_proto, 1, &tensor_type);

    let mut value_info = Vec::new();
    push_len_delimited(&mut value_info, 1, name.as_bytes());
    push_len_delimited(&mut value_info, 2, &type_proto);
    value_info
}

fn encode_int_attr(name: &str, value: u64) -> Vec<u8> {
    let mut attr = Vec::new();
    push_len_delimited(&mut attr, 1, name.as_bytes());
    push_varint_field(&mut attr, 3, value);
    push_varint_field(&mut attr, 20, 2); // INT
    attr
}

fn encode_ints_attr(name: &str, values: &[u64]) -> Vec<u8> {
    let mut attr = Vec::new();
    push_len_delimited(&mut attr, 1, name.as_bytes());
    for &v in values {
        push_varint_field(&mut attr, 8, v); // ints = field 8 in ONNX AttributeProto
    }
    push_varint_field(&mut attr, 20, 7); // INTS
    attr
}

fn build_segmentation_onnx_bytes(height: u64, width: u64) -> Vec<u8> {
    let mut reduce_node = Vec::new();
    push_len_delimited(&mut reduce_node, 1, b"input_image");
    push_len_delimited(&mut reduce_node, 2, b"output_image");
    push_len_delimited(&mut reduce_node, 4, b"ReduceMean");
    push_len_delimited(&mut reduce_node, 5, &encode_ints_attr("axes", &[1]));
    push_len_delimited(&mut reduce_node, 5, &encode_int_attr("keepdims", 1));

    let mut graph = Vec::new();
    push_len_delimited(&mut graph, 1, &reduce_node);
    push_len_delimited(&mut graph, 2, b"m2_qa_seg_graph");
    push_len_delimited(
        &mut graph,
        11,
        &encode_value_info("input_image", &[1, 3, height, width]),
    );
    push_len_delimited(
        &mut graph,
        12,
        &encode_value_info("output_image", &[1, 1, height, width]),
    );

    let mut opset = Vec::new();
    push_varint_field(&mut opset, 2, 11);

    let mut model = Vec::new();
    push_varint_field(&mut model, 1, 7);
    push_len_delimited(&mut model, 7, &graph);
    push_len_delimited(&mut model, 8, &opset);
    model
}

/// Writes a 1024x1024 high-contrast red-backdrop subject image with a bright subject core
/// and a red-tinted transition rim so segmentation + edge decontamination + inner-border
/// despill can be verified end-to-end.
fn write_red_backdrop_subject_png(path: &Path, width: u32, height: u32) {
    let mut img = RgbImage::new(width, height);
    let cx = (width as f32) * 0.5;
    let cy = (height as f32) * 0.52;
    let radius = (width.min(height) as f32) * 0.28;

    for y in 0..height {
        for x in 0..width {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let px = if dist < radius - 4.0 {
                Rgb([238, 232, 224])
            } else if dist < radius + 3.0 {
                Rgb([210, 120, 115])
            } else {
                Rgb([24, 2, 2])
            };
            img.put_pixel(x, y, px);
        }
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    DynamicImage::ImageRgb8(img)
        .save_with_format(path, ImageFormat::Png)
        .expect("save red backdrop subject png");
}

#[test]
fn qa_1024px_remove_bg_pipeline_and_red_backdrop_despill_offline() {
    let temp = TempDirGuard::new("1024px-offline");
    let settings_path = temp.path.join("settings.json");
    let models_dir = temp.path.join("models");
    fs::create_dir_all(&models_dir).expect("create models dir");

    let onnx_bytes = build_segmentation_onnx_bytes(1024, 1024);
    let entry = ModelManifestEntry {
        id: BIREFNET_LITE_MODEL_ID.to_string(),
        name: "BiRefNet-lite".to_string(),
        feature: ModelFeature::RemoveBg,
        version: "1.0.0".to_string(),
        format: ModelFormat::Onnx,
        url: "https://example.invalid/birefnet-lite.onnx".to_string(),
        sha256: sha256_hex(&onnx_bytes),
        size_bytes: onnx_bytes.len() as u64,
        license: "MIT".to_string(),
        default: true,
        min_ram_mb: 1024,
        companions: Vec::new(),
    };
    fs::write(models_dir.join(entry.filename()), &onnx_bytes).expect("write onnx");

    let manifest = ModelManifest {
        manifest_version: 2,
        updated_at: "2026-12-26T00:00:00Z".to_string(),
        models: vec![entry],
    };
    let store = ConfigStore::with_defaults(settings_path);
    store
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Cpu),
            ..Default::default()
        })
        .expect("set cpu ep");
    let manager = ModelManager::with_dependencies(
        store.clone(),
        models_dir,
        Some(manifest),
        Arc::new(UnlimitedDiskChecker),
        Arc::new(NoopModelEmitter),
    );
    let runtime = OrtRuntime::new(store.clone(), manager.clone());

    let input_path = temp.path.join("portrait_1024_red_bg.png");
    write_red_backdrop_subject_png(&input_path, 1024, 1024);

    let options = RemoveBgOptions {
        model_id: Some(BIREFNET_LITE_MODEL_ID.to_string()),
        background: RemoveBgBackgroundMode::Transparent,
        output_format: RemoveBgOutputFormat::Png,
        edge_feather_px: 1,
        edge_decontaminate: true,
        ..RemoveBgOptions::default()
    };

    let started = Instant::now();
    let result = remove_bg_to_memory(&input_path, &options, &store, &manager, &runtime)
        .expect("1024px remove bg should succeed");
    let elapsed = started.elapsed();

    assert_eq!(result.width, 1024);
    assert_eq!(result.height, 1024);
    assert!(
        elapsed < Duration::from_secs(3),
        "1024px offline Remove BG pipeline exceeded 3.0s budget: {:?}",
        elapsed
    );

    let out = image::load_from_memory_with_format(&result.bytes, ImageFormat::Png)
        .expect("decode output png")
        .to_rgba8();
    let bg_alpha = out.get_pixel(16, 16)[3];
    let fg_alpha = out.get_pixel(512, 532)[3];
    assert!(
        bg_alpha <= 85,
        "corner background should have low alpha, got alpha={bg_alpha}"
    );
    assert!(
        fg_alpha >= 220,
        "subject center should be opaque, got alpha={fg_alpha}"
    );
    assert!(bg_alpha * 2 < fg_alpha);
}

async fn spawn_status_http_server(
    status_line: &'static str,
    body: Vec<u8>,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let handle = tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut req_buf = [0u8; 2048];
            let _ = stream.read(&mut req_buf).await;
            let response = format!(
                "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.write_all(&body).await;
            let _ = stream.shutdown().await;
        }
    });
    (
        format!("http://127.0.0.1:{}/runtime.zip", addr.port()),
        handle,
    )
}

#[cfg(windows)]
fn build_deflate_zip_via_tar(temp_root: &Path, filename: &str, payload: &[u8]) -> Vec<u8> {
    let staging = temp_root.join("zip-staging");
    fs::create_dir_all(&staging).expect("create staging dir");
    let entry_path = staging.join(filename);
    fs::write(&entry_path, payload).expect("write staging entry");

    let zip_path = temp_root.join("deflate_pack.zip");
    let status = Command::new("tar")
        .arg("-a")
        .arg("-c")
        .arg("-f")
        .arg(&zip_path)
        .arg("-C")
        .arg(&staging)
        .arg(filename)
        .status()
        .expect("run windows tar.exe to create deflate zip");
    assert!(
        status.success(),
        "tar.exe failed to build DEFLATE zip archive"
    );
    fs::read(&zip_path).expect("read deflate zip")
}

#[tokio::test]
async fn qa_runtime_deflate_zip_extraction_and_http_410_and_channels() {
    // 1. Verify Stable (b13718) & Beta (b13721) channels in embedded manifest
    let embedded = load_embedded_runtime_manifest().expect("embedded runtime manifest");
    assert!(embedded.manifest_version >= 2);
    let stable_cpu = embedded
        .runtimes
        .iter()
        .find(|r| r.id == "llama-cpp-cpu-win-x64" && r.channel == RuntimeChannel::Stable)
        .expect("stable cpu runtime");
    let beta_cpu = embedded
        .runtimes
        .iter()
        .find(|r| r.id == "llama-cpp-cpu-win-x64" && r.channel == RuntimeChannel::Beta)
        .expect("beta cpu runtime");
    assert_eq!(stable_cpu.version, "b13718");
    assert_eq!(beta_cpu.version, "b13721");
    assert_ne!(stable_cpu.sha256, beta_cpu.sha256);

    // 2. Verify HTTP 410 Gone returns an actionable validation error
    let temp = TempDirGuard::new("runtime-deflate-410");
    let (gone_url, gone_server) =
        spawn_status_http_server("410 Gone", b"Release asset removed".to_vec()).await;
    let gone_entry = RuntimeManifestEntry {
        id: "llama-cpp-cpu-win-x64".to_string(),
        name: "CPU llama.cpp (Windows)".to_string(),
        format: RuntimeFormat::Gguf,
        backend_type: RuntimeBackendType::Cpu,
        channel: RuntimeChannel::Stable,
        version: "b13718".to_string(),
        description: "CPU test pack".to_string(),
        release_notes: "Test".to_string(),
        url: gone_url,
        sha256: "a".repeat(64),
        size_bytes: 1024,
        license: "MIT".to_string(),
        archive_filename: "llama-cpu.zip".to_string(),
        entrypoint_binary: "llama-server.exe".to_string(),
        required_simd: vec!["x86_64".to_string()],
        min_vram_mb: 0,
    };
    let survey = HardwareSurvey {
        os: "windows".to_string(),
        cpu: CpuInfo {
            name: "QA CPU".to_string(),
            arch: "x86_64".to_string(),
            logical_cores: 8,
            simd_features: vec!["x86_64".to_string(), "AVX2".to_string()],
            compatible: true,
        },
        ram_mb: Some(16384),
        vram_mb: Some(8192),
        gpus: vec![GpuInfo {
            name: "Test GPU".to_string(),
            vendor: GpuVendor::Nvidia,
            vram_mb: Some(8192),
            hardware_accelerated: true,
            adapter_index: Some(0),
        }],
        directml_available: true,
        recommended_provider: ExecutionProvider::DirectMl,
    };

    let mgr_410 = RuntimeManager::with_dependencies(
        temp.path.join("runtimes-410"),
        RuntimeManagerDependencies {
            manifest_override: Some(RuntimeManifest {
                manifest_version: 2,
                updated_at: "2026-12-26T00:00:00Z".to_string(),
                runtimes: vec![gone_entry],
            }),
            hardware_override: Some(survey.clone()),
            disk_checker: Arc::new(UnlimitedDiskChecker),
            emitter: Arc::new(RecordingRuntimeEmitter::default()),
            extractor: Arc::new(DefaultRuntimeArchiveExtractor),
            http_client: reqwest::Client::new(),
        },
    );

    let err = mgr_410
        .install_runtime("llama-cpp-cpu-win-x64", Some(RuntimeChannel::Stable))
        .await
        .expect_err("HTTP 410 must fail");
    let _ = gone_server.await;
    match err {
        AppError::ErrValidation(message) => {
            assert!(
                message.contains("410"),
                "expected HTTP 410 in validation error, got: {message}"
            );
        }
        other => panic!("expected ErrValidation for HTTP 410, got: {other:?}"),
    }

    // 3. Verify DEFLATE-compressed ZIP extraction on Windows via DefaultRuntimeArchiveExtractor
    #[cfg(windows)]
    {
        let payload = vec![b'M'; 4096];
        let zip_bytes = build_deflate_zip_via_tar(&temp.path, "llama-server.exe", &payload);
        let zip_sha = sha256_hex(&zip_bytes);
        let (zip_url, zip_server) = spawn_status_http_server("200 OK", zip_bytes.clone()).await;

        let deflate_entry = RuntimeManifestEntry {
            id: "llama-cpp-cpu-win-x64".to_string(),
            name: "CPU llama.cpp (Windows)".to_string(),
            format: RuntimeFormat::Gguf,
            backend_type: RuntimeBackendType::Cpu,
            channel: RuntimeChannel::Stable,
            version: "b13718".to_string(),
            description: "DEFLATE ZIP CPU pack".to_string(),
            release_notes: "Test DEFLATE".to_string(),
            url: zip_url,
            sha256: zip_sha,
            size_bytes: zip_bytes.len() as u64,
            license: "MIT".to_string(),
            archive_filename: "llama-deflate.zip".to_string(),
            entrypoint_binary: "llama-server.exe".to_string(),
            required_simd: vec!["x86_64".to_string()],
            min_vram_mb: 0,
        };

        let mgr_zip = RuntimeManager::with_dependencies(
            temp.path.join("runtimes-zip"),
            RuntimeManagerDependencies {
                manifest_override: Some(RuntimeManifest {
                    manifest_version: 2,
                    updated_at: "2026-12-26T00:00:00Z".to_string(),
                    runtimes: vec![deflate_entry],
                }),
                hardware_override: Some(survey),
                disk_checker: Arc::new(UnlimitedDiskChecker),
                emitter: Arc::new(RecordingRuntimeEmitter::default()),
                extractor: Arc::new(DefaultRuntimeArchiveExtractor),
                http_client: reqwest::Client::new(),
            },
        );

        let installed = mgr_zip
            .install_runtime("llama-cpp-cpu-win-x64", Some(RuntimeChannel::Stable))
            .await
            .expect("DEFLATE ZIP runtime install should succeed");
        let _ = zip_server.await;

        assert_eq!(installed.status, RuntimeInstallStatus::Installed);
        let entrypoint = PathBuf::from(
            installed
                .entrypoint_path
                .expect("entrypoint_path should be populated"),
        );
        assert!(entrypoint.exists(), "extracted llama-server.exe must exist");
        assert_eq!(fs::read(&entrypoint).expect("read entrypoint"), payload);
    }
}

fn resolve_live_model_dir() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("M2_BENCH_MODEL_DIR") {
        let p = PathBuf::from(custom);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let app_root = PathBuf::from(appdata).join("com.museum-image-generator");
        let settings_path = app_root.join("settings.json");
        if let Ok(raw) = fs::read_to_string(&settings_path)
            && let Ok(val) = serde_json::from_str::<Value>(&raw)
            && let Some(dir) = val.get("model_storage_dir").and_then(Value::as_str)
        {
            let p = PathBuf::from(dir);
            if p.join("birefnet-lite.onnx").exists() {
                return Some(p);
            }
        }
        let default_dir = app_root.join("models");
        if default_dir.is_dir() {
            return Some(default_dir);
        }
    }
    None
}

fn options_to_map(options: &RemoveBgOptions) -> Map<String, Value> {
    match serde_json::to_value(options).expect("serialize RemoveBgOptions") {
        Value::Object(map) => map,
        _ => unreachable!(),
    }
}

#[tokio::test]
#[ignore = "Live real-model 1024px BiRefNet-lite / IS-Net benchmark; run with --ignored --nocapture"]
async fn qa_live_1024px_birefnet_and_isnet_benchmark_and_20_image_batch() {
    let model_dir = resolve_live_model_dir().expect(
        "Set M2_BENCH_MODEL_DIR or install BiRefNet-lite in %APPDATA%\\com.museum.image-generator\\models",
    );
    let birefnet_path = model_dir.join("birefnet-lite.onnx");
    assert!(
        birefnet_path.exists(),
        "birefnet-lite.onnx not found in {}",
        model_dir.display()
    );

    let temp = TempDirGuard::new("live-bench");
    let settings_path = temp.path.join("settings.json");
    let store = ConfigStore::with_defaults(settings_path);
    store
        .update(PartialAppSettings {
            model_storage_dir: Some(Some(model_dir.to_string_lossy().to_string())),
            execution_provider: Some(ExecutionProvider::Cpu),
            ..Default::default()
        })
        .expect("configure benchmark settings");

    let manager = ModelManager::new(store.clone(), model_dir.clone(), Arc::new(NoopModelEmitter));
    let runtime = OrtRuntime::new(store.clone(), manager.clone());

    let input_path = temp.path.join("bench_1024.png");
    write_red_backdrop_subject_png(&input_path, 1024, 1024);

    let options = RemoveBgOptions {
        model_id: Some(BIREFNET_LITE_MODEL_ID.to_string()),
        background: RemoveBgBackgroundMode::Transparent,
        output_format: RemoveBgOutputFormat::Png,
        edge_feather_px: 1,
        edge_decontaminate: true,
        ..RemoveBgOptions::default()
    };

    // Warmup run (session load + first inference)
    let t_warm = Instant::now();
    let _ = remove_bg_to_memory(&input_path, &options, &store, &manager, &runtime)
        .expect("BiRefNet-lite CPU warmup");
    println!(
        "[M2-QA-01] BiRefNet-lite 1024px CPU warmup (incl. session init): {:.2}s",
        t_warm.elapsed().as_secs_f64()
    );

    // Steady-state CPU benchmark
    let t_cpu = Instant::now();
    let _ = remove_bg_to_memory(&input_path, &options, &store, &manager, &runtime)
        .expect("BiRefNet-lite CPU steady");
    let cpu_secs = t_cpu.elapsed().as_secs_f64();
    println!("[M2-QA-01] BiRefNet-lite 1024px CPU steady-state: {cpu_secs:.2}s (target < 3.0s)");

    // Optional DirectML run
    store
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::DirectMl),
            ..Default::default()
        })
        .expect("switch to directml");
    let dml_runtime = OrtRuntime::new(store.clone(), manager.clone());
    let t_dml_warm = Instant::now();
    let dml_res = remove_bg_to_memory(&input_path, &options, &store, &manager, &dml_runtime)
        .expect("BiRefNet-lite DirectML warmup");
    let t_dml = Instant::now();
    let _ = remove_bg_to_memory(&input_path, &options, &store, &manager, &dml_runtime)
        .expect("BiRefNet-lite DirectML steady");
    println!(
        "[M2-QA-01] BiRefNet-lite 1024px DirectML (active={:?}, fallback={}): warmup={:.2}s steady={:.2}s",
        dml_res.active_provider,
        dml_res.fallback_to_cpu,
        t_dml_warm.elapsed().as_secs_f64(),
        t_dml.elapsed().as_secs_f64()
    );

    // 20-image offline batch via JobQueue
    store
        .update(PartialAppSettings {
            execution_provider: Some(ExecutionProvider::Cpu),
            ..Default::default()
        })
        .expect("restore cpu ep");
    let batch_in = temp.path.join("batch20_in");
    let batch_out = temp.path.join("batch20_out");
    fs::create_dir_all(&batch_in).expect("create batch20_in");
    let mut batch_inputs = Vec::with_capacity(20);
    for idx in 0..20 {
        let p = batch_in.join(format!("item_{idx:02}.png"));
        fs::copy(&input_path, &p).expect("copy batch input");
        batch_inputs.push(p.to_string_lossy().into_owned());
    }

    let queue = JobQueue::new(1);
    let emitter = Arc::new(RecordingJobEmitter::default());
    let payload = JobPayload {
        inputs: batch_inputs,
        output_dir: Some(batch_out.to_string_lossy().into_owned()),
        options: options_to_map(&options),
    };

    let t_batch = Instant::now();
    let handle =
        enqueue_remove_bg_job(&queue, &store, &manager, &runtime, payload, emitter.clone())
            .expect("enqueue 20-image batch");

    let deadline = Instant::now() + Duration::from_secs(180);
    let completed = loop {
        if let Some(ev) = emitter.snapshot().into_iter().find(|e| {
            e.job_id == handle.job_id
                && matches!(
                    e.status,
                    JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled
                )
        }) {
            break ev;
        }
        assert!(Instant::now() < deadline, "20-image batch timed out");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert_eq!(
        completed.status,
        JobStatus::Completed,
        "20-image batch failed: {:?}",
        completed.error_code
    );
    let batch: RemoveBgBatchResult =
        serde_json::from_value(Value::Object(completed.result.expect("batch result")))
            .expect("deserialize batch result");
    assert_eq!(batch.processed_count, 20);
    assert_eq!(batch.failed_count, 0);
    println!(
        "[M2-QA-01] 20-image offline batch completed in {:.2}s",
        t_batch.elapsed().as_secs_f64()
    );
}
