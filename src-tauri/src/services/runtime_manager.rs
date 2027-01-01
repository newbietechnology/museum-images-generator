use crate::model::error::AppError;
use crate::model::provider::{ExecutionProvider, GpuVendor, HardwareSurvey};
use crate::model::runtime::{
    RUNTIME_DOWNLOAD_PROGRESS_EVENT, RuntimeBackendType, RuntimeChannel, RuntimeCompatibility,
    RuntimeDownloadProgressEvent, RuntimeDownloadStatus, RuntimeFormat, RuntimeInstallStatus,
    RuntimeManifest, RuntimeManifestEntry, RuntimeManifestSource, RuntimePackInfo,
    RuntimeUpdateInfo,
};
use crate::model::settings::AppSettings;
use crate::services::file_ops::write_bytes_atomically;
use crate::services::hardware::survey_hardware;
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::download::{
    DiskSpaceChecker, SystemDiskSpaceChecker, check_disk_space, compute_file_sha256,
};
use crate::services::model_manager::manifest::ALLOWED_LICENSES;
use reqwest::StatusCode;
use reqwest::header::RANGE;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Default subfolder name inside Tauri's `app_data_dir()` (`$APPDATA/runtimes/`).
pub const DEFAULT_RUNTIMES_SUBDIR: &str = "runtimes";

/// Embedded fallback runtime catalog compiled into the binary (`Tier 1`).
pub const EMBEDDED_RUNTIME_MANIFEST_JSON: &str =
    include_str!("../../resources/runtime_manifest.json");

/// Cached runtime manifest filename stored under `$APPDATA/runtimes/` (`Tier 2`).
pub const RUNTIME_MANIFEST_CACHE_FILENAME: &str = "manifest_cache.json";

/// Atomic local registry tracking installed runtime pack versions.
pub const INSTALLED_RUNTIMES_FILENAME: &str = "installed_runtimes.json";

/// Public unauthenticated raw GitHub URL for runtime manifest updates.
pub const PUBLIC_RUNTIME_MANIFEST_URL: &str = "https://raw.githubusercontent.com/newbietechnology/museum-images-generator/main/src-tauri/resources/runtime_manifest.json";

/// Maximum accepted remote runtime manifest response size (`2 MiB`).
pub const MAX_REMOTE_MANIFEST_BYTES: usize = 2 * 1024 * 1024;

/// Timeout applied to remote runtime manifest update checks.
pub const REMOTE_MANIFEST_TIMEOUT: Duration = Duration::from_secs(15);

const DOWNLOADS_SUBDIR: &str = ".downloads";
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(100);
const PROGRESS_EMIT_BYTES: u64 = 256 * 1024;
const ZIP_LOCAL_FILE_HEADER_SIG: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];

/// Resolved runtime manifest paired with the tier from which it was loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRuntimeManifest {
    pub manifest: RuntimeManifest,
    pub source: RuntimeManifestSource,
}

/// Persisted metadata for an installed runtime pack version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledRuntimeRecord {
    pub runtime_id: String,
    pub version: String,
    pub channel: RuntimeChannel,
    pub installed_dir: String,
    pub entrypoint_path: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct InstalledRuntimeRegistry {
    runtimes: BTreeMap<String, InstalledRuntimeRecord>,
}

/// Sink for `runtime://download-progress` events, decoupled from `AppHandle` for offline tests.
pub trait RuntimeDownloadEmitter: Send + Sync + 'static {
    fn emit_progress(&self, event: RuntimeDownloadProgressEvent);
}

/// Production emitter backed by Tauri's `runtime://download-progress` event channel.
pub struct TauriRuntimeDownloadEmitter {
    app: AppHandle,
}

impl TauriRuntimeDownloadEmitter {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl RuntimeDownloadEmitter for TauriRuntimeDownloadEmitter {
    fn emit_progress(&self, event: RuntimeDownloadProgressEvent) {
        let _ = self.app.emit(RUNTIME_DOWNLOAD_PROGRESS_EVENT, event);
    }
}

/// No-op emitter for headless contexts or tests that do not assert progress events.
pub struct NoopRuntimeDownloadEmitter;

impl RuntimeDownloadEmitter for NoopRuntimeDownloadEmitter {
    fn emit_progress(&self, _event: RuntimeDownloadProgressEvent) {}
}

/// Abstraction over post-SHA-256 runtime archive extraction so production and tests
/// strictly enforce verification before extraction.
pub trait RuntimeArchiveExtractor: Send + Sync + 'static {
    /// Extracts a SHA-256-verified artifact into `target_dir` and returns the resolved
    /// entrypoint binary path inside `target_dir`.
    fn extract(
        &self,
        verified_artifact: &Path,
        target_dir: &Path,
        entry: &RuntimeManifestEntry,
    ) -> Result<PathBuf, AppError>;
}

/// Zero-dependency extractor supporting stored ZIP archives (`method = 0`) and raw binary payloads
/// while rejecting ZIP path traversal (`..` / absolute paths).
pub struct DefaultRuntimeArchiveExtractor;

impl RuntimeArchiveExtractor for DefaultRuntimeArchiveExtractor {
    fn extract(
        &self,
        verified_artifact: &Path,
        target_dir: &Path,
        entry: &RuntimeManifestEntry,
    ) -> Result<PathBuf, AppError> {
        fs::create_dir_all(target_dir).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to create runtime staging directory '{}': {err}",
                target_dir.display()
            ))
        })?;

        let mut header = [0u8; 4];
        let mut file = File::open(verified_artifact).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to open verified runtime artifact '{}': {err}",
                verified_artifact.display()
            ))
        })?;
        let read_len = file.read(&mut header).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to inspect runtime artifact header '{}': {err}",
                verified_artifact.display()
            ))
        })?;
        drop(file);

        if read_len == 4 && header == ZIP_LOCAL_FILE_HEADER_SIG {
            extract_zip_archive(verified_artifact, target_dir)?;
            find_extracted_entrypoint(target_dir, &entry.entrypoint_binary).ok_or_else(|| {
                AppError::ErrValidation(format!(
                    "Extracted runtime pack '{}' is missing entrypoint '{}'",
                    entry.id, entry.entrypoint_binary
                ))
            })
        } else {
            let entrypoint = target_dir.join(&entry.entrypoint_binary);
            fs::copy(verified_artifact, &entrypoint).map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed to install verified runtime binary '{}': {err}",
                    entrypoint.display()
                ))
            })?;
            Ok(entrypoint)
        }
    }
}

/// RAII lease held by active `llama.cpp` VLM inference sessions so `delete_runtime`
/// and active runtime replacement cannot remove binaries in use.
pub struct RuntimeLease {
    runtime_id: String,
    leases: Arc<Mutex<HashMap<String, usize>>>,
}

impl RuntimeLease {
    /// Returns the leased runtime identifier.
    pub fn runtime_id(&self) -> &str {
        &self.runtime_id
    }
}

impl Drop for RuntimeLease {
    fn drop(&mut self) {
        let mut guard = self
            .leases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = guard.get_mut(&self.runtime_id) {
            if *count <= 1 {
                guard.remove(&self.runtime_id);
            } else {
                *count -= 1;
            }
        }
    }
}

#[derive(Clone)]
struct ActiveRuntimeDownload {
    token: CancellationToken,
    phase: RuntimeDownloadStatus,
}

struct ActiveRuntimeDownloadGuard {
    runtime_id: String,
    active_downloads: Arc<Mutex<HashMap<String, ActiveRuntimeDownload>>>,
}

impl Drop for ActiveRuntimeDownloadGuard {
    fn drop(&mut self) {
        let mut guard = self
            .active_downloads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.remove(&self.runtime_id);
    }
}

struct RuntimeManagerInner {
    runtimes_dir: PathBuf,
    manifest_override: Option<RuntimeManifest>,
    hardware_override: Option<HardwareSurvey>,
    disk_checker: Arc<dyn DiskSpaceChecker>,
    emitter: Arc<dyn RuntimeDownloadEmitter>,
    extractor: Arc<dyn RuntimeArchiveExtractor>,
    http_client: reqwest::Client,
    active_downloads: Arc<Mutex<HashMap<String, ActiveRuntimeDownload>>>,
    active_leases: Arc<Mutex<HashMap<String, usize>>>,
    registry_lock: Arc<Mutex<()>>,
    // Single shared GPU gate serializing VLM and SD subprocesses within <= 6 GB VRAM.
    vram_gate: Arc<tokio::sync::Mutex<()>>,
}

