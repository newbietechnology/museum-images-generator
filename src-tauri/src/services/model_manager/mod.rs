pub mod download;
pub mod import;
pub mod manifest;
pub mod migration;

use crate::model::catalog::{
    ModelDownloadStatus, ModelFeature, ModelInfo, ModelInstallStatus, ModelManifest,
    ModelManifestEntry, ModelManifestSource, ModelManifestUpdatedEvent,
};
use crate::model::error::AppError;
use crate::model::settings::{AppSettings, PartialAppSettings};
use crate::services::config_store::ConfigStore;
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::download::{
    DiskSpaceChecker, ModelDownloadEmitter, SystemDiskSpaceChecker, download_and_verify_model,
};
use crate::services::model_manager::import::{
    import_local_model_file, load_imported_models, remove_imported_model,
};
use crate::services::model_manager::manifest::{
    PUBLIC_MANIFEST_URL, RemoteManifestSyncResult, ResolvedManifest, load_effective_manifest,
    sync_remote_manifest as sync_remote_manifest_file, validate_manifest,
};
use crate::services::model_manager::migration::{directories_differ, stage_storage_migration};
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
/// `delete_model`, storage migration, and concurrent replacement cannot remove weights in use.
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
    storage_mutation_lock: Arc<Mutex<()>>,
    manifest_sync_lock: Arc<tokio::sync::Mutex<()>>,
}

