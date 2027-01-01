use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::settings::ConflictPolicy;
use museum_image_generator_lib::services::file_ops::{
    AppCacheDir, OutputNamingOptions, OutputPathResolution, SaveImagesTarget, clear_cache_dir,
    ensure_writable_dir, resolve_output_path, save_images_to_target, write_bytes_atomically,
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

#[test]
fn clear_cache_dir_returns_zero_for_missing_or_empty_directory() {
    let dir = TempTestDir::new();
    let missing = dir.path().join("does-not-exist");

    let freed_missing = clear_cache_dir(&missing).expect("missing cache dir should return 0");
    assert_eq!(freed_missing, 0);
    assert!(!missing.exists());

    let empty = dir.path().join("empty-cache");
    fs::create_dir_all(&empty).expect("create empty cache dir");
    let freed_empty = clear_cache_dir(&empty).expect("empty cache dir should return 0");
    assert_eq!(freed_empty, 0);
    assert!(empty.is_dir());
}

#[test]
fn clear_cache_dir_removes_nested_entries_counts_bytes_and_preserves_root() {
    let dir = TempTestDir::new();
    let cache_root = dir.path().join("app-cache");
    let previews = cache_root.join("previews");
    let yt_session = cache_root.join("yt_sessions").join("session-01");
    fs::create_dir_all(&previews).expect("create previews dir");
    fs::create_dir_all(&yt_session).expect("create yt_sessions dir");

    fs::write(previews.join("thumb.png"), vec![1u8; 128]).expect("seed preview file");
    fs::write(yt_session.join("frame.jpg"), vec![2u8; 256]).expect("seed yt frame file");
    fs::write(cache_root.join("stray.tmp"), vec![3u8; 64]).expect("seed root temp file");

    let cache = AppCacheDir::new(cache_root.clone());
    assert_eq!(cache.path(), cache_root.as_path());

    let freed = cache.clear().expect("clear populated cache");
    assert_eq!(freed, 128 + 256 + 64);
    assert!(
        cache_root.is_dir(),
        "cache root directory must remain intact"
    );
    assert_eq!(
        fs::read_dir(&cache_root)
            .expect("read cleared cache root")
            .count(),
        0
    );

    let freed_again = cache.clear().expect("second clear should succeed with 0");
    assert_eq!(freed_again, 0);
}

#[test]
fn clear_cache_dir_rejects_invalid_paths_and_non_directory_targets() {
    let dir = TempTestDir::new();

    assert!(matches!(
        clear_cache_dir(Path::new("")),
        Err(AppError::ErrValidation(_))
    ));
    assert!(matches!(
        clear_cache_dir(Path::new("   ")),
        Err(AppError::ErrValidation(_))
    ));
    assert!(matches!(
        clear_cache_dir(Path::new("cache\0bad")),
        Err(AppError::ErrValidation(_))
    ));

    let file_target = dir.path().join("cache-file.bin");
    fs::write(&file_target, b"not-a-dir").expect("seed file");
    assert!(matches!(
        clear_cache_dir(&file_target),
        Err(AppError::ErrOutputNotWritable(_))
    ));
}

#[cfg(windows)]
fn create_test_dir_link(target: &Path, link: &Path) -> bool {
    if std::os::windows::fs::symlink_dir(target, link).is_ok() {
        return true;
    }
    std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|out| out.status.success())
}

#[cfg(unix)]
fn create_test_dir_link(target: &Path, link: &Path) -> bool {
    std::os::unix::fs::symlink(target, link).is_ok()
}