/// Shared platform service managing downloadable third-party `llama.cpp` runtime extension packs,
/// host hardware compatibility evaluation, resumable SHA-256-verified downloads, atomic versioned
/// installation under `$APPDATA/runtimes/<runtime_id>/<version>/`, and `Stable`/`Beta` update checks.
#[derive(Clone)]
pub struct RuntimeManager {
    inner: Arc<RuntimeManagerInner>,
}

/// Injected dependencies for constructing [`RuntimeManager`] in production or offline tests.
pub struct RuntimeManagerDependencies {
    pub manifest_override: Option<RuntimeManifest>,
    pub hardware_override: Option<HardwareSurvey>,
    pub disk_checker: Arc<dyn DiskSpaceChecker>,
    pub emitter: Arc<dyn RuntimeDownloadEmitter>,
    pub extractor: Arc<dyn RuntimeArchiveExtractor>,
    pub http_client: reqwest::Client,
}

impl RuntimeManager {
    /// Creates a production `RuntimeManager` backed by `$APPDATA/runtimes/`.
    pub fn new(runtimes_dir: PathBuf, emitter: Arc<dyn RuntimeDownloadEmitter>) -> Self {
        Self::with_dependencies(
            runtimes_dir,
            RuntimeManagerDependencies {
                manifest_override: None,
                hardware_override: None,
                disk_checker: Arc::new(SystemDiskSpaceChecker),
                emitter,
                extractor: Arc::new(DefaultRuntimeArchiveExtractor),
                http_client: reqwest::Client::new(),
            },
        )
    }

    /// Creates a `RuntimeManager` with injected dependencies for deterministic offline testing.
    pub fn with_dependencies(runtimes_dir: PathBuf, deps: RuntimeManagerDependencies) -> Self {
        Self {
            inner: Arc::new(RuntimeManagerInner {
                runtimes_dir,
                manifest_override: deps.manifest_override,
                hardware_override: deps.hardware_override,
                disk_checker: deps.disk_checker,
                emitter: deps.emitter,
                extractor: deps.extractor,
                http_client: deps.http_client,
                active_downloads: Arc::new(Mutex::new(HashMap::new())),
                active_leases: Arc::new(Mutex::new(HashMap::new())),
                registry_lock: Arc::new(Mutex::new(())),
                vram_gate: Arc::new(tokio::sync::Mutex::new(())),
            }),
        }
    }

