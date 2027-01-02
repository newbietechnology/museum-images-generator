use crate::model::error::AppError;
use crate::model::image::RgbColor;
use crate::model::settings::ConflictPolicy;
use crate::services::image_ops::{ExtractedMetadata, encode_jpeg_mozjpeg};
use crate::utils::path::{
    MAX_FILENAME_SUFFIX_LEN, format_filename, format_numbered_filename, format_output_stem,
    is_invalid_filename_char, is_valid_filename_suffix, normalize_extension,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

static OUTPUT_COMMIT_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

/// Upper bound on `Auto-rename (N)` collision attempts to guarantee termination.
pub const MAX_AUTO_RENAME_ATTEMPTS: u32 = 10_000;

/// Supported v1.0 raster image extensions recognized during recursive folder traversal
/// (`FR-CORE-01`, `FR-CMP-05`, `FR-CNV-03`).
pub const SUPPORTED_BATCH_IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "ico", "avif",
];

/// A single resolved file produced by [`expand_batch_inputs`], together with its optional
/// relative subdirectory path for folder-structure mirroring (`FR-CMP-05`, `FR-CNV-03`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchInputItem {
    /// Absolute or caller-provided path to the source image file.
    pub source_path: PathBuf,
    /// Relative directory under the dropped root folder when `preserve_folder_structure` is
    /// enabled and the file lives in a nested subdirectory.
    pub relative_dir: Option<PathBuf>,
}

/// Returns `true` when `path` has a supported v1.0 raster image file extension (case-insensitive).
pub fn is_supported_image_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .and_then(normalize_extension)
        .is_some_and(|ext| SUPPORTED_BATCH_IMAGE_EXTENSIONS.contains(&ext.as_str()))
}

/// Expands a mixed list of file and folder input paths into a deterministic, deduplicated list of
/// [`BatchInputItem`] entries.
///
/// - Regular files are included directly (downstream decoders validate image format).
/// - Directories are traversed recursively, filtering to [`SUPPORTED_BATCH_IMAGE_EXTENSIONS`] and
///   skipping symlinks/reparse points to prevent infinite cycles.
/// - When `preserve_folder_structure` is `true`, files inside nested subdirectories record their
///   `relative_dir` relative to the top-level directory input.
pub fn expand_batch_inputs(
    inputs: &[String],
    preserve_folder_structure: bool,
) -> Result<Vec<BatchInputItem>, AppError> {
    if inputs.is_empty() {
        return Err(AppError::ErrValidation(
            "Batch job requires at least one input file or folder".to_string(),
        ));
    }

    let mut expanded = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    for raw_input in inputs {
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            return Err(AppError::ErrValidation(
                "Input path must not be empty".to_string(),
            ));
        }

        let input_path = PathBuf::from(trimmed);
        let meta = fs::symlink_metadata(&input_path).map_err(|err| {
            AppError::ErrImageDecode(format!(
                "Failed to read input path '{}': {err}",
                input_path.display()
            ))
        })?;

        if meta.is_dir() && !is_symlink_or_reparse_point(&meta) {
            collect_dir_images(
                &input_path,
                &input_path,
                preserve_folder_structure,
                &mut seen_paths,
                &mut expanded,
            )?;
        } else if !is_symlink_or_reparse_point(&meta) {
            let dedup_key = canonical_or_normalized(&input_path);
            if seen_paths.insert(dedup_key) {
                expanded.push(BatchInputItem {
                    source_path: input_path,
                    relative_dir: None,
                });
            }
        } else {
            // Follow symlink only if it resolves to a regular file; refuse symlink directories.
            let target_meta = fs::metadata(&input_path).map_err(|err| {
                AppError::ErrImageDecode(format!(
                    "Failed to resolve input symlink '{}': {err}",
                    input_path.display()
                ))
            })?;
            if target_meta.is_dir() {
                return Err(AppError::ErrValidation(format!(
                    "Refusing to recursively traverse symlink directory '{}'",
                    input_path.display()
                )));
            }
            let dedup_key = canonical_or_normalized(&input_path);
            if seen_paths.insert(dedup_key) {
                expanded.push(BatchInputItem {
                    source_path: input_path,
                    relative_dir: None,
                });
            }
        }
    }

    if expanded.is_empty() {
        return Err(AppError::ErrValidation(
            "No supported image files found in the selected inputs".to_string(),
        ));
    }

    Ok(expanded)
}