/// Shared platform service managing the curated AI model catalog, local `.onnx`/`.gguf` imports,
/// resumable SHA-256-verified downloads, canonical `model_storage_dir` resolution & migration,
/// active job leases, and deletions.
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
                storage_mutation_lock: Arc::new(Mutex::new(())),
                manifest_sync_lock: Arc::new(tokio::sync::Mutex::new(())),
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
        Ok(self.resolve_dir_from_option(settings.model_storage_dir.as_deref()))
    }

    /// Ensures `model_storage_dir` is explicitly persisted in `$APPCONFIG/settings.json`
    /// (defaulting to `$APPDATA/models/` when unset) so storage and inference lookups always
    /// share a single canonical persisted base path (`FR-SET-03`).
    pub fn ensure_canonical_storage_dir(&self) -> Result<PathBuf, AppError> {
        let settings = self.inner.config_store.get()?;
        if let Some(dir) = settings
            .model_storage_dir
            .as_deref()
            .map(str::trim)
            .filter(|dir| !dir.is_empty())
        {
            return Ok(PathBuf::from(dir));
        }

        let canonical = self.inner.default_models_dir.clone();
        self.inner.config_store.update(PartialAppSettings {
            model_storage_dir: Some(Some(canonical.to_string_lossy().into_owned())),
            ..Default::default()
        })?;
        Ok(canonical)
    }

    fn resolve_dir_from_option(&self, configured: Option<&str>) -> PathBuf {
        match configured {
            Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir.trim()),
            _ => self.inner.default_models_dir.clone(),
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

    /// Synchronizes the model catalog against the public raw GitHub `main` manifest without
    /// authentication, atomically updating `$APPDATA/models/manifest_cache.json` and emitting
    /// `model://manifest-updated` whenever a strictly newer valid version is promoted.
    pub async fn sync_remote_manifest(&self) -> Result<RemoteManifestSyncResult, AppError> {
        self.sync_remote_manifest_from(PUBLIC_MANIFEST_URL).await
    }

    /// Synchronizes the model catalog from `url` (`https://` or loopback `http://` in tests),
    /// atomically promoting `$APPDATA/models/manifest_cache.json` and emitting
    /// `model://manifest-updated` when a strictly newer valid manifest is retrieved.
    pub async fn sync_remote_manifest_from(
        &self,
        url: &str,
    ) -> Result<RemoteManifestSyncResult, AppError> {
        let _sync_guard = self.inner.manifest_sync_lock.lock().await;

        if let Some(ref custom) = self.inner.manifest_override {
            validate_manifest(custom)?;
            return Ok(RemoteManifestSyncResult {
                resolved: ResolvedManifest {
                    manifest: custom.clone(),
                    source: ModelManifestSource::Embedded,
                },
                updated: false,
            });
        }

        let result =
            sync_remote_manifest_file(&self.inner.http_client, &self.inner.default_models_dir, url)
                .await?;

        if result.updated {
            let event = ModelManifestUpdatedEvent {
                manifest_version: result.resolved.manifest.manifest_version,
                updated_at: result.resolved.manifest.updated_at.clone(),
                source: result.resolved.source,
                model_count: result.resolved.manifest.models.len(),
            };
            self.inner.emitter.emit_manifest_updated(event);
            log_backend(
                LogLevel::Info,
                "services::model_manager::manifest",
                None,
                &format!(
                    "Updated model manifest cache to v{} ({} models)",
                    result.resolved.manifest.manifest_version,
                    result.resolved.manifest.models.len()
                ),
            );
        }

        Ok(result)
    }

    /// Acquires an active-use lease for `model_id`, blocking `delete_model`, storage migration,
    /// and overwrite downloads until the returned [`ModelLease`] is dropped.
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

    /// Resolves the absolute on-disk path of an installed curated or locally imported model
    /// strictly relative to the canonical `model_storage_dir`, returning `ErrModelMissing`
    /// if the primary weight or any declared companion file is not yet installed.
    pub fn resolve_installed_model_path(&self, model_id: &str) -> Result<PathBuf, AppError> {
        let storage_dir = self.resolve_storage_dir()?;
        let (entry, _) = self.find_model_entry(model_id, &storage_dir)?;
        let final_path = storage_dir.join(entry.filename());

        let primary_ready = fs::metadata(&final_path).is_ok_and(|meta| meta.is_file());
        let companions_ready = entry
            .companions
            .iter()
            .all(|comp| fs::metadata(storage_dir.join(&comp.filename)).is_ok_and(|m| m.is_file()));

        if primary_ready && companions_ready {
            Ok(final_path)
        } else {
            Err(AppError::ErrModelMissing(entry.name))
        }
    }

    /// Lists all curated catalog models plus locally imported models inside `model_storage_dir`,
    /// merged with on-disk install status, active download state, and per-feature defaults.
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

        let imported = load_imported_models(&storage_dir);
        let mut out = Vec::with_capacity(resolved.manifest.models.len() + imported.len());

        for entry in resolved.manifest.models {
            let final_path = storage_dir.join(entry.filename());
            let (all_files_installed, installed_bytes, partial_bytes) =
                measure_entry_disk_state(&entry, &storage_dir);

            let (status, installed_path, bytes_on_disk) =
                if let Some(phase) = active_phases.get(&entry.id) {
                    let install_status = match phase {
                        ModelDownloadStatus::Verifying => ModelInstallStatus::Verifying,
                        _ => ModelInstallStatus::Downloading,
                    };
                    (
                        install_status,
                        None,
                        installed_bytes.saturating_add(partial_bytes),
                    )
                } else if all_files_installed {
                    (
                        ModelInstallStatus::Installed,
                        Some(final_path.to_string_lossy().into_owned()),
                        installed_bytes,
                    )
                } else {
                    (
                        ModelInstallStatus::NotInstalled,
                        None,
                        installed_bytes.saturating_add(partial_bytes),
                    )
                };

            let is_active_default = is_active_default_entry(&entry, &settings);
            let total_size_bytes = entry.total_size_bytes();
            out.push(ModelInfo {
                id: entry.id,
                name: entry.name,
                feature: entry.feature,
                version: entry.version,
                format: entry.format,
                url: entry.url,
                sha256: entry.sha256,
                size_bytes: total_size_bytes,
                license: entry.license,
                default: entry.default,
                is_active_default,
                min_ram_mb: entry.min_ram_mb,
                status,
                installed_path,
                bytes_on_disk,
            });
        }

        for entry in imported {
            let final_path = storage_dir.join(entry.filename());
            let Some(meta) = fs::metadata(&final_path).ok().filter(|meta| meta.is_file()) else {
                continue;
            };
            let is_active_default = is_active_default_entry(&entry, &settings);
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
                status: ModelInstallStatus::Installed,
                installed_path: Some(final_path.to_string_lossy().into_owned()),
                bytes_on_disk: meta.len(),
            });
        }

        Ok(out)
    }

    /// Resumably downloads and SHA-256 verifies `model_id` into canonical `model_storage_dir`.
    pub async fn download_model(&self, model_id: &str) -> Result<PathBuf, AppError> {
        let storage_dir = self.resolve_storage_dir()?;
        let (entry, is_local_import) = self.find_model_entry(model_id, &storage_dir)?;
        if is_local_import {
            return Err(AppError::ErrValidation(format!(
                "Model '{}' is a local import and cannot be downloaded from the remote catalog",
                entry.id
            )));
        }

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

    /// Deletes an installed curated or locally imported model (and any leftover `.part` file)
    /// from `model_storage_dir`. Refuses deletion while downloading or held by an active lease.
    pub fn delete_model(&self, model_id: &str) -> Result<(), AppError> {
        let _mutation_guard = self.inner.storage_mutation_lock.lock().map_err(|_| {
            AppError::ErrOutputNotWritable("Storage mutation lock was poisoned".to_string())
        })?;

        let storage_dir = self.resolve_storage_dir()?;
        let (entry, is_local_import) = self.find_model_entry(model_id, &storage_dir)?;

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

        remove_if_exists(&storage_dir.join(entry.filename()))?;
        remove_if_exists(&storage_dir.join(entry.part_filename()))?;

        if !entry.companions.is_empty() {
            let shared_filenames: std::collections::HashSet<String> = self
                .load_manifest()
                .map(|resolved| {
                    resolved
                        .manifest
                        .models
                        .into_iter()
                        .filter(|other| other.id != entry.id)
                        .flat_map(|other| other.all_filenames())
                        .collect()
                })
                .unwrap_or_default();
            for comp in &entry.companions {
                if !shared_filenames.contains(&comp.filename) {
                    remove_if_exists(&storage_dir.join(&comp.filename))?;
                    remove_if_exists(&storage_dir.join(comp.part_filename()))?;
                }
            }
        }

        if is_local_import {
            let _ = remove_imported_model(&storage_dir, &entry.id)?;

            let mut settings = self.inner.config_store.get()?;
            let feature_key = entry.feature.as_str();
            if settings
                .default_models
                .get(feature_key)
                .is_some_and(|active_id| active_id == &entry.id)
            {
                settings.default_models.remove(feature_key);
                self.inner.config_store.update(PartialAppSettings {
                    default_models: Some(settings.default_models),
                    ..Default::default()
                })?;
            }
        }

        Ok(())
    }

    /// Persists `model_id` (curated or locally imported) as the active default model for
    /// `feature` in `$APPCONFIG/settings.json`.
    pub fn set_default_model(&self, feature: &str, model_id: &str) -> Result<(), AppError> {
        let parsed_feature = ModelFeature::parse(feature).ok_or_else(|| {
            AppError::ErrValidation(format!("Unknown model feature slot: '{feature}'"))
        })?;
        let storage_dir = self.resolve_storage_dir()?;
        let (entry, _) = self.find_model_entry(model_id, &storage_dir)?;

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

    /// Validates and imports a local `.onnx` or `.gguf` file from disk into canonical
    /// `model_storage_dir`, registering it under `feature` for offline/air-gapped use (`FR-SET-02`).
    pub fn import_model(&self, feature: &str, source_path: &str) -> Result<ModelInfo, AppError> {
        let parsed_feature = ModelFeature::parse(feature).ok_or_else(|| {
            AppError::ErrValidation(format!("Unknown model feature slot: '{feature}'"))
        })?;

        let trimmed_path = source_path.trim();
        if trimmed_path.is_empty() || trimmed_path.contains('\0') {
            return Err(AppError::ErrValidation(
                "Model source path must be a non-empty valid file path".to_string(),
            ));
        }

        let _mutation_guard = self.inner.storage_mutation_lock.lock().map_err(|_| {
            AppError::ErrOutputNotWritable("Storage mutation lock was poisoned".to_string())
        })?;

        let storage_dir = self.resolve_storage_dir()?;
        let (entry, dest_path) = import_local_model_file(
            parsed_feature,
            Path::new(trimmed_path),
            &storage_dir,
            self.inner.disk_checker.as_ref(),
        )?;

        let settings = self.inner.config_store.get()?;
        let is_active_default = is_active_default_entry(&entry, &settings);

        Ok(ModelInfo {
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
            status: ModelInstallStatus::Installed,
            installed_path: Some(dest_path.to_string_lossy().into_owned()),
            bytes_on_disk: entry.size_bytes,
        })
    }

    /// Applies `patch` to `$APPCONFIG/settings.json`, safely migrating managed AI models
    /// (copy + SHA-256 verify → atomic `settings.json` commit → old copy cleanup) whenever
    /// `patch.model_storage_dir` changes the resolved canonical storage directory (`FR-SET-03`).
    pub fn update_settings_with_migration(
        &self,
        patch: PartialAppSettings,
    ) -> Result<AppSettings, AppError> {
        if patch.model_storage_dir.is_none() {
            return self.inner.config_store.update(patch);
        }

        let _mutation_guard = self.inner.storage_mutation_lock.lock().map_err(|_| {
            AppError::ErrOutputNotWritable("Storage mutation lock was poisoned".to_string())
        })?;

        let current = self.inner.config_store.get()?;
        let preview = current.apply_patch(patch.clone())?;

        let old_dir = self.resolve_dir_from_option(current.model_storage_dir.as_deref());
        let new_dir = self.resolve_dir_from_option(preview.model_storage_dir.as_deref());

        let staged = if directories_differ(&old_dir, &new_dir)? {
            if self.has_any_active_download()? {
                return Err(AppError::ErrValidation(
                    "Cannot change model storage directory while a model download is in progress"
                        .to_string(),
                ));
            }
            if self.has_any_active_lease()? {
                return Err(AppError::ErrValidation(
                    "Cannot change model storage directory while an AI job is using a model"
                        .to_string(),
                ));
            }

            let resolved = self.load_manifest()?;
            stage_storage_migration(
                &old_dir,
                &new_dir,
                &resolved.manifest,
                self.inner.disk_checker.as_ref(),
            )?
        } else {
            None
        };

        match self.inner.config_store.update(patch) {
            Ok(updated) => {
                if let Some(staged_migration) = staged {
                    staged_migration.commit_cleanup();
                }
                Ok(updated)
            }
            Err(err) => {
                if let Some(staged_migration) = staged {
                    staged_migration.rollback();
                }
                Err(err)
            }
        }
    }

    /// Convenience wrapper that migrates `model_storage_dir` to `new_dir` (or resets to the
    /// default `$APPDATA/models/` when `None`) and atomically persists `settings.json`.
    pub fn migrate_storage_dir(&self, new_dir: Option<String>) -> Result<AppSettings, AppError> {
        self.update_settings_with_migration(PartialAppSettings {
            model_storage_dir: Some(new_dir),
            ..Default::default()
        })
    }

    fn find_model_entry(
        &self,
        model_id: &str,
        storage_dir: &Path,
    ) -> Result<(ModelManifestEntry, bool), AppError> {
        let trimmed = model_id.trim();
        if trimmed.is_empty() {
            return Err(AppError::ErrValidation(
                "Model ID must not be empty".to_string(),
            ));
        }

        let resolved = self.load_manifest()?;
        if let Some(entry) = resolved
            .manifest
            .models
            .into_iter()
            .find(|entry| entry.id == trimmed)
        {
            return Ok((entry, false));
        }

        if let Some(entry) = load_imported_models(storage_dir)
            .into_iter()
            .find(|entry| entry.id == trimmed)
        {
            return Ok((entry, true));
        }

        Err(AppError::ErrModelMissing(trimmed.to_string()))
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

    fn has_any_active_download(&self) -> Result<bool, AppError> {
        let guard = self.inner.active_downloads.lock().map_err(|_| {
            AppError::ErrOutputNotWritable(
                "Active downloads registry lock was poisoned".to_string(),
            )
        })?;
        Ok(!guard.is_empty())
    }

    fn has_any_active_lease(&self) -> Result<bool, AppError> {
        let guard = self.inner.active_leases.lock().map_err(|_| {
            AppError::ErrOutputNotWritable("Model lease registry lock was poisoned".to_string())
        })?;
        Ok(guard.values().any(|&count| count > 0))
    }
}

fn measure_entry_disk_state(entry: &ModelManifestEntry, storage_dir: &Path) -> (bool, u64, u64) {
    let mut all_installed = true;
    let mut installed_bytes: u64 = 0;
    let mut partial_bytes: u64 = 0;

    let mut inspect = |filename: &str, part_filename: &str| {
        if let Ok(meta) = fs::metadata(storage_dir.join(filename))
            && meta.is_file()
        {
            installed_bytes = installed_bytes.saturating_add(meta.len());
        } else {
            all_installed = false;
            if let Ok(part_meta) = fs::metadata(storage_dir.join(part_filename))
                && part_meta.is_file()
            {
                partial_bytes = partial_bytes.saturating_add(part_meta.len());
            }
        }
    };

    inspect(&entry.filename(), &entry.part_filename());
    for comp in &entry.companions {
        inspect(&comp.filename, &comp.part_filename());
    }

    (all_installed, installed_bytes, partial_bytes)
}

fn is_active_default_entry(entry: &ModelManifestEntry, settings: &AppSettings) -> bool {
    let feature_key = entry.feature.as_str();
    match settings.default_models.get(feature_key) {
        Some(override_id) => override_id == &entry.id,
        None => entry.default,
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