    /// Returns the shared GPU VRAM serialization gate shared by `vlm_runtime`
    /// and `sd_runtime` so concurrent jobs never stack GPU runtimes above `6 GB` VRAM.
    pub fn vram_gate(&self) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(&self.inner.vram_gate)
    }

    /// Returns the root directory storing runtime extension packs (`$APPDATA/runtimes/`).
    pub fn runtimes_dir(&self) -> &Path {
        &self.inner.runtimes_dir
    }

    /// Returns the host hardware survey (live probe or injected test snapshot).
    pub fn hardware_survey(&self) -> HardwareSurvey {
        self.inner
            .hardware_override
            .clone()
            .unwrap_or_else(survey_hardware)
    }

    /// Resolves the effective runtime manifest (override -> cache if newer -> embedded fallback).
    pub fn load_effective_manifest(&self) -> Result<ResolvedRuntimeManifest, AppError> {
        if let Some(manifest) = &self.inner.manifest_override {
            validate_runtime_manifest(manifest)?;
            return Ok(ResolvedRuntimeManifest {
                manifest: manifest.clone(),
                source: RuntimeManifestSource::Embedded,
            });
        }
        load_effective_runtime_manifest(&self.inner.runtimes_dir)
    }

    /// Lists all runtime packs for `channel` (defaults to `Stable`), enriched with hardware
    /// compatibility, installed version, lifecycle status, and active-runtime flag.
    pub fn list_runtimes(
        &self,
        channel: Option<RuntimeChannel>,
        active_runtime_id: Option<&str>,
    ) -> Result<Vec<RuntimePackInfo>, AppError> {
        let mut active_map = std::collections::BTreeMap::new();
        if let Some(id) = active_runtime_id {
            active_map.insert(RuntimeFormat::Gguf.as_str().to_string(), id.to_string());
        }
        self.list_runtimes_with_active_map(channel, &active_map)
    }

    /// Lists all runtime packs for `channel` (defaults to `Stable`), resolving each pack's
    /// `is_active` flag against its own `format` key in `active_runtimes`.
    pub fn list_runtimes_with_active_map(
        &self,
        channel: Option<RuntimeChannel>,
        active_runtimes: &std::collections::BTreeMap<String, String>,
    ) -> Result<Vec<RuntimePackInfo>, AppError> {
        let target_channel = channel.unwrap_or(RuntimeChannel::Stable);
        let resolved = self.load_effective_manifest()?;
        let survey = self.hardware_survey();
        let installed = self.load_installed_registry()?;
        let active_downloads = self
            .inner
            .active_downloads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();

        let mut results = Vec::new();
        for entry in resolved
            .manifest
            .runtimes
            .iter()
            .filter(|item| item.channel == target_channel)
        {
            let active_for_format = active_runtimes
                .get(entry.format.as_str())
                .map(String::as_str);
            results.push(build_runtime_pack_info(
                entry,
                &survey,
                installed.runtimes.get(&entry.id),
                active_downloads.get(&entry.id).map(|dl| dl.phase),
                active_for_format,
            ));
        }

        Ok(results)
    }

    /// Resolves the active installed, compatible runtime pack for `format` driven strictly by
    /// **Settings → Runtime** (`settings.active_runtimes` + `settings.runtime_update_channel`),
    /// independent of ONNX Runtime's `settings.execution_provider`.
    ///
    /// Priority: explicitly active (`is_active`) installed compatible pack for `format` →
    /// hardware-recommended GPU pack (`CUDA` NVIDIA ≥ 4 GB → `ROCm` AMD ≥ 4 GB → `Vulkan` ≥ 2 GB)
    /// → installed `Vulkan` pack → installed `CPU` pack.
    pub fn resolve_active_runtime(
        &self,
        format: RuntimeFormat,
        settings: &AppSettings,
    ) -> Result<ResolvedRuntimeSelection, AppError> {
        let survey = self.hardware_survey();
        let recommended_backend = recommend_runtime_backend(&survey, ExecutionProvider::Auto);
        let mut packs = self.list_runtimes_with_active_map(
            Some(settings.runtime_update_channel),
            &settings.active_runtimes,
        )?;

        let filter_installed = |list: Vec<RuntimePackInfo>| -> Vec<RuntimePackInfo> {
            list.into_iter()
                .filter(|pack| {
                    pack.format == format
                        && pack.compatibility == RuntimeCompatibility::Compatible
                        && matches!(
                            pack.status,
                            RuntimeInstallStatus::Installed | RuntimeInstallStatus::UpdateAvailable
                        )
                        && pack.entrypoint_path.is_some()
                })
                .collect()
        };

        let mut installed_compatible = filter_installed(packs);
        if installed_compatible.is_empty()
            && settings.runtime_update_channel != RuntimeChannel::Stable
        {
            packs = self.list_runtimes_with_active_map(
                Some(RuntimeChannel::Stable),
                &settings.active_runtimes,
            )?;
            installed_compatible = filter_installed(packs);
        }

        // On Windows AMD GPUs, prefer self-contained Vulkan over ROCm for stable-diffusion.cpp
        // auto-ranking unless the ROCm pack includes the full HIP/ROCm runtime DLLs.
        let prefer_vulkan_over_rocm = cfg!(windows)
            && format == RuntimeFormat::StableDiffusion
            && recommended_backend == RuntimeBackendType::Rocm
            && !installed_compatible.iter().any(|pack| {
                pack.backend_type == RuntimeBackendType::Rocm
                    && pack.installed_path.as_deref().is_some_and(|dir| {
                        let root = Path::new(dir);
                        root.join("rocblas.dll").is_file() || root.join("hipblas.dll").is_file()
                    })
            });
        let effective_recommended = if prefer_vulkan_over_rocm {
            RuntimeBackendType::Vulkan
        } else {
            recommended_backend
        };

        let selected = installed_compatible
            .iter()
            .find(|pack| pack.is_active)
            .or_else(|| {
                installed_compatible
                    .iter()
                    .find(|pack| pack.backend_type == effective_recommended)
            })
            .or_else(|| {
                installed_compatible
                    .iter()
                    .find(|pack| pack.backend_type == RuntimeBackendType::Vulkan)
            })
            .or_else(|| {
                installed_compatible
                    .iter()
                    .find(|pack| pack.backend_type != RuntimeBackendType::Cpu)
            })
            .or_else(|| {
                installed_compatible
                    .iter()
                    .find(|pack| pack.backend_type == RuntimeBackendType::Cpu)
            })
            .cloned()
            .ok_or_else(|| AppError::ErrModelMissing(format!("{}-runtime", format.as_str())))?;

        let fallback_to_cpu = selected.backend_type == RuntimeBackendType::Cpu
            && !selected.is_active
            && recommended_backend != RuntimeBackendType::Cpu;

        Ok(ResolvedRuntimeSelection {
            pack: selected,
            recommended_backend,
            fallback_to_cpu,
        })
    }

    /// Resolves an installed, compatible runtime pack matching `(format, backend_type)` for
    /// `channel` (falling back to `Stable` when `channel != Stable`).
    pub fn resolve_backend_fallback_runtime(
        &self,
        format: RuntimeFormat,
        backend_type: RuntimeBackendType,
        channel: RuntimeChannel,
    ) -> Result<RuntimePackInfo, AppError> {
        let find_pack = |ch: RuntimeChannel| -> Result<Option<RuntimePackInfo>, AppError> {
            let packs = self.list_runtimes(Some(ch), None)?;
            Ok(packs.into_iter().find(|pack| {
                pack.format == format
                    && pack.backend_type == backend_type
                    && pack.compatibility == RuntimeCompatibility::Compatible
                    && matches!(
                        pack.status,
                        RuntimeInstallStatus::Installed | RuntimeInstallStatus::UpdateAvailable
                    )
                    && pack.entrypoint_path.is_some()
            }))
        };

        if let Some(pack) = find_pack(channel)? {
            return Ok(pack);
        }
        if channel != RuntimeChannel::Stable
            && let Some(pack) = find_pack(RuntimeChannel::Stable)?
        {
            return Ok(pack);
        }
        Err(AppError::ErrModelMissing(format!(
            "{}-{}-runtime",
            format.as_str(),
            backend_type.as_str()
        )))
    }

    /// Resolves an installed, compatible CPU runtime pack for `format` and `channel` for
    /// GPU-to-CPU fallback without coupling to ONNX `settings.execution_provider`.
    pub fn resolve_cpu_fallback_runtime(
        &self,
        format: RuntimeFormat,
        channel: RuntimeChannel,
    ) -> Result<RuntimePackInfo, AppError> {
        self.resolve_backend_fallback_runtime(format, RuntimeBackendType::Cpu, channel)
    }

    /// Returns the active installed record for `runtime_id`, if present and verified on disk.
    pub fn get_installed_runtime(
        &self,
        runtime_id: &str,
    ) -> Result<Option<InstalledRuntimeRecord>, AppError> {
        let registry = self.load_installed_registry()?;
        Ok(registry
            .runtimes
            .get(runtime_id)
            .filter(|rec| Path::new(&rec.entrypoint_path).is_file())
            .cloned())
    }

    /// Acquires an RAII lease preventing removal or replacement while a job uses `runtime_id`.
    pub fn acquire_lease(&self, runtime_id: &str) -> Result<RuntimeLease, AppError> {
        let installed = self.get_installed_runtime(runtime_id)?;
        if installed.is_none() {
            return Err(AppError::ErrModelMissing(runtime_id.to_string()));
        }

        let mut guard = self
            .inner
            .active_leases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard.entry(runtime_id.to_string()).or_insert(0) += 1;

        Ok(RuntimeLease {
            runtime_id: runtime_id.to_string(),
            leases: Arc::clone(&self.inner.active_leases),
        })
    }

    /// Cancels an active download for `runtime_id`, preserving its `.part` file for resume.
    pub fn cancel_download(&self, runtime_id: &str) -> bool {
        let guard = self
            .inner
            .active_downloads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(active) = guard.get(runtime_id) {
            active.token.cancel();
            true
        } else {
            false
        }
    }

    /// Downloads, verifies SHA-256, extracts, and atomically installs the runtime pack
    /// matching `(runtime_id, channel)`.
    ///
    /// Guarantees:
    /// - Rejects incompatible packs unless host satisfies CPU SIMD & GPU vendor checks.
    /// - Blocks replacing a runtime currently held by an active `RuntimeLease`.
    /// - Checks `< 1.2x` remaining disk space before starting transfer (`ErrDiskSpace`).
    /// - Streams resumably to `.part` with HTTP `Range` support.
    /// - Verifies SHA-256 **before** extraction; deletes `.part` immediately on mismatch (`ErrModelChecksum`).
    pub async fn install_runtime(
        &self,
        runtime_id: &str,
        channel: Option<RuntimeChannel>,
    ) -> Result<RuntimePackInfo, AppError> {
        let target_channel = channel.unwrap_or(RuntimeChannel::Stable);
        let resolved = self.load_effective_manifest()?;
        let entry = resolved
            .manifest
            .runtimes
            .into_iter()
            .find(|item| item.id == runtime_id && item.channel == target_channel)
            .ok_or_else(|| {
                AppError::ErrValidation(format!(
                    "Unknown runtime pack '{}' for channel '{}'",
                    runtime_id,
                    target_channel.as_str()
                ))
            })?;

        let survey = self.hardware_survey();
        let (compat, reason) = evaluate_runtime_compatibility(&entry, &survey);
        if compat == RuntimeCompatibility::NonCompatible {
            return Err(AppError::ErrValidation(format!(
                "Runtime '{}' is not compatible with this host: {}",
                entry.id,
                reason.unwrap_or_else(|| "unsupported hardware".to_string())
            )));
        }

        self.ensure_not_leased(&entry.id)?;

        let token = CancellationToken::new();
        {
            let mut active = self
                .inner
                .active_downloads
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if active.contains_key(&entry.id) {
                return Err(AppError::ErrValidation(format!(
                    "Runtime '{}' is already downloading",
                    entry.id
                )));
            }
            active.insert(
                entry.id.clone(),
                ActiveRuntimeDownload {
                    token: token.clone(),
                    phase: RuntimeDownloadStatus::Downloading,
                },
            );
        }

        let _download_guard = ActiveRuntimeDownloadGuard {
            runtime_id: entry.id.clone(),
            active_downloads: Arc::clone(&self.inner.active_downloads),
        };

        let downloads_dir = self.inner.runtimes_dir.join(DOWNLOADS_SUBDIR);
        let active_ref = Arc::clone(&self.inner.active_downloads);
        let runtime_id_for_phase = entry.id.clone();

        let verified_part = download_and_verify_runtime(
            &self.inner.http_client,
            &entry,
            &downloads_dir,
            self.inner.disk_checker.as_ref(),
            &self.inner.emitter,
            token.clone(),
            &move |phase| {
                let mut guard = active_ref
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(state) = guard.get_mut(&runtime_id_for_phase) {
                    state.phase = phase;
                }
            },
        )
        .await?;

        if token.is_cancelled() {
            emit_cancelled(&self.inner.emitter, &entry, entry.size_bytes);
            return Err(AppError::ErrCancelled);
        }

        {
            let mut guard = self
                .inner
                .active_downloads
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(state) = guard.get_mut(&entry.id) {
                state.phase = RuntimeDownloadStatus::Extracting;
            }
        }
        self.inner
            .emitter
            .emit_progress(RuntimeDownloadProgressEvent {
                runtime_id: entry.id.clone(),
                version: entry.version.clone(),
                status: RuntimeDownloadStatus::Extracting,
                bytes_downloaded: entry.size_bytes,
                total_bytes: entry.size_bytes,
                speed_bps: 0,
                error_code: None,
            });

        let runtime_root = self.inner.runtimes_dir.join(&entry.id);
        let staging_dir =
            runtime_root.join(format!(".staging-{}-{}", entry.version, Uuid::new_v4()));
        let version_dir = runtime_root.join(&entry.version);

        let extracted_entrypoint = self
            .inner
            .extractor
            .extract(&verified_part, &staging_dir, &entry)
            .inspect_err(|err| {
                let _ = fs::remove_dir_all(&staging_dir);
                emit_failed(&self.inner.emitter, &entry, entry.size_bytes, err);
            })?;

        let relative_entrypoint = extracted_entrypoint
            .strip_prefix(&staging_dir)
            .unwrap_or_else(|_| Path::new(&entry.entrypoint_binary))
            .to_path_buf();

        if let Err(err) = self.promote_staged_runtime(&entry, &staging_dir, &version_dir) {
            let _ = fs::remove_dir_all(&staging_dir);
            emit_failed(&self.inner.emitter, &entry, entry.size_bytes, &err);
            return Err(err);
        }

        let _ = fs::remove_file(&verified_part);

        let final_entrypoint = version_dir.join(relative_entrypoint);
        let record = InstalledRuntimeRecord {
            runtime_id: entry.id.clone(),
            version: entry.version.clone(),
            channel: entry.channel,
            installed_dir: version_dir.to_string_lossy().to_string(),
            entrypoint_path: final_entrypoint.to_string_lossy().to_string(),
            sha256: entry.sha256.to_ascii_lowercase(),
            size_bytes: entry.size_bytes,
        };

        self.save_installed_record(record.clone())
            .inspect_err(|err| {
                emit_failed(&self.inner.emitter, &entry, entry.size_bytes, err);
            })?;

        self.inner
            .emitter
            .emit_progress(RuntimeDownloadProgressEvent {
                runtime_id: entry.id.clone(),
                version: entry.version.clone(),
                status: RuntimeDownloadStatus::Completed,
                bytes_downloaded: entry.size_bytes,
                total_bytes: entry.size_bytes,
                speed_bps: 0,
                error_code: None,
            });

        Ok(build_runtime_pack_info(
            &entry,
            &survey,
            Some(&record),
            None,
            None,
        ))
    }

    /// Removes an installed runtime pack from disk and the local registry.
    /// Refuses removal when a `RuntimeLease` is currently held by an active job.
    pub fn delete_runtime(&self, runtime_id: &str) -> Result<(), AppError> {
        self.ensure_not_leased(runtime_id)?;

        {
            let active = self
                .inner
                .active_downloads
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if active.contains_key(runtime_id) {
                return Err(AppError::ErrValidation(format!(
                    "Cannot delete runtime '{runtime_id}' while download is in progress"
                )));
            }
        }

        let _guard = self
            .inner
            .registry_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut registry = self.load_installed_registry_unlocked()?;
        let removed = registry.runtimes.remove(runtime_id);
        if removed.is_none() {
            return Err(AppError::ErrModelMissing(runtime_id.to_string()));
        }

        let runtime_root = self.inner.runtimes_dir.join(runtime_id);
        if runtime_root.exists() {
            fs::remove_dir_all(&runtime_root).map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed to delete runtime directory '{}': {err}",
                    runtime_root.display()
                ))
            })?;
        }

        self.persist_installed_registry_unlocked(&registry)?;
        Ok(())
    }

    /// Checks available updates for `channel` (`Stable` / `Beta`).
    ///
    /// When `remote_manifest_url` is `Some`, attempts to fetch & validate the remote manifest
    /// and promotes it to `$APPDATA/runtimes/manifest_cache.json` if its `manifest_version`
    /// is strictly newer. If offline or unreachable when `remote_manifest_url` is `None`,
    /// evaluates against the local effective manifest.
    pub async fn check_updates(
        &self,
        channel: RuntimeChannel,
        remote_manifest_url: Option<&str>,
    ) -> Result<Vec<RuntimeUpdateInfo>, AppError> {
        if let Some(url) = remote_manifest_url {
            self.sync_remote_manifest_from(url).await?;
        }

        let resolved = self.load_effective_manifest()?;
        let survey = self.hardware_survey();
        let installed = self.load_installed_registry()?;

        let mut updates = Vec::new();
        for entry in resolved
            .manifest
            .runtimes
            .iter()
            .filter(|item| item.channel == channel)
        {
            let installed_version = installed
                .runtimes
                .get(&entry.id)
                .filter(|rec| Path::new(&rec.entrypoint_path).is_file())
                .map(|rec| rec.version.clone());
            let update_available = match &installed_version {
                Some(current) => current != &entry.version,
                None => false,
            };
            let (compatibility, _) = evaluate_runtime_compatibility(entry, &survey);

            updates.push(RuntimeUpdateInfo {
                runtime_id: entry.id.clone(),
                name: entry.name.clone(),
                backend_type: entry.backend_type,
                channel: entry.channel,
                installed_version,
                latest_version: entry.version.clone(),
                update_available,
                release_notes: entry.release_notes.clone(),
                size_bytes: entry.size_bytes,
                compatibility,
            });
        }

        Ok(updates)
    }

    /// Fetches and validates a remote runtime manifest from `url`, promoting it atomically
    /// into `$APPDATA/runtimes/manifest_cache.json` when `manifest_version` increases.
    pub async fn sync_remote_manifest_from(
        &self,
        url: &str,
    ) -> Result<ResolvedRuntimeManifest, AppError> {
        let current = self.load_effective_manifest()?;

        let response = self
            .inner
            .http_client
            .get(url)
            .timeout(REMOTE_MANIFEST_TIMEOUT)
            .send()
            .await
            .map_err(|_| AppError::ErrNetworkOffline)?;

        if !response.status().is_success() {
            return Err(AppError::ErrValidation(format!(
                "Remote runtime manifest fetch failed with HTTP {}",
                response.status()
            )));
        }

        if let Some(len) = response.content_length()
            && len as usize > MAX_REMOTE_MANIFEST_BYTES
        {
            return Err(AppError::ErrValidation(
                "Remote runtime manifest exceeds 2 MiB safety cap".to_string(),
            ));
        }

        let bytes = response
            .bytes()
            .await
            .map_err(|_| AppError::ErrNetworkOffline)?;
        if bytes.len() > MAX_REMOTE_MANIFEST_BYTES {
            return Err(AppError::ErrValidation(
                "Remote runtime manifest exceeds 2 MiB safety cap".to_string(),
            ));
        }

        let raw = std::str::from_utf8(&bytes).map_err(|err| {
            AppError::ErrValidation(format!("Remote runtime manifest is not valid UTF-8: {err}"))
        })?;
        let remote_manifest = parse_and_validate_runtime_manifest(raw)?;

        if remote_manifest.manifest_version > current.manifest.manifest_version {
            write_runtime_manifest_cache(&self.inner.runtimes_dir, &remote_manifest)?;
            Ok(ResolvedRuntimeManifest {
                manifest: remote_manifest,
                source: RuntimeManifestSource::Remote,
            })
        } else {
            Ok(current)
        }
    }

    fn ensure_not_leased(&self, runtime_id: &str) -> Result<(), AppError> {
        let leases = self
            .inner
            .active_leases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if leases.get(runtime_id).copied().unwrap_or(0) > 0 {
            return Err(AppError::ErrValidation(format!(
                "Runtime '{runtime_id}' is currently in use by an active job"
            )));
        }
        Ok(())
    }

    fn promote_staged_runtime(
        &self,
        entry: &RuntimeManifestEntry,
        staging_dir: &Path,
        version_dir: &Path,
    ) -> Result<(), AppError> {
        self.ensure_not_leased(&entry.id)?;

        if version_dir.exists() {
            fs::remove_dir_all(version_dir).map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed to replace existing runtime version directory '{}': {err}",
                    version_dir.display()
                ))
            })?;
        }

        fs::rename(staging_dir, version_dir).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to promote staged runtime '{}' to '{}': {err}",
                staging_dir.display(),
                version_dir.display()
            ))
        })?;

        Ok(())
    }

    fn load_installed_registry(&self) -> Result<InstalledRuntimeRegistry, AppError> {
        let _guard = self
            .inner
            .registry_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.load_installed_registry_unlocked()
    }

    fn load_installed_registry_unlocked(&self) -> Result<InstalledRuntimeRegistry, AppError> {
        let path = self.inner.runtimes_dir.join(INSTALLED_RUNTIMES_FILENAME);
        match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw).map_err(|err| {
                AppError::ErrValidation(format!(
                    "Invalid installed runtimes registry '{}': {err}",
                    path.display()
                ))
            }),
            Err(err) if err.kind() == ErrorKind::NotFound => {
                Ok(InstalledRuntimeRegistry::default())
            }
            Err(err) => Err(AppError::ErrOutputNotWritable(format!(
                "Failed to read installed runtimes registry '{}': {err}",
                path.display()
            ))),
        }
    }

    fn save_installed_record(&self, record: InstalledRuntimeRecord) -> Result<(), AppError> {
        let _guard = self
            .inner
            .registry_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut registry = self.load_installed_registry_unlocked()?;
        registry.runtimes.insert(record.runtime_id.clone(), record);
        self.persist_installed_registry_unlocked(&registry)
    }

    fn persist_installed_registry_unlocked(
        &self,
        registry: &InstalledRuntimeRegistry,
    ) -> Result<(), AppError> {
        fs::create_dir_all(&self.inner.runtimes_dir).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to create runtimes directory '{}': {err}",
                self.inner.runtimes_dir.display()
            ))
        })?;
        let target = self.inner.runtimes_dir.join(INSTALLED_RUNTIMES_FILENAME);
        let mut bytes = serde_json::to_vec_pretty(registry).map_err(|err| {
            AppError::ErrValidation(format!("Failed to serialize runtime registry: {err}"))
        })?;
        bytes.push(b'\n');
        write_bytes_atomically(&target, &bytes)
    }
}