/// Resolves the effective output directory for a batch item by joining any safe relative
/// subdirectory onto `base_output_dir` when folder-structure mirroring is active.
///
/// When `base_output_dir` is `None`, returns `None` so the output file is written alongside its
/// original source file (which naturally preserves its folder location).
pub fn resolve_mirrored_output_dir(
    base_output_dir: Option<&Path>,
    relative_dir: Option<&Path>,
) -> Option<PathBuf> {
    let base = base_output_dir?;
    let Some(rel) = relative_dir else {
        return Some(base.to_path_buf());
    };

    let mut mirrored = base.to_path_buf();
    for component in rel.components() {
        if let Component::Normal(segment) = component {
            mirrored.push(segment);
        }
    }
    Some(mirrored)
}

fn collect_dir_images(
    root_dir: &Path,
    current_dir: &Path,
    preserve_folder_structure: bool,
    seen_paths: &mut HashSet<PathBuf>,
    out: &mut Vec<BatchInputItem>,
) -> Result<(), AppError> {
    let read_dir = fs::read_dir(current_dir).map_err(|err| {
        AppError::ErrImageDecode(format!(
            "Failed to read directory '{}': {err}",
            current_dir.display()
        ))
    })?;

    let mut entries: Vec<PathBuf> = Vec::new();
    for entry_result in read_dir {
        let entry = entry_result.map_err(|err| {
            AppError::ErrImageDecode(format!(
                "Failed to enumerate directory '{}': {err}",
                current_dir.display()
            ))
        })?;
        entries.push(entry.path());
    }

    entries.sort_by(|a, b| {
        let a_key = a.file_name().map(|n| n.to_string_lossy().to_lowercase());
        let b_key = b.file_name().map(|n| n.to_string_lossy().to_lowercase());
        a_key.cmp(&b_key).then_with(|| a.cmp(b))
    });

    for entry_path in entries {
        let meta = match fs::symlink_metadata(&entry_path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => {
                return Err(AppError::ErrImageDecode(format!(
                    "Failed to inspect path '{}': {err}",
                    entry_path.display()
                )));
            }
        };

        if is_symlink_or_reparse_point(&meta) {
            continue;
        }

        if meta.is_dir() {
            collect_dir_images(
                root_dir,
                &entry_path,
                preserve_folder_structure,
                seen_paths,
                out,
            )?;
        } else if meta.is_file() && is_supported_image_extension(&entry_path) {
            let dedup_key = canonical_or_normalized(&entry_path);
            if seen_paths.insert(dedup_key) {
                let relative_dir = if preserve_folder_structure {
                    entry_path
                        .parent()
                        .and_then(|parent| parent.strip_prefix(root_dir).ok())
                        .filter(|rel| !rel.as_os_str().is_empty())
                        .map(Path::to_path_buf)
                } else {
                    None
                };

                out.push(BatchInputItem {
                    source_path: entry_path,
                    relative_dir,
                });
            }
        }
    }

    Ok(())
}

fn canonical_or_normalized(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| normalize_lexical(path))
}

/// Managed root directory handle for `$APPCACHE` temporary files (previews, session media, etc.).
#[derive(Debug, Clone)]
pub struct AppCacheDir {
    cache_dir: PathBuf,
}

impl AppCacheDir {
    /// Creates a cache directory handle rooted at `cache_dir`.
    pub fn new(cache_dir: PathBuf) -> Self {
        Self { cache_dir }
    }

    /// Returns the `$APPCACHE` root directory path.
    pub fn path(&self) -> &Path {
        &self.cache_dir
    }

    /// Deletes all cached entries inside `$APPCACHE` while preserving the root directory.
    pub fn clear(&self) -> Result<u64, AppError> {
        clear_cache_dir(&self.cache_dir)
    }
}

