pub mod download;
pub mod manifest;

use crate::model::catalog::{
    ModelDownloadStatus, ModelFeature, ModelInfo, ModelInstallStatus, ModelManifest,
    ModelManifestEntry, ModelManifestSource,
};
use crate::model::error::AppError;
use crate::model::settings::PartialAppSettings;
use crate::services::config_store::ConfigStore;
use crate::services::model_manager::download::{
    DiskSpaceChecker, ModelDownloadEmitter, SystemDiskSpaceChecker, download_and_verify_model,
};
use crate::services::model_manager::manifest::{
    ResolvedManifest, load_effective_manifest, validate_manifest,
};
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// Default subfolder name inside Tauri's `app_data_dir()` when `settings.model_storage_dir`
/// is unset (`$APPDATA/models/`).
pub const DEFAULT_MODELS_SUBDIR: &str = "models";

#[derive(Clone)]
struct ActiveDownload {
    token: CancellationToken,
    phase: ModelDownloadStatus,
}

/// RAII lease held by active AI inference jobs (`ort_runtime` / `vlm_runtime`) so
/// `delete_model` and concurrent replacement cannot remove weights currently in use.
pub struct ModelLease {
    model_id: String,
    leases: Arc<Mutex<HashMap<String, usize>>>,
}

impl ModelLease {
    /// Returns the leased model identifier.
    pub fn model_id(&self) -> &str {
        &self.model_id
    }
}

impl Drop for ModelLease {
    fn drop(&mut self) {
        let mut guard = self
            .leases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = guard.get_mut(&self.model_id) {
            if *count <= 1 {
                guard.remove(&self.model_id);
            } else {
                *count -= 1;
            }
        }
    }
}

struct ActiveDownloadGuard {
    model_id: String,
    active_downloads: Arc<Mutex<HashMap<String, ActiveDownload>>>,
}

impl Drop for ActiveDownloadGuard {
    fn drop(&mut self) {
        let mut guard = self
            .active_downloads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.remove(&self.model_id);
    }
}

struct ModelManagerInner {
    config_store: ConfigStore,
    default_models_dir: PathBuf,
    manifest_override: Option<ModelManifest>,
    disk_checker: Arc<dyn DiskSpaceChecker>,
    emitter: Arc<dyn ModelDownloadEmitter>,
    http_client: reqwest::Client,
    active_downloads: Arc<Mutex<HashMap<String, ActiveDownload>>>,
    active_leases: Arc<Mutex<HashMap<String, usize>>>,
}

/// Shared platform service managing the curated AI model catalog, resumable SHA-256-verified
/// downloads, canonical `model_storage_dir` resolution, active job leases, and deletions.
#[derive(Clone)]
pub struct ModelManager {
    inner: Arc<ModelManagerInner>,
}

impl ModelManager {
    /// Creates a production `ModelManager` backed by `ConfigStore`, `$APPDATA/models/`,
    /// the host OS disk-space checker, and a Tauri event emitter.
    pub fn new(
        config_store: ConfigStore,
        default_models_dir: PathBuf,
        emitter: Arc<dyn ModelDownloadEmitter>,
    ) -> Self {
        Self::with_dependencies(
            config_store,
            default_models_dir,
            None,
            Arc::new(SystemDiskSpaceChecker),
            emitter,
        )
    }