/// Outcome of resolving the optimal installed runtime pack for a model format and compute mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRuntimeSelection {
    pub pack: RuntimePackInfo,
    pub recommended_backend: RuntimeBackendType,
    pub fallback_to_cpu: bool,
}

/// Recommends the optimal `llama.cpp` backend (`CUDA` / `ROCm` / `Vulkan` / `CPU`) for the
/// detected host hardware while respecting the user's configured `execution_provider`.
pub fn recommend_runtime_backend(
    survey: &HardwareSurvey,
    execution_provider: ExecutionProvider,
) -> RuntimeBackendType {
    if execution_provider == ExecutionProvider::Cpu {
        return RuntimeBackendType::Cpu;
    }

    let hw_gpus: Vec<_> = survey
        .gpus
        .iter()
        .filter(|gpu| gpu.hardware_accelerated)
        .collect();

    if hw_gpus
        .iter()
        .any(|gpu| gpu.vendor == GpuVendor::Nvidia && gpu.vram_mb.unwrap_or(u64::MAX) >= 4096)
    {
        return RuntimeBackendType::Cuda;
    }
    if hw_gpus
        .iter()
        .any(|gpu| gpu.vendor == GpuVendor::Amd && gpu.vram_mb.unwrap_or(u64::MAX) >= 4096)
    {
        return RuntimeBackendType::Rocm;
    }
    if hw_gpus
        .iter()
        .any(|gpu| gpu.vram_mb.unwrap_or(u64::MAX) >= 2048)
    {
        return RuntimeBackendType::Vulkan;
    }

    RuntimeBackendType::Cpu
}