/// Options controlling output directory, filename suffix/pattern, target extension,
/// and collision handling when resolving processed image output paths.
#[derive(Debug, Clone)]
pub struct OutputNamingOptions<'a> {
    /// Explicit destination directory. When `None`, defaults to the source file's directory.
    pub output_dir: Option<&'a Path>,
    /// Plain suffix (`_compressed`) or template containing `{name}` (`{name}_nobg`).
    pub suffix_pattern: &'a str,
    /// Optional target extension override (e.g. `"webp"`, `"png"`). Defaults to source extension.
    pub target_extension: Option<&'a str>,
    /// Policy applied when the target path already exists.
    pub conflict_policy: ConflictPolicy,
}

/// Outcome of resolving a destination file path against the configured [`ConflictPolicy`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputPathResolution {
    /// Caller should write the output file to this path.
    Write(PathBuf),
    /// Destination already exists and [`ConflictPolicy::Skip`] was selected.
    Skip(PathBuf),
}

/// Resolves a safe output path for `source_path` using naming and overwrite-protection rules.
///
/// Guarantees that the original `source_path` is **never** silently overwritten:
/// - Under [`ConflictPolicy::AutoRename`], collisions (including matching `source_path`)
///   increment to `<stem> (1).<ext>`, `<stem> (2).<ext>`, etc.
/// - Under [`ConflictPolicy::Skip`], existing destinations return [`OutputPathResolution::Skip`].
/// - Under [`ConflictPolicy::Overwrite`], existing non-source destinations are returned as
///   [`OutputPathResolution::Write`], while targeting `source_path` itself returns
///   [`AppError::ErrOutputNotWritable`].
pub fn resolve_output_path(
    source_path: &Path,
    options: &OutputNamingOptions<'_>,
) -> Result<OutputPathResolution, AppError> {
    let source_stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AppError::ErrValidation("Source path has no valid UTF-8 filename stem".to_string())
        })?;

    if !is_valid_filename_suffix(options.suffix_pattern) {
        return Err(AppError::ErrValidation(format!(
            "Filename suffix must be at most {MAX_FILENAME_SUFFIX_LEN} characters and contain no invalid path characters"
        )));
    }

    let target_dir = resolve_target_dir(source_path, options.output_dir)?;

    let extension = match options.target_extension {
        Some(raw_ext) => {
            let normalized = normalize_extension(raw_ext).ok_or_else(|| {
                AppError::ErrValidation(format!("Invalid target file extension: '{raw_ext}'"))
            })?;
            Some(normalized)
        }
        None => source_path
            .extension()
            .and_then(|e| e.to_str())
            .and_then(normalize_extension),
    };

    let base_stem = format_output_stem(source_stem, options.suffix_pattern);
    validate_output_stem(&base_stem)?;

    let candidate = target_dir.join(format_filename(&base_stem, extension.as_deref()));
    let collides_with_source = paths_refer_to_same_file(source_path, &candidate);

    match options.conflict_policy {
        ConflictPolicy::AutoRename => {
            if !candidate.exists() && !collides_with_source {
                return Ok(OutputPathResolution::Write(candidate));
            }
            for index in 1..=MAX_AUTO_RENAME_ATTEMPTS {
                let numbered = target_dir.join(format_numbered_filename(
                    &base_stem,
                    index,
                    extension.as_deref(),
                ));
                if !numbered.exists() && !paths_refer_to_same_file(source_path, &numbered) {
                    return Ok(OutputPathResolution::Write(numbered));
                }
            }
            Err(AppError::ErrOutputNotWritable(format!(
                "Could not find a unique output filename after {MAX_AUTO_RENAME_ATTEMPTS} attempts"
            )))
        }
        ConflictPolicy::Skip => {
            if candidate.exists() || collides_with_source {
                Ok(OutputPathResolution::Skip(candidate))
            } else {
                Ok(OutputPathResolution::Write(candidate))
            }
        }
        ConflictPolicy::Overwrite => {
            if collides_with_source {
                return Err(AppError::ErrOutputNotWritable(
                    "Refusing to overwrite the original source image".to_string(),
                ));
            }
            Ok(OutputPathResolution::Write(candidate))
        }
    }
}

