use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::settings::ConflictPolicy;
use museum_image_generator_lib::services::file_ops::{
    OutputNamingOptions, OutputPathResolution, ensure_writable_dir, resolve_output_path,
    write_bytes_atomically,
};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("mig-file-ops-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp test dir");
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

#[test]
fn resolve_output_path_applies_suffix_template_and_extension_override() {
    let dir = TempTestDir::new();
    let source = dir.path().join("artifact.JPEG");
    fs::write(&source, b"fake").expect("seed source");

    let resolved = resolve_output_path(
        &source,
        &OutputNamingOptions {
            output_dir: None,
            suffix_pattern: "{name}_nobg",
            target_extension: Some(".PNG"),
            conflict_policy: ConflictPolicy::AutoRename,
        },
    )
    .expect("resolve output path");

    assert_eq!(
        resolved,
        OutputPathResolution::Write(dir.path().join("artifact_nobg.png"))
    );
}

#[test]
fn auto_rename_increments_suffix_and_never_overwrites_source() {
    let dir = TempTestDir::new();
    let source = dir.path().join("painting.png");
    fs::write(&source, b"original").expect("seed source");

    // Empty suffix in the same directory would collide with the source image.
    let first = resolve_output_path(
        &source,
        &OutputNamingOptions {
            output_dir: None,
            suffix_pattern: "",
            target_extension: None,
            conflict_policy: ConflictPolicy::AutoRename,
        },
    )
    .expect("auto-rename away from source");
    assert_eq!(
        first,
        OutputPathResolution::Write(dir.path().join("painting (1).png"))
    );

    // Seed `(1)` and ensure the next resolution advances to `(2)`.
    fs::write(dir.path().join("painting (1).png"), b"copy1").expect("seed copy 1");
    let second = resolve_output_path(
        &source,
        &OutputNamingOptions {
            output_dir: None,
            suffix_pattern: "",
            target_extension: None,
            conflict_policy: ConflictPolicy::AutoRename,
        },
    )
    .expect("auto-rename to (2)");
    assert_eq!(
        second,
        OutputPathResolution::Write(dir.path().join("painting (2).png"))
    );
}

#[test]
fn skip_and_overwrite_policies_respect_source_overwrite_protection() {
    let dir = TempTestDir::new();
    let source = dir.path().join("statue.png");
    let existing_output = dir.path().join("statue_compressed.png");
    fs::write(&source, b"original").expect("seed source");
    fs::write(&existing_output, b"old-output").expect("seed existing output");

    // Skip returns Skip when target already exists.
    let skipped = resolve_output_path(
        &source,
        &OutputNamingOptions {
            output_dir: None,
            suffix_pattern: "_compressed",
            target_extension: None,
            conflict_policy: ConflictPolicy::Skip,
        },
    )
    .expect("resolve skip");
    assert_eq!(skipped, OutputPathResolution::Skip(existing_output.clone()));

    // Overwrite allows replacing a separate previous output file.
    let overwritten = resolve_output_path(
        &source,
        &OutputNamingOptions {
            output_dir: None,
            suffix_pattern: "_compressed",
            target_extension: None,
            conflict_policy: ConflictPolicy::Overwrite,
        },
    )
    .expect("resolve overwrite on non-source");
    assert_eq!(overwritten, OutputPathResolution::Write(existing_output));

    // Overwrite MUST refuse to overwrite the original source image.
    let err = resolve_output_path(
        &source,
        &OutputNamingOptions {
            output_dir: None,
            suffix_pattern: "",
            target_extension: None,
            conflict_policy: ConflictPolicy::Overwrite,
        },
    )
    .expect_err("must refuse to overwrite source");
    assert!(matches!(err, AppError::ErrOutputNotWritable(_)));
}

#[test]
fn resolve_output_path_rejects_invalid_suffix_and_extension() {
    let dir = TempTestDir::new();
    let source = dir.path().join("photo.png");

    let bad_suffix = resolve_output_path(
        &source,
        &OutputNamingOptions {
            output_dir: None,
            suffix_pattern: "../escape",
            target_extension: None,
            conflict_policy: ConflictPolicy::AutoRename,
        },
    );
    assert!(matches!(bad_suffix, Err(AppError::ErrValidation(_))));

    let bad_ext = resolve_output_path(
        &source,
        &OutputNamingOptions {
            output_dir: None,
            suffix_pattern: "_out",
            target_extension: Some("png/bad"),
            conflict_policy: ConflictPolicy::AutoRename,
        },
    );
    assert!(matches!(bad_ext, Err(AppError::ErrValidation(_))));
}

#[test]
fn ensure_writable_dir_creates_nested_folder_and_rejects_file_target() {
    let dir = TempTestDir::new();
    let nested = dir.path().join("exports").join("2026");

    ensure_writable_dir(&nested).expect("nested dir should be writable");
    assert!(nested.is_dir());

    let blocking_file = dir.path().join("not-a-dir.txt");
    fs::write(&blocking_file, b"file").expect("seed blocking file");
    let err = ensure_writable_dir(&blocking_file).expect_err("file path must fail");
    assert!(matches!(err, AppError::ErrOutputNotWritable(_)));
}

#[test]
fn write_bytes_atomically_replaces_content_without_leftover_tmp_files() {
    let dir = TempTestDir::new();
    let target = dir.path().join("nested").join("result.bin");

    write_bytes_atomically(&target, b"first-version").expect("initial atomic write");
    assert_eq!(fs::read(&target).expect("read first"), b"first-version");

    write_bytes_atomically(&target, b"second-version").expect("replace atomic write");
    assert_eq!(fs::read(&target).expect("read second"), b"second-version");

    let parent = target.parent().expect("target parent");
    let entries: Vec<String> = fs::read_dir(parent)
        .expect("read parent")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["result.bin".to_string()]);
}