/// Evaluates whether `entry` is compatible with the surveyed host CPU and GPUs (`FR-SET-08`, `FR-SET-09`).
pub fn evaluate_runtime_compatibility(
    entry: &RuntimeManifestEntry,
    survey: &HardwareSurvey,
) -> (RuntimeCompatibility, Option<String>) {
    if !survey.cpu.compatible {
        return (
            RuntimeCompatibility::NonCompatible,
            Some(format!(
                "Host CPU architecture '{}' is not supported",
                survey.cpu.arch
            )),
        );
    }

    for required in &entry.required_simd {
        let has_feature = survey
            .cpu
            .simd_features
            .iter()
            .any(|feat| feat.eq_ignore_ascii_case(required));
        if !has_feature {
            return (
                RuntimeCompatibility::NonCompatible,
                Some(format!(
                    "Host CPU is missing required SIMD feature '{required}'"
                )),
            );
        }
    }

    match entry.backend_type {
        RuntimeBackendType::Cpu => (RuntimeCompatibility::Compatible, None),
        RuntimeBackendType::Cuda => {
            let matching_gpus: Vec<_> = survey
                .gpus
                .iter()
                .filter(|gpu| gpu.hardware_accelerated && gpu.vendor == GpuVendor::Nvidia)
                .collect();
            check_gpu_vram_requirement("NVIDIA CUDA", &matching_gpus, entry.min_vram_mb)
        }
        RuntimeBackendType::Rocm => {
            let matching_gpus: Vec<_> = survey
                .gpus
                .iter()
                .filter(|gpu| gpu.hardware_accelerated && gpu.vendor == GpuVendor::Amd)
                .collect();
            check_gpu_vram_requirement("AMD ROCm", &matching_gpus, entry.min_vram_mb)
        }
        RuntimeBackendType::Vulkan => {
            let matching_gpus: Vec<_> = survey
                .gpus
                .iter()
                .filter(|gpu| gpu.hardware_accelerated)
                .collect();
            check_gpu_vram_requirement("Vulkan GPU", &matching_gpus, entry.min_vram_mb)
        }
    }
}

fn check_gpu_vram_requirement(
    label: &str,
    matching_gpus: &[&crate::model::provider::GpuInfo],
    min_vram_mb: u64,
) -> (RuntimeCompatibility, Option<String>) {
    if matching_gpus.is_empty() {
        return (
            RuntimeCompatibility::NonCompatible,
            Some(format!("No compatible {label} adapter detected")),
        );
    }

    if min_vram_mb > 0 {
        let known_max_vram = matching_gpus.iter().filter_map(|gpu| gpu.vram_mb).max();
        if let Some(vram) = known_max_vram
            && vram < min_vram_mb
        {
            return (
                RuntimeCompatibility::NonCompatible,
                Some(format!(
                    "{label} requires at least {min_vram_mb} MB VRAM (detected {vram} MB)"
                )),
            );
        }
    }

    (RuntimeCompatibility::Compatible, None)
}

fn build_runtime_pack_info(
    entry: &RuntimeManifestEntry,
    survey: &HardwareSurvey,
    installed: Option<&InstalledRuntimeRecord>,
    active_download_phase: Option<RuntimeDownloadStatus>,
    active_runtime_id: Option<&str>,
) -> RuntimePackInfo {
    let (compatibility, compatibility_reason) = evaluate_runtime_compatibility(entry, survey);
    let verified_installed = installed.filter(|rec| Path::new(&rec.entrypoint_path).is_file());

    let status = if let Some(phase) = active_download_phase {
        match phase {
            RuntimeDownloadStatus::Verifying => RuntimeInstallStatus::Verifying,
            RuntimeDownloadStatus::Extracting => RuntimeInstallStatus::Extracting,
            _ => RuntimeInstallStatus::Downloading,
        }
    } else if let Some(rec) = verified_installed {
        if rec.version == entry.version {
            RuntimeInstallStatus::Installed
        } else {
            RuntimeInstallStatus::UpdateAvailable
        }
    } else {
        RuntimeInstallStatus::NotInstalled
    };

    RuntimePackInfo {
        id: entry.id.clone(),
        name: entry.name.clone(),
        format: entry.format,
        backend_type: entry.backend_type,
        channel: entry.channel,
        version: entry.version.clone(),
        installed_version: verified_installed.map(|rec| rec.version.clone()),
        description: entry.description.clone(),
        release_notes: entry.release_notes.clone(),
        compatibility,
        compatibility_reason,
        status,
        size_bytes: entry.size_bytes,
        license: entry.license.clone(),
        installed_path: verified_installed.map(|rec| rec.installed_dir.clone()),
        entrypoint_path: verified_installed.map(|rec| rec.entrypoint_path.clone()),
        is_active: active_runtime_id == Some(entry.id.as_str()) && verified_installed.is_some(),
    }
}

/// Parses and validates a runtime manifest JSON payload against schema, SHA-256, path safety,
/// and OSI-permissive license rules.
pub fn parse_and_validate_runtime_manifest(raw: &str) -> Result<RuntimeManifest, AppError> {
    let manifest: RuntimeManifest = serde_json::from_str(raw)
        .map_err(|err| AppError::ErrValidation(format!("Invalid runtime manifest JSON: {err}")))?;
    validate_runtime_manifest(&manifest)?;
    Ok(manifest)
}

/// Loads and validates the compiled-in embedded runtime manifest (`Tier 1`).
pub fn load_embedded_runtime_manifest() -> Result<RuntimeManifest, AppError> {
    parse_and_validate_runtime_manifest(EMBEDDED_RUNTIME_MANIFEST_JSON)
}