/// Pre-flight check ensuring `dir` exists (creating it if necessary) and is writable.
pub fn ensure_writable_dir(dir: &Path) -> Result<(), AppError> {
    if dir.as_os_str().is_empty() {
        return Err(AppError::ErrValidation(
            "Output directory path must not be empty".to_string(),
        ));
    }
    if dir.exists() && !dir.is_dir() {
        return Err(AppError::ErrOutputNotWritable(format!(
            "Output path is not a directory: {}",
            dir.display()
        )));
    }

    fs::create_dir_all(dir).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to create output directory '{}': {err}",
            dir.display()
        ))
    })?;

    let probe_path = dir.join(format!(".mig-write-probe-{}.tmp", Uuid::new_v4()));
    let probe_result = File::create(&probe_path);
    match probe_result {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe_path);
            Ok(())
        }
        Err(err) => Err(AppError::ErrOutputNotWritable(format!(
            "Output directory '{}' is not writable: {err}",
            dir.display()
        ))),
    }
}

/// Atomically resolves an output path and writes `bytes` to disk under a short critical section
/// so parallel batch workers writing into the same flattened output directory never race on
/// `Auto-rename (1)` collision checks.
pub fn commit_output_atomically(
    source_path: &Path,
    naming: &OutputNamingOptions<'_>,
    bytes: &[u8],
) -> Result<OutputPathResolution, AppError> {
    let lock = OUTPUT_COMMIT_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());

    match resolve_output_path(source_path, naming)? {
        OutputPathResolution::Skip(existing_path) => Ok(OutputPathResolution::Skip(existing_path)),
        OutputPathResolution::Write(target_path) => {
            write_bytes_atomically(&target_path, bytes)?;
            Ok(OutputPathResolution::Write(target_path))
        }
    }
}

/// Atomically writes `bytes` to `target` using a sibling `<filename>.<uuid>.tmp` file,
/// `sync_all`, and `fs::rename`, removing the temporary file if any step fails.
pub fn write_bytes_atomically(target: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let parent = target.parent().ok_or_else(|| {
        AppError::ErrOutputNotWritable("Target file path has no parent directory".to_string())
    })?;

    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).map_err(|err| {
            AppError::ErrOutputNotWritable(format!("Failed to create target directory: {err}"))
        })?;
    }

    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("output");
    let tmp_path = parent.join(format!("{file_name}.{}.tmp", Uuid::new_v4()));

    let write_result = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::ErrOutputNotWritable(format!(
            "Failed to write temporary file: {err}"
        )));
    }

    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(AppError::ErrOutputNotWritable(format!(
            "Failed to atomically commit target file: {err}"
        )));
    }

    Ok(())
}

/// Clears all files and subdirectories inside `cache_dir` while preserving `cache_dir` itself,
/// returning the total number of bytes freed from deleted regular files.
///
/// Safety guarantees:
/// - Returns `Ok(0)` if `cache_dir` does not exist yet.
/// - Refuses to traverse a symlink/reparse-point root or non-directory path.
/// - Removes symlinks/junctions inside `cache_dir` as link entries without deleting their targets.
pub fn clear_cache_dir(cache_dir: &Path) -> Result<u64, AppError> {
    let raw = cache_dir.as_os_str().to_string_lossy();
    if raw.trim().is_empty() {
        return Err(AppError::ErrValidation(
            "Cache directory path must not be empty".to_string(),
        ));
    }
    if raw.contains('\0') {
        return Err(AppError::ErrValidation(
            "Cache directory path contains an invalid null byte".to_string(),
        ));
    }

    let root_meta = match fs::symlink_metadata(cache_dir) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(err) => {
            return Err(AppError::ErrOutputNotWritable(format!(
                "Failed to inspect cache directory '{}': {err}",
                cache_dir.display()
            )));
        }
    };

    if is_symlink_or_reparse_point(&root_meta) || !root_meta.is_dir() {
        return Err(AppError::ErrOutputNotWritable(format!(
            "Cache path is not a regular directory: {}",
            cache_dir.display()
        )));
    }

    remove_dir_contents_safe(cache_dir)
}

