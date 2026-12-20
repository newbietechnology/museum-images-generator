use crate::model::error::AppError;
use crate::model::settings::ConflictPolicy;
use crate::utils::path::{
    MAX_FILENAME_SUFFIX_LEN, format_filename, format_numbered_filename, format_output_stem,
    is_invalid_filename_char, is_valid_filename_suffix, normalize_extension,
};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

/// Upper bound on `Auto-rename (N)` collision attempts to guarantee termination.
pub const MAX_AUTO_RENAME_ATTEMPTS: u32 = 10_000;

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