/// Resolves the effective runtime manifest from embedded fallback + local cache (`Tier 2`).
pub fn load_effective_runtime_manifest(
    runtimes_dir: &Path,
) -> Result<ResolvedRuntimeManifest, AppError> {
    let embedded = load_embedded_runtime_manifest()?;
    let cache_path = runtimes_dir.join(RUNTIME_MANIFEST_CACHE_FILENAME);

    match fs::read_to_string(&cache_path) {
        Ok(raw) => match parse_and_validate_runtime_manifest(&raw) {
            Ok(cached) if cached.manifest_version > embedded.manifest_version => {
                Ok(ResolvedRuntimeManifest {
                    manifest: cached,
                    source: RuntimeManifestSource::Cache,
                })
            }
            Ok(_) => Ok(ResolvedRuntimeManifest {
                manifest: embedded,
                source: RuntimeManifestSource::Embedded,
            }),
            Err(err) => {
                log_backend(
                    LogLevel::Warn,
                    "services::runtime_manager",
                    None,
                    &format!(
                        "Ignoring invalid cached runtime manifest '{}': {err}",
                        cache_path.display()
                    ),
                );
                Ok(ResolvedRuntimeManifest {
                    manifest: embedded,
                    source: RuntimeManifestSource::Embedded,
                })
            }
        },
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(ResolvedRuntimeManifest {
            manifest: embedded,
            source: RuntimeManifestSource::Embedded,
        }),
        Err(err) => {
            log_backend(
                LogLevel::Warn,
                "services::runtime_manager",
                None,
                &format!(
                    "Failed to read cached runtime manifest '{}': {err}",
                    cache_path.display()
                ),
            );
            Ok(ResolvedRuntimeManifest {
                manifest: embedded,
                source: RuntimeManifestSource::Embedded,
            })
        }
    }
}

/// Validates and atomically writes `manifest` to `<runtimes_dir>/manifest_cache.json`.
pub fn write_runtime_manifest_cache(
    runtimes_dir: &Path,
    manifest: &RuntimeManifest,
) -> Result<PathBuf, AppError> {
    validate_runtime_manifest(manifest)?;
    fs::create_dir_all(runtimes_dir).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to create runtimes directory '{}': {err}",
            runtimes_dir.display()
        ))
    })?;
    let target = runtimes_dir.join(RUNTIME_MANIFEST_CACHE_FILENAME);
    let mut bytes = serde_json::to_vec_pretty(manifest).map_err(|err| {
        AppError::ErrValidation(format!("Failed to serialize runtime manifest: {err}"))
    })?;
    bytes.push(b'\n');
    write_bytes_atomically(&target, &bytes)?;
    Ok(target)
}

/// Validates all invariants on a `RuntimeManifest`.
pub fn validate_runtime_manifest(manifest: &RuntimeManifest) -> Result<(), AppError> {
    if manifest.manifest_version == 0 {
        return Err(AppError::ErrValidation(
            "Runtime manifest version must be >= 1".to_string(),
        ));
    }
    if manifest.updated_at.trim().is_empty() {
        return Err(AppError::ErrValidation(
            "Runtime manifest updated_at must not be empty".to_string(),
        ));
    }
    if manifest.runtimes.is_empty() {
        return Err(AppError::ErrValidation(
            "Runtime manifest must contain at least one runtime entry".to_string(),
        ));
    }

    let mut seen = HashSet::new();
    for entry in &manifest.runtimes {
        validate_safe_segment("runtime id", &entry.id)?;
        validate_safe_segment("runtime version", &entry.version)?;
        validate_safe_segment("entrypoint_binary", &entry.entrypoint_binary)?;

        if !seen.insert((entry.id.clone(), entry.channel)) {
            return Err(AppError::ErrValidation(format!(
                "Duplicate runtime entry '{}' for channel '{}'",
                entry.id,
                entry.channel.as_str()
            )));
        }

        if entry.name.trim().is_empty() {
            return Err(AppError::ErrValidation(format!(
                "Runtime '{}' must have a non-empty name",
                entry.id
            )));
        }
        if entry.size_bytes == 0 {
            return Err(AppError::ErrValidation(format!(
                "Runtime '{}' must have size_bytes > 0",
                entry.id
            )));
        }
        if !is_allowed_download_url(&entry.url) {
            return Err(AppError::ErrValidation(format!(
                "Runtime '{}' has disallowed download URL '{}'",
                entry.id, entry.url
            )));
        }
        if !is_valid_sha256_hex(&entry.sha256) {
            return Err(AppError::ErrValidation(format!(
                "Runtime '{}' has invalid SHA-256 digest",
                entry.id
            )));
        }
        if !ALLOWED_LICENSES
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(entry.license.trim()))
        {
            return Err(AppError::ErrValidation(format!(
                "Runtime '{}' has disallowed license '{}'",
                entry.id, entry.license
            )));
        }
    }

    Ok(())
}

fn validate_safe_segment(field: &str, value: &str) -> Result<(), AppError> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return Err(AppError::ErrValidation(format!(
            "Invalid {field} '{value}' in runtime manifest"
        )));
    }
    Ok(())
}

fn is_allowed_download_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("https://")
        || trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("http://localhost")
}

fn is_valid_sha256_hex(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

type RuntimePhaseCallback<'a> = &'a (dyn Fn(RuntimeDownloadStatus) + Send + Sync);

async fn download_and_verify_runtime(
    client: &reqwest::Client,
    entry: &RuntimeManifestEntry,
    downloads_dir: &Path,
    disk_checker: &dyn DiskSpaceChecker,
    emitter: &Arc<dyn RuntimeDownloadEmitter>,
    token: CancellationToken,
    on_phase: RuntimePhaseCallback<'_>,
) -> Result<PathBuf, AppError> {
    fs::create_dir_all(downloads_dir).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to create runtime downloads directory '{}': {err}",
            downloads_dir.display()
        ))
    })?;

    let part_path = downloads_dir.join(entry.part_filename());
    let mut existing_bytes = match fs::metadata(&part_path) {
        Ok(meta) if meta.is_file() => meta.len(),
        _ => 0,
    };

    if existing_bytes > entry.size_bytes {
        let _ = fs::remove_file(&part_path);
        existing_bytes = 0;
    }

    let remaining_bytes = entry.size_bytes.saturating_sub(existing_bytes);
    if let Err(err) = check_disk_space(disk_checker, downloads_dir, remaining_bytes) {
        emit_failed(emitter, entry, existing_bytes, &err);
        return Err(err);
    }

    if token.is_cancelled() {
        emit_cancelled(emitter, entry, existing_bytes);
        return Err(AppError::ErrCancelled);
    }

    let mut total_bytes = entry.size_bytes;

    if existing_bytes < entry.size_bytes {
        let (mut response, resumed_offset, resolved_total) = open_resumable_runtime_response(
            client,
            entry,
            &part_path,
            existing_bytes,
            downloads_dir,
            disk_checker,
        )
        .await
        .inspect_err(|err| emit_failed(emitter, entry, existing_bytes, err))?;

        total_bytes = resolved_total;
        let mut bytes_downloaded = resumed_offset;

        let file = if resumed_offset > 0 {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part_path)
        } else {
            OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&part_path)
        }
        .map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to open runtime partial file '{}': {err}",
                part_path.display()
            ))
        })?;

        let mut writer = BufWriter::new(file);
        let started = Instant::now();
        let mut last_emit = Instant::now();
        let mut bytes_since_emit: u64 = 0;
        let session_start_offset = bytes_downloaded;

        emitter.emit_progress(RuntimeDownloadProgressEvent {
            runtime_id: entry.id.clone(),
            version: entry.version.clone(),
            status: RuntimeDownloadStatus::Downloading,
            bytes_downloaded,
            total_bytes,
            speed_bps: 0,
            error_code: None,
        });

        loop {
            if token.is_cancelled() {
                let _ = writer.flush();
                emit_cancelled(emitter, entry, bytes_downloaded);
                return Err(AppError::ErrCancelled);
            }

            let next_chunk = tokio::select! {
                biased;
                _ = token.cancelled() => {
                    let _ = writer.flush();
                    emit_cancelled(emitter, entry, bytes_downloaded);
                    return Err(AppError::ErrCancelled);
                }
                chunk = response.chunk() => chunk,
            };

            match next_chunk {
                Ok(Some(chunk)) => {
                    writer.write_all(&chunk).map_err(|err| {
                        let app_err = AppError::ErrOutputNotWritable(format!(
                            "Failed writing runtime chunk to '{}': {err}",
                            part_path.display()
                        ));
                        emit_failed(emitter, entry, bytes_downloaded, &app_err);
                        app_err
                    })?;

                    let len = chunk.len() as u64;
                    bytes_downloaded = bytes_downloaded.saturating_add(len);
                    bytes_since_emit = bytes_since_emit.saturating_add(len);

                    if last_emit.elapsed() >= PROGRESS_EMIT_INTERVAL
                        || bytes_since_emit >= PROGRESS_EMIT_BYTES
                    {
                        let elapsed = started.elapsed().as_secs_f64();
                        let session_bytes = bytes_downloaded.saturating_sub(session_start_offset);
                        let speed_bps = if elapsed > 0.0 {
                            (session_bytes as f64 / elapsed) as u64
                        } else {
                            0
                        };
                        emitter.emit_progress(RuntimeDownloadProgressEvent {
                            runtime_id: entry.id.clone(),
                            version: entry.version.clone(),
                            status: RuntimeDownloadStatus::Downloading,
                            bytes_downloaded,
                            total_bytes,
                            speed_bps,
                            error_code: None,
                        });
                        last_emit = Instant::now();
                        bytes_since_emit = 0;
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    let _ = writer.flush();
                    let err = AppError::ErrNetworkOffline;
                    emit_failed(emitter, entry, bytes_downloaded, &err);
                    return Err(err);
                }
            }
        }

        writer.flush().map_err(|err| {
            let app_err = AppError::ErrOutputNotWritable(format!(
                "Failed flushing runtime partial file '{}': {err}",
                part_path.display()
            ));
            emit_failed(emitter, entry, bytes_downloaded, &app_err);
            app_err
        })?;
    }

    if token.is_cancelled() {
        emit_cancelled(emitter, entry, total_bytes);
        return Err(AppError::ErrCancelled);
    }

    // Mandatory SHA-256 verification before any archive extraction or execution.
    on_phase(RuntimeDownloadStatus::Verifying);
    emitter.emit_progress(RuntimeDownloadProgressEvent {
        runtime_id: entry.id.clone(),
        version: entry.version.clone(),
        status: RuntimeDownloadStatus::Verifying,
        bytes_downloaded: total_bytes,
        total_bytes,
        speed_bps: 0,
        error_code: None,
    });

    let part_path_for_hash = part_path.clone();
    let actual_sha256 =
        tokio::task::spawn_blocking(move || compute_file_sha256(&part_path_for_hash))
            .await
            .map_err(|err| {
                AppError::ErrOutputNotWritable(format!("SHA-256 verification task failed: {err}"))
            })??;

    if !actual_sha256.eq_ignore_ascii_case(&entry.sha256) {
        let _ = fs::remove_file(&part_path);
        let err = AppError::ErrModelChecksum(entry.id.clone());
        emit_failed(emitter, entry, total_bytes, &err);
        return Err(err);
    }

    Ok(part_path)
}