fn remove_dir_contents_safe(dir: &Path) -> Result<u64, AppError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(err) => {
            return Err(AppError::ErrOutputNotWritable(format!(
                "Failed to read cache directory '{}': {err}",
                dir.display()
            )));
        }
    };

    let mut bytes_freed: u64 = 0;

    for entry_result in entries {
        let entry = match entry_result {
            Ok(entry) => entry,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => {
                return Err(AppError::ErrOutputNotWritable(format!(
                    "Failed to enumerate cache directory '{}': {err}",
                    dir.display()
                )));
            }
        };

        let entry_path = entry.path();
        let meta = match fs::symlink_metadata(&entry_path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => {
                return Err(AppError::ErrOutputNotWritable(format!(
                    "Failed to inspect cache entry '{}': {err}",
                    entry_path.display()
                )));
            }
        };

        if is_symlink_or_reparse_point(&meta) {
            remove_symlink_entry(&entry_path)?;
        } else if meta.is_dir() {
            let nested_freed = remove_dir_contents_safe(&entry_path)?;
            bytes_freed = bytes_freed.saturating_add(nested_freed);
            match fs::remove_dir(&entry_path) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => {
                    return Err(AppError::ErrOutputNotWritable(format!(
                        "Failed to remove cache subdirectory '{}': {err}",
                        entry_path.display()
                    )));
                }
            }
        } else {
            let file_len = meta.len();
            match fs::remove_file(&entry_path) {
                Ok(()) => {
                    bytes_freed = bytes_freed.saturating_add(file_len);
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => {
                    return Err(AppError::ErrOutputNotWritable(format!(
                        "Failed to remove cache file '{}': {err}",
                        entry_path.display()
                    )));
                }
            }
        }
    }

    Ok(bytes_freed)
}

/// Destination specification for [`save_images_to_target`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SaveImagesTarget {
    /// Save a single image file to an explicit destination file path (from OS Save dialog).
    SingleFile {
        source_path: String,
        destination_path: String,
    },
    /// Save one or more image files into a chosen destination directory (from OS Folder dialog)
    /// using [`ConflictPolicy::AutoRename`].
    Directory {
        source_paths: Vec<String>,
        destination_dir: String,
    },
    /// Save an in-memory rendered canvas image (Base64 PNG/JPEG) atomically to `destination_path`.
    /// When `auto_optimize_jpeg` is true (or exceeds `max_bytes`), re-encodes via mozjpeg strictly `< max_bytes`.
    Base64File {
        data_base64: String,
        destination_path: String,
        #[serde(default)]
        max_bytes: Option<usize>,
        #[serde(default)]
        auto_optimize_jpeg: bool,
    },
}

/// Per-file failure entry returned inside [`SaveImagesResult`] for batch saves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveImageFailure {
    pub source_path: String,
    pub error_code: String,
    pub message: String,
}

/// Aggregate result returned by [`save_images_to_target`] / `save_images` IPC command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveImagesResult {
    pub saved_count: usize,
    pub saved_paths: Vec<String>,
    pub destination: String,
    pub failures: Vec<SaveImageFailure>,
}