    /// Creates a `ModelManager` with injectable disk checker, emitter, and optional validated
    /// manifest override (for deterministic offline integration tests).
    pub fn with_dependencies(
        config_store: ConfigStore,
        default_models_dir: PathBuf,
        manifest_override: Option<ModelManifest>,
        disk_checker: Arc<dyn DiskSpaceChecker>,
        emitter: Arc<dyn ModelDownloadEmitter>,
    ) -> Self {
        let http_client = reqwest::Client::builder()
            .user_agent("museum-image-generator/0.1")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            inner: Arc::new(ModelManagerInner {
                config_store,
                default_models_dir,
                manifest_override,
                disk_checker,
                emitter,
                http_client,
                active_downloads: Arc::new(Mutex::new(HashMap::new())),
                active_leases: Arc::new(Mutex::new(HashMap::new())),
            }),
        }
    }

    /// Returns the default `$APPDATA/models/` directory used for manifest cache storage and
    /// fallback model weights when `settings.model_storage_dir` is unset.
    pub fn default_models_dir(&self) -> &Path {
        &self.inner.default_models_dir
    }

    /// Resolves the single canonical model storage directory from `$APPCONFIG/settings.json`
    /// (`model_storage_dir`), falling back to `$APPDATA/models/` when unset.
    pub fn resolve_storage_dir(&self) -> Result<PathBuf, AppError> {
        let settings = self.inner.config_store.get()?;
        match settings.model_storage_dir {
            Some(dir) if !dir.trim().is_empty() => Ok(PathBuf::from(dir.trim())),
            _ => Ok(self.inner.default_models_dir.clone()),
        }
    }

    /// Loads the active manifest using the embedded fallback + `$APPDATA/models/manifest_cache.json`
    /// loader seam (or returns the validated override in tests).
    pub fn load_manifest(&self) -> Result<ResolvedManifest, AppError> {
        if let Some(ref custom) = self.inner.manifest_override {
            validate_manifest(custom)?;
            return Ok(ResolvedManifest {
                manifest: custom.clone(),
                source: ModelManifestSource::Embedded,
            });
        }
        load_effective_manifest(&self.inner.default_models_dir)
    }

    /// Acquires an active-use lease for `model_id`, blocking `delete_model` and overwrite
    /// downloads until the returned [`ModelLease`] is dropped.
    pub fn acquire_model_lease(&self, model_id: &str) -> Result<ModelLease, AppError> {
        let trimmed = model_id.trim();
        if trimmed.is_empty() {
            return Err(AppError::ErrValidation(
                "Model ID must not be empty".to_string(),
            ));
        }

        let mut guard = self.inner.active_leases.lock().map_err(|_| {
            AppError::ErrOutputNotWritable("Model lease registry lock was poisoned".to_string())
        })?;
        *guard.entry(trimmed.to_string()).or_insert(0) += 1;

        Ok(ModelLease {
            model_id: trimmed.to_string(),
            leases: Arc::clone(&self.inner.active_leases),
        })
    }

    /// Resolves the absolute on-disk path of an installed model strictly relative to the
    /// canonical `model_storage_dir`, returning `ErrModelMissing` if not yet installed.
    pub fn resolve_installed_model_path(&self, model_id: &str) -> Result<PathBuf, AppError> {
        let entry = self.find_manifest_entry(model_id)?;
        let storage_dir = self.resolve_storage_dir()?;
        let final_path = storage_dir.join(entry.filename());

        match fs::metadata(&final_path) {
            Ok(meta) if meta.is_file() => Ok(final_path),
            _ => Err(AppError::ErrModelMissing(entry.name)),
        }
    }

    /// Lists all curated catalog models merged with their on-disk install status, active
    /// download state, and per-feature default selection.
    pub fn list_models(&self) -> Result<Vec<ModelInfo>, AppError> {
        let resolved = self.load_manifest()?;
        let storage_dir = self.resolve_storage_dir()?;
        let settings = self.inner.config_store.get()?;

        let active_phases: HashMap<String, ModelDownloadStatus> = {
            let guard = self.inner.active_downloads.lock().map_err(|_| {
                AppError::ErrOutputNotWritable(
                    "Active downloads registry lock was poisoned".to_string(),
                )
            })?;
            guard
                .iter()
                .map(|(id, state)| (id.clone(), state.phase))
                .collect()
        };

        let mut out = Vec::with_capacity(resolved.manifest.models.len());
        for entry in resolved.manifest.models {
            let final_path = storage_dir.join(entry.filename());
            let part_path = storage_dir.join(entry.part_filename());

            let final_meta = fs::metadata(&final_path).ok().filter(|meta| meta.is_file());
            let part_len = fs::metadata(&part_path)
                .ok()
                .filter(|meta| meta.is_file())
                .map_or(0, |meta| meta.len());

            let (status, installed_path, bytes_on_disk) =
                if let Some(phase) = active_phases.get(&entry.id) {
                    let install_status = match phase {
                        ModelDownloadStatus::Verifying => ModelInstallStatus::Verifying,
                        _ => ModelInstallStatus::Downloading,
                    };
                    (install_status, None, part_len)
                } else if let Some(meta) = final_meta {
                    (
                        ModelInstallStatus::Installed,
                        Some(final_path.to_string_lossy().into_owned()),
                        meta.len(),
                    )
                } else {
                    (ModelInstallStatus::NotInstalled, None, part_len)
                };

            let feature_key = entry.feature.as_str();
            let is_active_default = match settings.default_models.get(feature_key) {
                Some(override_id) => override_id == &entry.id,
                None => entry.default,
            };

            out.push(ModelInfo {
                id: entry.id,
                name: entry.name,
                feature: entry.feature,
                version: entry.version,
                format: entry.format,
                url: entry.url,
                sha256: entry.sha256,
                size_bytes: entry.size_bytes,
                license: entry.license,
                default: entry.default,
                is_active_default,
                min_ram_mb: entry.min_ram_mb,
                status,
                installed_path,
                bytes_on_disk,
            });
        }

        Ok(out)
    }

    /// Resumably downloads and SHA-256 verifies `model_id` into canonical `model_storage_dir`.
    pub async fn download_model(&self, model_id: &str) -> Result<PathBuf, AppError> {
        let entry = self.find_manifest_entry(model_id)?;
        let storage_dir = self.resolve_storage_dir()?;

        if self.is_model_leased(&entry.id)? {
            return Err(AppError::ErrValidation(format!(
                "Model '{}' is currently in use by an active job",
                entry.id
            )));
        }

        let token = CancellationToken::new();
        {
            let mut guard = self.inner.active_downloads.lock().map_err(|_| {
                AppError::ErrOutputNotWritable(
                    "Active downloads registry lock was poisoned".to_string(),
                )
            })?;
            if guard.contains_key(&entry.id) {
                return Err(AppError::ErrValidation(format!(
                    "Model '{}' is already downloading",
                    entry.id
                )));
            }
            guard.insert(
                entry.id.clone(),
                ActiveDownload {
                    token: token.clone(),
                    phase: ModelDownloadStatus::Downloading,
                },
            );
        }

        let _cleanup_guard = ActiveDownloadGuard {
            model_id: entry.id.clone(),
            active_downloads: Arc::clone(&self.inner.active_downloads),
        };

        let downloads_ref = Arc::clone(&self.inner.active_downloads);
        let phase_model_id = entry.id.clone();
        let on_phase = move |phase: ModelDownloadStatus| {
            if let Ok(mut guard) = downloads_ref.lock()
                && let Some(active) = guard.get_mut(&phase_model_id)
            {
                active.phase = phase;
            }
        };

        download_and_verify_model(
            &self.inner.http_client,
            &entry,
            &storage_dir,
            self.inner.disk_checker.as_ref(),
            &self.inner.emitter,
            token,
            &on_phase,
        )
        .await
    }

    /// Cancels an active download for `model_id`, preserving `.part` for later resume.
    /// Returns `Ok(true)` if an active download was cancelled, `Ok(false)` otherwise.
    pub fn cancel_model_download(&self, model_id: &str) -> Result<bool, AppError> {
        let trimmed = model_id.trim();
        if trimmed.is_empty() {
            return Err(AppError::ErrValidation(
                "Model ID must not be empty".to_string(),
            ));
        }

        let guard = self.inner.active_downloads.lock().map_err(|_| {
            AppError::ErrOutputNotWritable(
                "Active downloads registry lock was poisoned".to_string(),
            )
        })?;
        if let Some(active) = guard.get(trimmed) {
            active.token.cancel();
            return Ok(true);
        }
        Ok(false)
    }

    /// Deletes an installed model file (and any leftover `.part` file) from `model_storage_dir`.
    /// Refuses deletion while the model is downloading or held by an active job lease.
    pub fn delete_model(&self, model_id: &str) -> Result<(), AppError> {
        let entry = self.find_manifest_entry(model_id)?;

        if self.is_model_downloading(&entry.id)? {
            return Err(AppError::ErrValidation(format!(
                "Cannot delete model '{}' while it is downloading",
                entry.id
            )));
        }
        if self.is_model_leased(&entry.id)? {
            return Err(AppError::ErrValidation(format!(
                "Cannot delete model '{}': currently in use by an active job",
                entry.id
            )));
        }

        let storage_dir = self.resolve_storage_dir()?;
        remove_if_exists(&storage_dir.join(entry.filename()))?;
        remove_if_exists(&storage_dir.join(entry.part_filename()))?;
        Ok(())
    }

    /// Persists `model_id` as the active default model for `feature` in `$APPCONFIG/settings.json`.
    pub fn set_default_model(&self, feature: &str, model_id: &str) -> Result<(), AppError> {
        let parsed_feature = ModelFeature::parse(feature).ok_or_else(|| {
            AppError::ErrValidation(format!("Unknown model feature slot: '{feature}'"))
        })?;
        let entry = self.find_manifest_entry(model_id)?;

        if entry.feature != parsed_feature {
            return Err(AppError::ErrValidation(format!(
                "Model '{}' belongs to feature '{}', not '{}'",
                entry.id,
                entry.feature.as_str(),
                parsed_feature.as_str()
            )));
        }

        let mut defaults = self.inner.config_store.get()?.default_models;
        defaults.insert(parsed_feature.as_str().to_string(), entry.id);

        self.inner.config_store.update(PartialAppSettings {
            default_models: Some(defaults),
            ..Default::default()
        })?;

        Ok(())
    }

    fn find_manifest_entry(&self, model_id: &str) -> Result<ModelManifestEntry, AppError> {
        let trimmed = model_id.trim();
        if trimmed.is_empty() {
            return Err(AppError::ErrValidation(
                "Model ID must not be empty".to_string(),
            ));
        }
        let resolved = self.load_manifest()?;
        resolved
            .manifest
            .models
            .into_iter()
            .find(|entry| entry.id == trimmed)
            .ok_or_else(|| AppError::ErrModelMissing(trimmed.to_string()))
    }

    fn is_model_leased(&self, model_id: &str) -> Result<bool, AppError> {
        let guard = self.inner.active_leases.lock().map_err(|_| {
            AppError::ErrOutputNotWritable("Model lease registry lock was poisoned".to_string())
        })?;
        Ok(guard.get(model_id).copied().unwrap_or(0) > 0)
    }

    fn is_model_downloading(&self, model_id: &str) -> Result<bool, AppError> {
        let guard = self.inner.active_downloads.lock().map_err(|_| {
            AppError::ErrOutputNotWritable(
                "Active downloads registry lock was poisoned".to_string(),
            )
        })?;
        Ok(guard.contains_key(model_id))
    }
}

fn remove_if_exists(path: &Path) -> Result<(), AppError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(AppError::ErrOutputNotWritable(format!(
            "Failed to delete model file '{}': {err}",
            path.display()
        ))),
    }
}
