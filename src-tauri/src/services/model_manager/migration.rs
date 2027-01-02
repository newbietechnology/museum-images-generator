use crate::model::catalog::{ModelManifest, ModelManifestEntry};
use crate::model::error::AppError;
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::download::{
    DiskSpaceChecker, check_disk_space, compute_file_sha256,
};
use crate::services::model_manager::import::{
    IMPORTED_MODELS_FILENAME, load_imported_models, replace_file_atomically, save_imported_models,
    stream_copy_and_hash,
};
use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

/// Outcome of staging model files from `old_dir` to `new_dir` prior to committing `settings.json`.
///
/// Call [`StagedStorageMigration::commit_cleanup`] ONLY after `$APPCONFIG/settings.json` has been
/// updated atomically, or [`StagedStorageMigration::rollback`] if persistence fails.
pub struct StagedStorageMigration {
    old_files_to_remove: Vec<PathBuf>,
    new_files_created: Vec<PathBuf>,
    imported_registry_created_or_updated: Option<PathBuf>,
    previous_new_imported_registry: Option<Vec<u8>>,
    migrated_count: usize,
}

impl StagedStorageMigration {
    /// Returns the number of managed model files migrated or re-indexed in the target folder.
    pub fn migrated_count(&self) -> usize {
        self.migrated_count
    }

    /// Removes migrated source copies from the old folder after `settings.json` was persisted.
    pub fn commit_cleanup(self) {
        for old_path in self.old_files_to_remove {
            if let Err(err) = fs::remove_file(&old_path)
                && err.kind() != ErrorKind::NotFound
            {
                log_backend(
                    LogLevel::Warn,
                    "services::model_manager::migration",
                    None,
                    &format!(
                        "Failed to remove migrated source file '{}': {err}",
                        old_path.display()
                    ),
                );
            }
        }
    }

    /// Reverts newly copied files in `new_dir` if persisting `settings.json` failed.
    pub fn rollback(self) {
        for path in self.new_files_created {
            let _ = fs::remove_file(path);
        }
        if let Some(registry_path) = self.imported_registry_created_or_updated {
            match self.previous_new_imported_registry {
                Some(previous_bytes) => {
                    let _ = fs::write(registry_path, previous_bytes);
                }
                None => {
                    let _ = fs::remove_file(registry_path);
                }
            }
        }
    }
}

struct FileMigrationPlan {
    filename: String,
    old_path: PathBuf,
    new_path: PathBuf,
    source_sha256: String,
    size_bytes: u64,
    skip_copy: bool,
}

/// Returns `true` when `old_dir` and `new_dir` refer to distinct normalized filesystem paths.
pub(crate) fn directories_differ(old_dir: &Path, new_dir: &Path) -> Result<bool, AppError> {
    let normalized_old = normalize_path_for_comparison(old_dir)?;
    let normalized_new = normalize_path_for_comparison(new_dir)?;
    Ok(!paths_equal(&normalized_old, &normalized_new))
}