/// Atomically saves one or more output image files to a user-selected file path or directory.
///
/// - [`SaveImagesTarget::SingleFile`] ensures the destination parent directory is writable and
///   atomically writes the source bytes to `destination_path` (clean no-op if source and
///   destination refer to the same file).
/// - [`SaveImagesTarget::Directory`] validates `destination_dir`, commits each valid source via
///   [`commit_output_atomically`] with [`ConflictPolicy::AutoRename`] (preserving basename and
///   extension without clobbering existing files, even if `destination_dir` is the source folder),
///   and records any missing/unreadable source into [`SaveImagesResult::failures`] without
///   aborting the remaining files.
pub fn save_images_to_target(target: &SaveImagesTarget) -> Result<SaveImagesResult, AppError> {
    match target {
        SaveImagesTarget::SingleFile {
            source_path,
            destination_path,
        } => {
            let trimmed_src = source_path.trim();
            let trimmed_dst = destination_path.trim();
            if trimmed_src.is_empty() || trimmed_src.contains('\0') {
                return Err(AppError::ErrValidation(
                    "Source image path must not be empty".to_string(),
                ));
            }
            if trimmed_dst.is_empty() || trimmed_dst.contains('\0') {
                return Err(AppError::ErrValidation(
                    "Destination file path must not be empty".to_string(),
                ));
            }

            let src = Path::new(trimmed_src);
            let dst = Path::new(trimmed_dst);

            let meta = fs::metadata(src).map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed to read source image '{}': {err}",
                    src.display()
                ))
            })?;
            if !meta.is_file() {
                return Err(AppError::ErrValidation(format!(
                    "Source path is not a regular file: {}",
                    src.display()
                )));
            }

            if paths_refer_to_same_file(src, dst) {
                return Ok(SaveImagesResult {
                    saved_count: 1,
                    saved_paths: vec![trimmed_dst.to_string()],
                    destination: trimmed_dst.to_string(),
                    failures: Vec::new(),
                });
            }

            if let Some(parent) = dst.parent()
                && !parent.as_os_str().is_empty()
            {
                ensure_writable_dir(parent)?;
            }

            let bytes = fs::read(src).map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed to read source image '{}': {err}",
                    src.display()
                ))
            })?;
            write_bytes_atomically(dst, &bytes)?;

            Ok(SaveImagesResult {
                saved_count: 1,
                saved_paths: vec![dst.to_string_lossy().into_owned()],
                destination: dst.to_string_lossy().into_owned(),
                failures: Vec::new(),
            })
        }
        SaveImagesTarget::Directory {
            source_paths,
            destination_dir,
        } => {
            if source_paths.is_empty() {
                return Err(AppError::ErrValidation(
                    "At least one source image is required to save".to_string(),
                ));
            }

            let trimmed_dir = destination_dir.trim();
            if trimmed_dir.is_empty() || trimmed_dir.contains('\0') {
                return Err(AppError::ErrValidation(
                    "Destination directory path must not be empty".to_string(),
                ));
            }

            let dest_dir = Path::new(trimmed_dir);
            ensure_writable_dir(dest_dir)?;

            let naming = OutputNamingOptions {
                output_dir: Some(dest_dir),
                suffix_pattern: "",
                target_extension: None,
                conflict_policy: ConflictPolicy::AutoRename,
            };

            let mut saved_paths = Vec::with_capacity(source_paths.len());
            let mut failures = Vec::new();

            for raw_src in source_paths {
                let trimmed_src = raw_src.trim();
                if trimmed_src.is_empty() || trimmed_src.contains('\0') {
                    let err =
                        AppError::ErrValidation("Source image path must not be empty".to_string());
                    failures.push(SaveImageFailure {
                        source_path: raw_src.clone(),
                        error_code: err.code().to_string(),
                        message: err.to_string(),
                    });
                    continue;
                }

                let src = Path::new(trimmed_src);
                let bytes = match fs::metadata(src) {
                    Ok(meta) if meta.is_file() => match fs::read(src) {
                        Ok(data) => data,
                        Err(err) => {
                            let app_err = AppError::ErrOutputNotWritable(format!(
                                "Failed to read source image '{}': {err}",
                                src.display()
                            ));
                            failures.push(SaveImageFailure {
                                source_path: raw_src.clone(),
                                error_code: app_err.code().to_string(),
                                message: app_err.to_string(),
                            });
                            continue;
                        }
                    },
                    Ok(_) => {
                        let app_err = AppError::ErrValidation(format!(
                            "Source path is not a regular file: {}",
                            src.display()
                        ));
                        failures.push(SaveImageFailure {
                            source_path: raw_src.clone(),
                            error_code: app_err.code().to_string(),
                            message: app_err.to_string(),
                        });
                        continue;
                    }
                    Err(err) => {
                        let app_err = AppError::ErrOutputNotWritable(format!(
                            "Failed to access source image '{}': {err}",
                            src.display()
                        ));
                        failures.push(SaveImageFailure {
                            source_path: raw_src.clone(),
                            error_code: app_err.code().to_string(),
                            message: app_err.to_string(),
                        });
                        continue;
                    }
                };

                match commit_output_atomically(src, &naming, &bytes) {
                    Ok(OutputPathResolution::Write(target_path)) => {
                        saved_paths.push(target_path.to_string_lossy().into_owned());
                    }
                    Ok(OutputPathResolution::Skip(_)) => {}
                    Err(app_err) => {
                        failures.push(SaveImageFailure {
                            source_path: raw_src.clone(),
                            error_code: app_err.code().to_string(),
                            message: app_err.to_string(),
                        });
                    }
                }
            }

            Ok(SaveImagesResult {
                saved_count: saved_paths.len(),
                saved_paths,
                destination: dest_dir.to_string_lossy().into_owned(),
                failures,
            })
        }
        SaveImagesTarget::Base64File {
            data_base64,
            destination_path,
            max_bytes,
            auto_optimize_jpeg,
        } => save_base64_image_atomically(
            data_base64,
            destination_path,
            *max_bytes,
            *auto_optimize_jpeg,
        ),
    }
}