async fn open_resumable_runtime_response(
    client: &reqwest::Client,
    entry: &RuntimeManifestEntry,
    part_path: &Path,
    existing_bytes: u64,
    downloads_dir: &Path,
    disk_checker: &dyn DiskSpaceChecker,
) -> Result<(reqwest::Response, u64, u64), AppError> {
    let mut request = client.get(&entry.url);
    if existing_bytes > 0 {
        request = request.header(RANGE, format!("bytes={existing_bytes}-"));
    }

    let response = request
        .send()
        .await
        .map_err(|_| AppError::ErrNetworkOffline)?;

    match response.status() {
        StatusCode::PARTIAL_CONTENT if existing_bytes > 0 => {
            let total = response
                .content_length()
                .map(|rem| existing_bytes.saturating_add(rem))
                .unwrap_or(entry.size_bytes);
            Ok((response, existing_bytes, total))
        }
        StatusCode::OK => {
            if existing_bytes > 0 {
                let _ = fs::remove_file(part_path);
                check_disk_space(disk_checker, downloads_dir, entry.size_bytes)?;
            }
            let total = response.content_length().unwrap_or(entry.size_bytes);
            Ok((response, 0, total))
        }
        StatusCode::RANGE_NOT_SATISFIABLE if existing_bytes > 0 => {
            let _ = fs::remove_file(part_path);
            check_disk_space(disk_checker, downloads_dir, entry.size_bytes)?;
            let retry = client
                .get(&entry.url)
                .send()
                .await
                .map_err(|_| AppError::ErrNetworkOffline)?;
            if retry.status() != StatusCode::OK {
                return Err(format_runtime_http_error(&entry.id, retry.status()));
            }
            let total = retry.content_length().unwrap_or(entry.size_bytes);
            Ok((retry, 0, total))
        }
        status => Err(format_runtime_http_error(&entry.id, status)),
    }
}

fn format_runtime_http_error(runtime_id: &str, status: StatusCode) -> AppError {
    if status == StatusCode::NOT_FOUND || status == StatusCode::GONE {
        return AppError::ErrValidation(format!(
            "Runtime download for '{runtime_id}' failed with HTTP {status} (release asset not found on server; try checking for updates)"
        ));
    }
    AppError::ErrValidation(format!(
        "Runtime download for '{runtime_id}' failed with HTTP {status}"
    ))
}

fn emit_cancelled(
    emitter: &Arc<dyn RuntimeDownloadEmitter>,
    entry: &RuntimeManifestEntry,
    bytes_downloaded: u64,
) {
    emitter.emit_progress(RuntimeDownloadProgressEvent {
        runtime_id: entry.id.clone(),
        version: entry.version.clone(),
        status: RuntimeDownloadStatus::Cancelled,
        bytes_downloaded,
        total_bytes: entry.size_bytes,
        speed_bps: 0,
        error_code: Some(AppError::ErrCancelled.code().to_string()),
    });
}

fn emit_failed(
    emitter: &Arc<dyn RuntimeDownloadEmitter>,
    entry: &RuntimeManifestEntry,
    bytes_downloaded: u64,
    err: &AppError,
) {
    emitter.emit_progress(RuntimeDownloadProgressEvent {
        runtime_id: entry.id.clone(),
        version: entry.version.clone(),
        status: RuntimeDownloadStatus::Failed,
        bytes_downloaded,
        total_bytes: entry.size_bytes,
        speed_bps: 0,
        error_code: Some(err.code().to_string()),
    });
}

const ZIP_CENTRAL_DIR_HEADER_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];
const ZIP_EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];

/// Extracts a SHA-256-verified ZIP archive into `target_dir`.
/// Uses the pure-Rust stored extractor for uncompressed (`method = 0`) archives and falls back
/// to system `tar.exe` for DEFLATE (`method = 8`) archives after validating every central
/// directory entry against path traversal and symlinks.
fn find_extracted_entrypoint(target_dir: &Path, entrypoint_binary: &str) -> Option<PathBuf> {
    let direct = target_dir.join(entrypoint_binary);
    if fs::symlink_metadata(&direct)
        .is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink())
    {
        return Some(direct);
    }

    // Some official runtime zips nest binaries one directory deep inside the archive.
    let entries = fs::read_dir(target_dir).ok()?;
    let mut subdirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            fs::symlink_metadata(path)
                .is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink())
        })
        .collect();
    subdirs.sort();
    for subdir in subdirs {
        let nested = subdir.join(entrypoint_binary);
        if fs::symlink_metadata(&nested)
            .is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink())
        {
            return Some(nested);
        }
    }
    None
}

fn extract_zip_archive(zip_path: &Path, target_dir: &Path) -> Result<(), AppError> {
    let bytes = fs::read(zip_path).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to read verified runtime archive '{}': {err}",
            zip_path.display()
        ))
    })?;

    if !zip_requires_deflate_extractor(&bytes)? {
        return extract_stored_zip_bytes(&bytes, target_dir);
    }

    validate_zip_central_directory(&bytes)?;
    extract_deflate_zip_with_tar(zip_path, target_dir)
}