#[test]
fn clear_cache_dir_never_traverses_symlinks_or_junctions() {
    let dir = TempTestDir::new();
    let external = dir.path().join("external-user-data");
    let external_file = external.join("important.txt");
    fs::create_dir_all(&external).expect("create external dir");
    fs::write(&external_file, b"do-not-delete").expect("seed external file");

    // 1. Passing a symlink/junction directly as cache_dir must be rejected.
    let root_link = dir.path().join("linked-cache-root");
    assert!(
        create_test_dir_link(&external, &root_link),
        "must be able to create directory link/junction for symlink-safety test"
    );
    let root_err = clear_cache_dir(&root_link).expect_err("linked cache root must be rejected");
    assert!(matches!(root_err, AppError::ErrOutputNotWritable(_)));
    assert_eq!(
        fs::read(&external_file).expect("external file preserved"),
        b"do-not-delete"
    );
    let _ = fs::remove_dir(&root_link).or_else(|_| fs::remove_file(&root_link));

    // 2. A symlink/junction inside cache_dir must be unlinked without touching its target.
    let cache_root = dir.path().join("real-cache-root");
    fs::create_dir_all(&cache_root).expect("create real cache root");
    fs::write(cache_root.join("local.tmp"), b"12345").expect("seed local cache file");
    let nested_link = cache_root.join("linked-external");
    assert!(
        create_test_dir_link(&external, &nested_link),
        "must be able to create nested directory link/junction"
    );

    let freed = clear_cache_dir(&cache_root).expect("clear cache with nested link");
    assert_eq!(freed, 5, "only local regular file bytes should be counted");
    assert!(!nested_link.exists(), "link entry itself should be removed");
    assert_eq!(
        fs::read(&external_file).expect("external target must remain untouched"),
        b"do-not-delete"
    );
}

#[test]
fn save_images_single_file_writes_atomically_and_handles_same_path_noop() {
    let dir = TempTestDir::new();
    let src = dir.path().join("photo_compressed.jpg");
    fs::write(&src, b"jpeg-payload-bytes").expect("seed source");

    let dst = dir.path().join("exported").join("final.jpg");
    let res = save_images_to_target(&SaveImagesTarget::SingleFile {
        source_path: src.to_string_lossy().into_owned(),
        destination_path: dst.to_string_lossy().into_owned(),
    })
    .expect("single file save");

    assert_eq!(res.saved_count, 1);
    assert!(res.failures.is_empty());
    assert_eq!(res.saved_paths, vec![dst.to_string_lossy().into_owned()]);
    assert_eq!(fs::read(&dst).expect("read saved"), b"jpeg-payload-bytes");

    // Saving onto the exact same path is a clean no-op that preserves bytes.
    let same = save_images_to_target(&SaveImagesTarget::SingleFile {
        source_path: src.to_string_lossy().into_owned(),
        destination_path: src.to_string_lossy().into_owned(),
    })
    .expect("same-path save");
    assert_eq!(same.saved_count, 1);
    assert!(same.failures.is_empty());
    assert_eq!(
        fs::read(&src).expect("source intact"),
        b"jpeg-payload-bytes"
    );
}

#[test]
fn save_images_directory_applies_auto_rename_on_collision_and_same_folder() {
    let dir = TempTestDir::new();
    let src_dir = dir.path().join("work");
    let out_dir = dir.path().join("exports");
    fs::create_dir_all(&src_dir).expect("create src dir");
    fs::create_dir_all(&out_dir).expect("create out dir");

    let a = src_dir.join("a_compressed.png");
    let b = src_dir.join("b_compressed.webp");
    fs::write(&a, b"png-bytes").expect("seed a");
    fs::write(&b, b"webp-bytes").expect("seed b");

    // Pre-seed a collision in out_dir for a_compressed.png
    let existing = out_dir.join("a_compressed.png");
    fs::write(&existing, b"existing-file").expect("seed collision");

    let res = save_images_to_target(&SaveImagesTarget::Directory {
        source_paths: vec![
            a.to_string_lossy().into_owned(),
            b.to_string_lossy().into_owned(),
        ],
        destination_dir: out_dir.to_string_lossy().into_owned(),
    })
    .expect("batch save into out_dir");

    assert_eq!(res.saved_count, 2);
    assert!(res.failures.is_empty());
    assert_eq!(
        fs::read(&existing).expect("existing untouched"),
        b"existing-file"
    );
    assert_eq!(
        fs::read(out_dir.join("a_compressed (1).png")).expect("auto-renamed a"),
        b"png-bytes"
    );
    assert_eq!(
        fs::read(out_dir.join("b_compressed.webp")).expect("saved b"),
        b"webp-bytes"
    );

    // Saving into the SAME folder as the source also auto-renames without clobbering source.
    let same_dir_res = save_images_to_target(&SaveImagesTarget::Directory {
        source_paths: vec![a.to_string_lossy().into_owned()],
        destination_dir: src_dir.to_string_lossy().into_owned(),
    })
    .expect("save into same folder");

    assert_eq!(same_dir_res.saved_count, 1);
    assert!(same_dir_res.failures.is_empty());
    assert_eq!(
        fs::read(src_dir.join("a_compressed (1).png")).expect("same-folder auto-rename"),
        b"png-bytes"
    );
}