const MAX_BASE64_SAVE_BYTES: usize = 16 * 1024 * 1024;
const AUTO_JPEG_QUALITY_LADDER: &[u8] = &[95, 92, 86, 80, 74, 70, 62, 52];

pub(crate) fn decode_image_base64_bytes(raw: &str) -> Result<Vec<u8>, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::ErrValidation(
            "Image data payload must not be empty".to_string(),
        ));
    }

    let payload = if let Some((prefix, rest)) = trimmed.split_once(',') {
        let lower = prefix.trim().to_ascii_lowercase();
        let valid_prefix = matches!(
            lower.as_str(),
            "data:image/png;base64"
                | "data:image/jpeg;base64"
                | "data:image/jpg;base64"
                | "data:image/webp;base64"
        );
        if !valid_prefix {
            return Err(AppError::ErrValidation(
                "Unsupported image data URL prefix".to_string(),
            ));
        }
        rest
    } else {
        trimmed
    };

    let estimated = ((payload.len() / 4) * 3).min(MAX_BASE64_SAVE_BYTES);
    let mut out = Vec::with_capacity(estimated);
    let mut quartet = [0_u8; 4];
    let mut q_len = 0_usize;
    let mut saw_padding = false;

    for byte in payload.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if saw_padding {
            return Err(AppError::ErrValidation(
                "Invalid Base64 padding in image payload".to_string(),
            ));
        }
        quartet[q_len] = byte;
        q_len += 1;

        if q_len == 4 {
            q_len = 0;
            let pad_count = quartet.iter().rev().take_while(|&&b| b == b'=').count();
            if pad_count > 2 {
                return Err(AppError::ErrValidation(
                    "Invalid Base64 padding in image payload".to_string(),
                ));
            }
            if pad_count > 0 {
                saw_padding = true;
            }

            let v0 = decode_b64_digit(quartet[0])?;
            let v1 = decode_b64_digit(quartet[1])?;
            let v2 = if quartet[2] == b'=' {
                if pad_count != 2 {
                    return Err(AppError::ErrValidation(
                        "Invalid Base64 padding in image payload".to_string(),
                    ));
                }
                0
            } else {
                decode_b64_digit(quartet[2])?
            };
            let v3 = if quartet[3] == b'=' {
                0
            } else {
                decode_b64_digit(quartet[3])?
            };

            let decoded_len = 3 - pad_count;
            if out.len() + decoded_len > MAX_BASE64_SAVE_BYTES {
                return Err(AppError::ErrValidation(format!(
                    "Decoded image payload exceeds maximum allowed size of {MAX_BASE64_SAVE_BYTES} bytes"
                )));
            }

            let triple =
                ((v0 as u32) << 18) | ((v1 as u32) << 12) | ((v2 as u32) << 6) | (v3 as u32);
            out.push(((triple >> 16) & 0xFF) as u8);
            if pad_count < 2 {
                out.push(((triple >> 8) & 0xFF) as u8);
            }
            if pad_count == 0 {
                out.push((triple & 0xFF) as u8);
            }
        }
    }

    if q_len != 0 || out.is_empty() {
        return Err(AppError::ErrValidation(
            "Invalid or truncated Base64 image payload".to_string(),
        ));
    }

    Ok(out)
}

fn decode_b64_digit(byte: u8) -> Result<u8, AppError> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(AppError::ErrValidation(
            "Invalid Base64 character in image payload".to_string(),
        )),
    }
}