fn zip_requires_deflate_extractor(bytes: &[u8]) -> Result<bool, AppError> {
    if bytes.len() < 30 || bytes[0..4] != ZIP_LOCAL_FILE_HEADER_SIG {
        return Err(AppError::ErrValidation(
            "Truncated ZIP local file header in runtime archive".to_string(),
        ));
    }

    let mut offset = 0usize;
    while offset + 4 <= bytes.len() && bytes[offset..offset + 4] == ZIP_LOCAL_FILE_HEADER_SIG {
        if offset + 30 > bytes.len() {
            return Err(AppError::ErrValidation(
                "Truncated ZIP local file header in runtime archive".to_string(),
            ));
        }
        let flags = u16::from_le_bytes([bytes[offset + 6], bytes[offset + 7]]);
        let method = u16::from_le_bytes([bytes[offset + 8], bytes[offset + 9]]);
        if method == 8 || (flags & 0x0008) != 0 {
            return Ok(true);
        }
        if method != 0 {
            return Err(AppError::ErrValidation(format!(
                "Unsupported ZIP compression method {method} in runtime archive"
            )));
        }
        let compressed_size = u32::from_le_bytes([
            bytes[offset + 18],
            bytes[offset + 19],
            bytes[offset + 20],
            bytes[offset + 21],
        ]) as usize;
        let name_len = u16::from_le_bytes([bytes[offset + 26], bytes[offset + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[offset + 28], bytes[offset + 29]]) as usize;
        let next = offset
            .saturating_add(30)
            .saturating_add(name_len)
            .saturating_add(extra_len)
            .saturating_add(compressed_size);
        if next > bytes.len() {
            return Err(AppError::ErrValidation(
                "Truncated ZIP entry payload in runtime archive".to_string(),
            ));
        }
        offset = next;
    }

    Ok(false)
}

fn validate_zip_central_directory(bytes: &[u8]) -> Result<(), AppError> {
    let min_eocd = 22usize;
    if bytes.len() < min_eocd {
        return Err(AppError::ErrValidation(
            "Invalid runtime ZIP archive: missing end-of-central-directory record".to_string(),
        ));
    }

    let search_start = bytes.len().saturating_sub(65_535 + min_eocd);
    let eocd_pos = (search_start..=bytes.len() - min_eocd)
        .rev()
        .find(|&pos| bytes[pos..pos + 4] == ZIP_EOCD_SIG)
        .ok_or_else(|| {
            AppError::ErrValidation(
                "Invalid runtime ZIP archive: central directory not found".to_string(),
            )
        })?;

    let entry_count = u16::from_le_bytes([bytes[eocd_pos + 10], bytes[eocd_pos + 11]]) as usize;
    let cd_size = u32::from_le_bytes([
        bytes[eocd_pos + 12],
        bytes[eocd_pos + 13],
        bytes[eocd_pos + 14],
        bytes[eocd_pos + 15],
    ]) as usize;
    let cd_offset = u32::from_le_bytes([
        bytes[eocd_pos + 16],
        bytes[eocd_pos + 17],
        bytes[eocd_pos + 18],
        bytes[eocd_pos + 19],
    ]) as usize;

    let cd_end = cd_offset.checked_add(cd_size).ok_or_else(|| {
        AppError::ErrValidation("Invalid ZIP central directory bounds".to_string())
    })?;
    if cd_end > bytes.len() || entry_count == 0 {
        return Err(AppError::ErrValidation(
            "Runtime ZIP archive has invalid or empty central directory".to_string(),
        ));
    }

    let mut pos = cd_offset;
    for _ in 0..entry_count {
        if pos + 46 > cd_end || bytes[pos..pos + 4] != ZIP_CENTRAL_DIR_HEADER_SIG {
            return Err(AppError::ErrValidation(
                "Corrupt ZIP central directory entry in runtime archive".to_string(),
            ));
        }
        let method = u16::from_le_bytes([bytes[pos + 10], bytes[pos + 11]]);
        if method != 0 && method != 8 {
            return Err(AppError::ErrValidation(format!(
                "Unsupported ZIP compression method {method} in runtime archive"
            )));
        }
        let name_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
        let external_attr = u32::from_le_bytes([
            bytes[pos + 38],
            bytes[pos + 39],
            bytes[pos + 40],
            bytes[pos + 41],
        ]);
        let unix_mode = (external_attr >> 16) & 0o170000;
        if unix_mode == 0o120000 {
            return Err(AppError::ErrValidation(
                "Rejected symlink entry in runtime ZIP archive".to_string(),
            ));
        }

        let name_start = pos + 46;
        let name_end = name_start + name_len;
        if name_end > cd_end {
            return Err(AppError::ErrValidation(
                "Truncated filename in ZIP central directory".to_string(),
            ));
        }
        let raw_name = std::str::from_utf8(&bytes[name_start..name_end]).map_err(|err| {
            AppError::ErrValidation(format!("Invalid UTF-8 path in runtime ZIP archive: {err}"))
        })?;
        sanitize_archive_relative_path(raw_name)?;

        pos = name_end + extra_len + comment_len;
    }

    Ok(())
}

fn extract_deflate_zip_with_tar(zip_path: &Path, target_dir: &Path) -> Result<(), AppError> {
    let mut cmd = std::process::Command::new(if cfg!(windows) { "tar.exe" } else { "tar" });
    cmd.arg("-xf").arg(zip_path).arg("-C").arg(target_dir);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd.output().map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to invoke system archive extractor for runtime pack: {err}"
        ))
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let summary = stderr.trim();
        return Err(AppError::ErrValidation(if summary.is_empty() {
            format!(
                "Runtime archive extraction failed with exit status {}",
                output.status
            )
        } else {
            format!("Runtime archive extraction failed: {summary}")
        }));
    }

    Ok(())
}

/// Extracts uncompressed (stored, method `0`) ZIP entries safely into `target_dir`,
/// rejecting any path traversal or unsupported compression method.
fn extract_stored_zip_bytes(bytes: &[u8], target_dir: &Path) -> Result<(), AppError> {
    let mut offset = 0usize;
    let mut extracted_any = false;

    while offset + 4 <= bytes.len() && bytes[offset..offset + 4] == ZIP_LOCAL_FILE_HEADER_SIG {
        if offset + 30 > bytes.len() {
            return Err(AppError::ErrValidation(
                "Truncated ZIP local file header in runtime archive".to_string(),
            ));
        }

        let flags = u16::from_le_bytes([bytes[offset + 6], bytes[offset + 7]]);
        let method = u16::from_le_bytes([bytes[offset + 8], bytes[offset + 9]]);
        let compressed_size = u32::from_le_bytes([
            bytes[offset + 18],
            bytes[offset + 19],
            bytes[offset + 20],
            bytes[offset + 21],
        ]) as usize;
        let name_len = u16::from_le_bytes([bytes[offset + 26], bytes[offset + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[offset + 28], bytes[offset + 29]]) as usize;

        if (flags & 0x0008) != 0 {
            return Err(AppError::ErrValidation(
                "ZIP data descriptor entries are not supported by default extractor".to_string(),
            ));
        }
        if method != 0 {
            return Err(AppError::ErrValidation(format!(
                "Unsupported ZIP compression method {method} in runtime archive (expected stored method 0)"
            )));
        }

        let name_start = offset + 30;
        let name_end = name_start + name_len;
        let data_start = name_end + extra_len;
        let data_end = data_start.saturating_add(compressed_size);

        if data_end > bytes.len() {
            return Err(AppError::ErrValidation(
                "Truncated ZIP entry payload in runtime archive".to_string(),
            ));
        }

        let raw_name = std::str::from_utf8(&bytes[name_start..name_end]).map_err(|err| {
            AppError::ErrValidation(format!("Invalid UTF-8 path in runtime ZIP archive: {err}"))
        })?;
        let rel_path = sanitize_archive_relative_path(raw_name)?;

        if raw_name.ends_with('/') {
            let dir_path = target_dir.join(&rel_path);
            fs::create_dir_all(&dir_path).map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed to create extracted runtime directory '{}': {err}",
                    dir_path.display()
                ))
            })?;
        } else {
            let file_path = target_dir.join(&rel_path);
            if let Some(parent) = file_path.parent() {
                fs::create_dir_all(parent).map_err(|err| {
                    AppError::ErrOutputNotWritable(format!(
                        "Failed to create parent directory '{}': {err}",
                        parent.display()
                    ))
                })?;
            }
            fs::write(&file_path, &bytes[data_start..data_end]).map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed to write extracted runtime file '{}': {err}",
                    file_path.display()
                ))
            })?;
            extracted_any = true;
        }

        offset = data_end;
    }

    if !extracted_any {
        return Err(AppError::ErrValidation(
            "Runtime ZIP archive contained no extractable files".to_string(),
        ));
    }

    Ok(())
}

fn sanitize_archive_relative_path(raw_name: &str) -> Result<PathBuf, AppError> {
    let normalized = raw_name.replace('\\', "/");
    let mut clean = PathBuf::new();
    for component in Path::new(&normalized).components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(AppError::ErrValidation(format!(
                    "Rejected unsafe archive path '{raw_name}'"
                )));
            }
        }
    }

    if clean.as_os_str().is_empty() {
        return Err(AppError::ErrValidation(format!(
            "Rejected empty archive path '{raw_name}'"
        )));
    }
    Ok(clean)
}