/// Validates paths, checks `< 1.2x` disk space, and copies + SHA-256 verifies every managed
/// model weight (curated + locally imported) from `old_dir` into `new_dir`.
///
/// Never touches `manifest_cache.json` or unrelated user files in either directory.
pub fn stage_storage_migration(
    old_dir: &Path,
    new_dir: &Path,
    manifest: &ModelManifest,
    disk_checker: &dyn DiskSpaceChecker,
) -> Result<Option<StagedStorageMigration>, AppError> {
    if let Ok(meta) = fs::metadata(new_dir)
        && !meta.is_dir()
    {
        return Err(AppError::ErrValidation(format!(
            "Target model storage path '{}' exists and is not a directory",
            new_dir.display()
        )));
    }

    let normalized_old = normalize_path_for_comparison(old_dir)?;
    let normalized_new = normalize_path_for_comparison(new_dir)?;

    if paths_equal(&normalized_old, &normalized_new) {
        return Ok(None);
    }
    if is_path_prefix(&normalized_old, &normalized_new)
        || is_path_prefix(&normalized_new, &normalized_old)
    {
        return Err(AppError::ErrValidation(
            "Target model storage directory cannot be inside or contain the current storage directory"
                .to_string(),
        ));
    }

    let old_imported = load_imported_models(old_dir);
    let mut managed_filenames: Vec<String> = Vec::new();
    let mut seen_filenames: HashSet<String> = HashSet::new();

    for entry in &manifest.models {
        for filename in entry.all_filenames() {
            if seen_filenames.insert(filename.clone()) {
                managed_filenames.push(filename);
            }
        }
    }
    for entry in &old_imported {
        let filename = entry.filename();
        if seen_filenames.insert(filename.clone()) {
            managed_filenames.push(filename);
        }
    }

    let mut plans: Vec<FileMigrationPlan> = Vec::new();
    let mut bytes_to_copy: u64 = 0;

    for filename in managed_filenames {
        let old_path = old_dir.join(&filename);
        let old_meta = match fs::metadata(&old_path) {
            Ok(meta) if meta.is_file() => meta,
            _ => continue,
        };

        let source_sha256 = compute_file_sha256(&old_path)?;
        let new_path = new_dir.join(&filename);
        let skip_copy = match fs::metadata(&new_path) {
            Ok(meta) if meta.is_file() && meta.len() == old_meta.len() => {
                compute_file_sha256(&new_path)? == source_sha256
            }
            _ => false,
        };

        if !skip_copy {
            bytes_to_copy = bytes_to_copy.saturating_add(old_meta.len());
        }

        plans.push(FileMigrationPlan {
            filename,
            old_path,
            new_path,
            source_sha256,
            size_bytes: old_meta.len(),
            skip_copy,
        });
    }

    if bytes_to_copy > 0 {
        check_disk_space(disk_checker, new_dir, bytes_to_copy)?;
    }

    fs::create_dir_all(new_dir).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to create target model storage directory '{}': {err}",
            new_dir.display()
        ))
    })?;

    if plans.is_empty() {
        let probe_path = new_dir.join(format!(".mig-write-probe-{}.tmp", Uuid::new_v4()));
        fs::write(&probe_path, b"").map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Target model storage directory '{}' is not writable: {err}",
                new_dir.display()
            ))
        })?;
        let _ = fs::remove_file(&probe_path);
    }

    let mut new_files_created: Vec<PathBuf> = Vec::new();
    let mut old_files_to_remove: Vec<PathBuf> = Vec::new();

    for plan in &plans {
        if !plan.skip_copy {
            let temp_path = new_dir.join(format!(
                "{}.migrating-{}.tmp",
                plan.filename,
                Uuid::new_v4()
            ));
            let existed_before = plan.new_path.exists();

            let copy_res = stream_copy_and_hash(&plan.old_path, &temp_path);
            let (dest_sha256, copied_bytes) = match copy_res {
                Ok(res) => res,
                Err(err) => {
                    let _ = fs::remove_file(&temp_path);
                    cleanup_paths(&new_files_created);
                    return Err(err);
                }
            };

            if dest_sha256 != plan.source_sha256 || copied_bytes != plan.size_bytes {
                let _ = fs::remove_file(&temp_path);
                cleanup_paths(&new_files_created);
                return Err(AppError::ErrModelChecksum(plan.filename.clone()));
            }

            if let Err(err) = replace_file_atomically(&temp_path, &plan.new_path) {
                let _ = fs::remove_file(&temp_path);
                cleanup_paths(&new_files_created);
                return Err(err);
            }

            if !existed_before {
                new_files_created.push(plan.new_path.clone());
            }
        }
        old_files_to_remove.push(plan.old_path.clone());
    }

    let mut imported_registry_created_or_updated = None;
    let mut previous_new_imported_registry = None;

    if !old_imported.is_empty() {
        let new_registry_path = new_dir.join(IMPORTED_MODELS_FILENAME);
        previous_new_imported_registry = fs::read(&new_registry_path).ok();

        let existing_new_imported = load_imported_models(new_dir);
        let merged = merge_imported_entries(existing_new_imported, &old_imported, new_dir);

        if let Err(err) = save_imported_models(new_dir, &merged) {
            cleanup_paths(&new_files_created);
            return Err(err);
        }
        imported_registry_created_or_updated = Some(new_registry_path);
        old_files_to_remove.push(old_dir.join(IMPORTED_MODELS_FILENAME));
    }

    Ok(Some(StagedStorageMigration {
        old_files_to_remove,
        new_files_created,
        imported_registry_created_or_updated,
        previous_new_imported_registry,
        migrated_count: plans.len(),
    }))
}

fn merge_imported_entries(
    existing_new: Vec<ModelManifestEntry>,
    migrated_old: &[ModelManifestEntry],
    new_dir: &Path,
) -> Vec<ModelManifestEntry> {
    let mut merged: Vec<ModelManifestEntry> = existing_new
        .into_iter()
        .filter(|entry| new_dir.join(entry.filename()).is_file())
        .collect();

    for entry in migrated_old {
        if new_dir.join(entry.filename()).is_file() {
            merged.retain(|existing| existing.id != entry.id);
            merged.push(entry.clone());
        }
    }

    merged
}

fn cleanup_paths(paths: &[PathBuf]) {
    for path in paths {
        let _ = fs::remove_file(path);
    }
}

fn normalize_path_for_comparison(path: &Path) -> Result<PathBuf, AppError> {
    if path.exists() {
        return fs::canonicalize(path).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to resolve model storage directory '{}': {err}",
                path.display()
            ))
        });
    }

    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed to resolve current working directory: {err}"
                ))
            })?
            .join(path)
    };

    let mut existing_ancestor: Option<PathBuf> = None;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = absolute.as_path();

    while !cursor.exists() {
        if let Some(name) = cursor.file_name() {
            tail.push(name.to_os_string());
        }
        match cursor.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => cursor = parent,
            _ => break,
        }
    }

    if cursor.exists() {
        existing_ancestor = Some(fs::canonicalize(cursor).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to resolve ancestor directory '{}': {err}",
                cursor.display()
            ))
        })?);
    }

    let mut normalized = existing_ancestor.unwrap_or_else(|| lexically_clean(&absolute));
    for segment in tail.into_iter().rev() {
        normalized.push(segment);
    }
    Ok(lexically_clean(&normalized))
}

fn lexically_clean(path: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            other => clean.push(other.as_os_str()),
        }
    }
    clean
}

fn paths_equal(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

fn is_path_prefix(prefix: &Path, candidate: &Path) -> bool {
    #[cfg(windows)]
    {
        let p_components: Vec<String> = prefix
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
            .collect();
        let c_components: Vec<String> = candidate
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
            .collect();
        c_components.len() >= p_components.len()
            && c_components[..p_components.len()] == p_components[..]
    }
    #[cfg(not(windows))]
    {
        candidate.starts_with(prefix)
    }
}