fn save_base64_image_atomically(
    data_base64: &str,
    destination_path: &str,
    max_bytes: Option<usize>,
    auto_optimize_jpeg: bool,
) -> Result<SaveImagesResult, AppError> {
    let trimmed_dst = destination_path.trim();
    if trimmed_dst.is_empty() || trimmed_dst.contains('\0') {
        return Err(AppError::ErrValidation(
            "Destination file path must not be empty".to_string(),
        ));
    }

    let raw_bytes = decode_image_base64_bytes(data_base64)?;
    let dst = Path::new(trimmed_dst);
    if let Some(parent) = dst.parent()
        && !parent.as_os_str().is_empty()
    {
        ensure_writable_dir(parent)?;
    }

    let cap = max_bytes.filter(|&limit| limit > 0);
    let final_bytes = if auto_optimize_jpeg {
        let decoded = image::load_from_memory(&raw_bytes).map_err(|err| {
            AppError::ErrImageDecode(format!("Failed to decode exported canvas image: {err}"))
        })?;
        let metadata = ExtractedMetadata::default();
        let white = RgbColor {
            r: 255,
            g: 255,
            b: 255,
        };
        let mut selected: Option<Vec<u8>> = None;
        let mut last_len = 0_usize;
        for &quality in AUTO_JPEG_QUALITY_LADDER {
            let encoded = encode_jpeg_mozjpeg(&decoded, quality, white, true, &metadata)?;
            last_len = encoded.len();
            if cap.is_none_or(|limit| encoded.len() < limit) {
                selected = Some(encoded);
                break;
            }
        }
        selected.ok_or_else(|| {
            AppError::ErrValidation(format!(
                "Optimized JPEG still exceeds limit ({last_len} bytes)"
            ))
        })?
    } else {
        if let Some(limit) = cap
            && raw_bytes.len() >= limit
        {
            return Err(AppError::ErrValidation(format!(
                "Exported image size ({} bytes) exceeds {} byte limit",
                raw_bytes.len(),
                limit
            )));
        }
        raw_bytes
    };

    write_bytes_atomically(dst, &final_bytes)?;

    let saved_str = dst.to_string_lossy().into_owned();
    Ok(SaveImagesResult {
        saved_count: 1,
        saved_paths: vec![saved_str.clone()],
        destination: saved_str,
        failures: Vec::new(),
    })
}

fn is_symlink_or_reparse_point(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }

    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }

    #[cfg(not(windows))]
    {
        false
    }
}

fn remove_symlink_entry(path: &Path) -> Result<(), AppError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(file_err) => match fs::remove_dir(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(AppError::ErrOutputNotWritable(format!(
                "Failed to remove cache symlink '{}': {file_err}",
                path.display()
            ))),
        },
    }
}

fn resolve_target_dir(source_path: &Path, output_dir: Option<&Path>) -> Result<PathBuf, AppError> {
    match output_dir {
        Some(dir) => {
            if dir.as_os_str().is_empty() {
                return Err(AppError::ErrValidation(
                    "Output directory path must not be empty".to_string(),
                ));
            }
            Ok(dir.to_path_buf())
        }
        None => match source_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => Ok(parent.to_path_buf()),
            _ => Ok(PathBuf::from(".")),
        },
    }
}

fn validate_output_stem(stem: &str) -> Result<(), AppError> {
    if stem.is_empty() || stem == "." || stem == ".." || stem.chars().any(is_invalid_filename_char)
    {
        return Err(AppError::ErrValidation(
            "Resolved output filename stem is empty or contains invalid characters".to_string(),
        ));
    }
    Ok(())
}

fn paths_refer_to_same_file(a: &Path, b: &Path) -> bool {
    if let (Ok(canon_a), Ok(canon_b)) = (fs::canonicalize(a), fs::canonicalize(b)) {
        return canon_a == canon_b;
    }

    if let (Some(name_a), Some(name_b)) = (a.file_name(), b.file_name()) {
        let names_equal = os_segments_equal(
            name_a.to_string_lossy().as_ref(),
            name_b.to_string_lossy().as_ref(),
        );
        if !names_equal {
            return false;
        }
        if let (Some(parent_a), Some(parent_b)) = (a.parent(), b.parent())
            && let (Ok(canon_pa), Ok(canon_pb)) = (
                fs::canonicalize(non_empty_dir(parent_a)),
                fs::canonicalize(non_empty_dir(parent_b)),
            )
        {
            return canon_pa == canon_pb;
        }
    }

    let norm_a = normalize_lexical(a);
    let norm_b = normalize_lexical(b);
    os_segments_equal(
        norm_a.to_string_lossy().as_ref(),
        norm_b.to_string_lossy().as_ref(),
    )
}

fn non_empty_dir(path: &Path) -> &Path {
    if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn os_segments_equal(a: &str, b: &str) -> bool {
    #[cfg(windows)]
    {
        a.eq_ignore_ascii_case(b)
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}