#[test]
fn save_images_directory_records_partial_failures_without_aborting_batch() {
    let dir = TempTestDir::new();
    let out_dir = dir.path().join("dest");
    let valid = dir.path().join("valid.jpg");
    let missing = dir.path().join("missing.jpg");
    fs::write(&valid, b"good-jpg").expect("seed valid");

    let res = save_images_to_target(&SaveImagesTarget::Directory {
        source_paths: vec![
            missing.to_string_lossy().into_owned(),
            valid.to_string_lossy().into_owned(),
        ],
        destination_dir: out_dir.to_string_lossy().into_owned(),
    })
    .expect("partial batch save");

    assert_eq!(res.saved_count, 1);
    assert_eq!(res.failures.len(), 1);
    assert_eq!(res.failures[0].source_path, missing.to_string_lossy());
    assert_eq!(res.failures[0].error_code, "ErrOutputNotWritable");
    assert_eq!(
        fs::read(out_dir.join("valid.jpg")).expect("valid file still saved"),
        b"good-jpg"
    );
}

fn encode_test_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[test]
fn save_images_base64_file_writes_atomically_and_auto_optimizes_jpeg_under_max_bytes() {
    let dir = TempTestDir::new();

    // Build a noisy 320x180 PNG whose raw PNG bytes exceed a tight max_bytes cap.
    let mut img = image::RgbImage::new(320, 180);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = image::Rgb([
            ((x * 37 + y * 13) % 256) as u8,
            ((x * 11 + y * 53) % 256) as u8,
            ((x * 29 + y * 7) % 256) as u8,
        ]);
    }
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .expect("encode test png");
    let png_data_url = format!("data:image/png;base64,{}", encode_test_base64(&png_bytes));

    // 1. Direct PNG atomic write when within cap.
    let png_dst = dir.path().join("export.png");
    let ok_res = save_images_to_target(&SaveImagesTarget::Base64File {
        data_base64: png_data_url.clone(),
        destination_path: png_dst.to_string_lossy().into_owned(),
        max_bytes: Some(2 * 1024 * 1024),
        auto_optimize_jpeg: false,
    })
    .expect("save png within limit");
    assert_eq!(ok_res.saved_count, 1);
    assert_eq!(fs::read(&png_dst).expect("read png"), png_bytes);

    // 2. Rejects PNG exceeding max_bytes when auto_optimize_jpeg is false.
    let tight_cap = png_bytes.len().saturating_sub(100);
    let err = save_images_to_target(&SaveImagesTarget::Base64File {
        data_base64: png_data_url.clone(),
        destination_path: dir
            .path()
            .join("too_big.png")
            .to_string_lossy()
            .into_owned(),
        max_bytes: Some(tight_cap),
        auto_optimize_jpeg: false,
    })
    .expect_err("must reject over-limit png without auto_optimize_jpeg");
    assert_eq!(err.code(), "ErrValidation");

    // 3. Auto-optimizes to JPEG strictly under max_bytes when auto_optimize_jpeg is true.
    let jpg_dst = dir.path().join("optimized.jpg");
    let opt_res = save_images_to_target(&SaveImagesTarget::Base64File {
        data_base64: png_data_url,
        destination_path: jpg_dst.to_string_lossy().into_owned(),
        max_bytes: Some(tight_cap),
        auto_optimize_jpeg: true,
    })
    .expect("auto-optimize jpeg under cap");
    assert_eq!(opt_res.saved_count, 1);
    let saved_jpg = fs::read(&jpg_dst).expect("read optimized jpg");
    assert!(saved_jpg.len() < tight_cap);
    assert_eq!(&saved_jpg[0..2], &[0xFF, 0xD8], "must be valid JPEG header");
}
