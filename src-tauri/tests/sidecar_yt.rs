use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::services::model_manager::download::{
    DiskSpaceChecker, compute_file_sha256,
};
use museum_image_generator_lib::services::sidecar_yt::{
    MAX_DOWNLOAD_FILESIZE_MB, SidecarKind, SidecarOutput, SidecarRunOptions, StreamingLineCapture,
    YT_SESSIONS_SUBDIR, YtSessionTempDir, YtSidecarRunner, YtdlpReleaseClient, YtdlpReleaseInfo,
    build_caption_args, build_download_args, build_metadata_args, is_allowed_ytdlp_release_url,
    map_ytdlp_stderr_to_error, parse_sha256sums_for_asset, parse_ytdlp_progress_line,
    resolve_override_binary, run_binary_with_options, sweep_stale_yt_sessions, update_ytdlp_binary,
    verify_ffmpeg_lgpl_banner,
};
use std::fs;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[test]
fn build_metadata_args_enforces_no_playlist_and_option_terminator() {
    let url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
    let args = build_metadata_args(url);

    assert!(args.iter().any(|arg| arg == "--dump-single-json"));
    assert!(args.iter().any(|arg| arg == "--no-playlist"));
    assert!(args.iter().any(|arg| arg == "--skip-download"));
    assert!(args.iter().any(|arg| arg == "--no-warnings"));

    let sep_idx = args
        .iter()
        .position(|arg| arg == "--")
        .expect("yt-dlp metadata args must include '--' option terminator");
    assert_eq!(args.get(sep_idx + 1).map(String::as_str), Some(url));
    assert_eq!(args.len(), sep_idx + 2);
}

#[test]
fn map_ytdlp_stderr_classifies_unavailable_offline_and_validation_errors() {
    let private_err = map_ytdlp_stderr_to_error(
        "ERROR: [youtube] dQw4w9WgXcQ: Private video. Sign in if you've been granted access",
    );
    assert!(matches!(private_err, AppError::ErrYtUnavailable(_)));

    let unavailable_err =
        map_ytdlp_stderr_to_error("ERROR: [youtube] dQw4w9WgXcQ: Video unavailable");
    assert!(matches!(unavailable_err, AppError::ErrYtUnavailable(_)));

    let age_err = map_ytdlp_stderr_to_error(
        "ERROR: [youtube] dQw4w9WgXcQ: Sign in to confirm your age. This video may be inappropriate",
    );
    assert!(matches!(age_err, AppError::ErrYtUnavailable(_)));

    let dns_err = map_ytdlp_stderr_to_error(
        "ERROR: Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>",
    );
    assert_eq!(dns_err, AppError::ErrNetworkOffline);

    let conn_err = map_ytdlp_stderr_to_error("ERROR: Connection refused while connecting to host");
    assert_eq!(conn_err, AppError::ErrNetworkOffline);

    let http_404_err = map_ytdlp_stderr_to_error(
        "ERROR: [youtube] dQw4w9WgXcQ: Unable to download webpage: HTTP Error 404: Not Found",
    );
    assert!(
        matches!(http_404_err, AppError::ErrYtUnavailable(_)),
        "HTTP 404 inside webpage download error must classify as ErrYtUnavailable, got {http_404_err:?}"
    );

    let http_403_err =
        map_ytdlp_stderr_to_error("ERROR: Unable to download webpage: HTTP Error 403: Forbidden");
    assert!(
        matches!(http_403_err, AppError::ErrYtUnavailable(_)),
        "HTTP 403 must classify as ErrYtUnavailable, got {http_403_err:?}"
    );

    let invalid_err = map_ytdlp_stderr_to_error("ERROR: Unsupported URL: https://example.com");
    assert!(matches!(invalid_err, AppError::ErrValidation(_)));
}

#[test]
fn verify_ffmpeg_lgpl_banner_accepts_lgpl_and_rejects_gpl() {
    let lgpl_banner = "\
ffmpeg version n8.1.3-lgpl Copyright (c) 2000-2026 the FFmpeg developers
configuration: --enable-shared --disable-gpl --enable-version3";
    assert!(verify_ffmpeg_lgpl_banner(lgpl_banner).is_ok());

    let gpl_banner = "\
ffmpeg version n8.1.3-gpl Copyright (c) 2000-2026 the FFmpeg developers
configuration: --enable-gpl --enable-libx264 --enable-libx265";
    let err =
        verify_ffmpeg_lgpl_banner(gpl_banner).expect_err("GPL ffmpeg banner must be rejected");
    assert!(matches!(err, AppError::ErrValidation(_)));

    let empty_err =
        verify_ffmpeg_lgpl_banner("   ").expect_err("empty ffmpeg banner must be rejected");
    assert!(matches!(empty_err, AppError::ErrValidation(_)));

    let fake_err = verify_ffmpeg_lgpl_banner("hello world")
        .expect_err("arbitrary text without ffmpeg version/configuration must be rejected");
    assert!(matches!(fake_err, AppError::ErrValidation(_)));
}

#[test]
fn resolve_override_binary_finds_existing_file_under_app_data_bin() {
    let temp_root = std::env::temp_dir().join(format!("mig-sidecar-test-{}", Uuid::new_v4()));
    let bin_dir = temp_root.join("bin");
    fs::create_dir_all(&bin_dir).expect("create temp bin dir");

    assert_eq!(
        resolve_override_binary(&temp_root, SidecarKind::YtDlp),
        None
    );
    assert_eq!(
        resolve_override_binary(&temp_root, SidecarKind::Ffmpeg),
        None
    );

    let ytdlp_path = bin_dir.join(SidecarKind::YtDlp.executable_name());
    fs::write(&ytdlp_path, b"fake-binary").expect("write temp override binary");

    assert_eq!(
        resolve_override_binary(&temp_root, SidecarKind::YtDlp),
        Some(ytdlp_path)
    );
    assert_eq!(
        resolve_override_binary(&temp_root, SidecarKind::Ffmpeg),
        None
    );

    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
fn yt_session_temp_dir_creates_isolated_uuid_layout_and_drops_cleanly() {
    let cache_root = std::env::temp_dir().join(format!("mig-yt-session-{}", Uuid::new_v4()));
    fs::create_dir_all(&cache_root).expect("create cache root");

    let root_dir;
    {
        let session = YtSessionTempDir::create(&cache_root).expect("create yt session");
        assert!(Uuid::parse_str(session.session_id()).is_ok());
        assert_eq!(
            session.root_dir(),
            cache_root
                .join(YT_SESSIONS_SUBDIR)
                .join(session.session_id())
        );
        assert!(session.media_dir().is_dir());
        assert!(session.frames_dir().is_dir());
        root_dir = session.root_dir().to_path_buf();

        let video_file = session.media_dir().join("video.mp4");
        let caption_file = session.media_dir().join("video.en.vtt");
        let frame_file = session.frames_dir().join("frame_0001.jpg");
        fs::write(&video_file, vec![1u8; 2048]).expect("write video");
        fs::write(
            &caption_file,
            b"WEBVTT\n\n00:00:00.000 --> 00:00:01.000\nHi\n",
        )
        .expect("write caption");
        fs::write(&frame_file, b"jpeg-bytes").expect("write frame");

        let freed = session.delete_video_files().expect("delete video files");
        assert_eq!(freed, 2048);
        assert!(!video_file.exists(), "raw video file must be deleted");
        assert!(
            caption_file.exists(),
            "captions file should stay until drop"
        );
        assert!(
            frame_file.exists(),
            "extracted frames should stay until drop"
        );
    }

    assert!(
        !root_dir.exists(),
        "Drop must automatically delete the entire UUID session directory"
    );
    let _ = fs::remove_dir_all(&cache_root);
}

#[test]
fn yt_session_temp_dir_cleanup_is_idempotent_and_drop_handles_unwind() {
    let cache_root = std::env::temp_dir().join(format!("mig-yt-unwind-{}", Uuid::new_v4()));
    fs::create_dir_all(&cache_root).expect("create cache root");

    let session = YtSessionTempDir::create(&cache_root).expect("create yt session");
    let root_dir = session.root_dir().to_path_buf();
    fs::write(session.media_dir().join("video.webm"), vec![7u8; 512]).expect("write video");

    let freed_first = session.cleanup().expect("first cleanup");
    assert_eq!(freed_first, 512);
    assert!(!root_dir.exists());
    let freed_second = session.cleanup().expect("second cleanup is idempotent");
    assert_eq!(freed_second, 0);
    drop(session);

    let unwind_session = YtSessionTempDir::create(&cache_root).expect("create unwind session");
    let unwind_root = unwind_session.root_dir().to_path_buf();
    fs::write(unwind_session.media_dir().join("video.mp4"), vec![9u8; 256]).expect("write video");

    let unwind_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _guard = unwind_session;
        panic!("simulated crash unwind");
    }));
    assert!(unwind_res.is_err());
    assert!(
        !unwind_root.exists(),
        "Drop must delete temp session even during panic unwind"
    );

    let _ = fs::remove_dir_all(&cache_root);
}

#[test]
fn sweep_stale_yt_sessions_removes_orphan_dirs_and_handles_missing_root() {
    let cache_root = std::env::temp_dir().join(format!("mig-yt-sweep-{}", Uuid::new_v4()));
    fs::create_dir_all(&cache_root).expect("create cache root");

    assert_eq!(
        sweep_stale_yt_sessions(&cache_root).expect("sweep missing yt_sessions"),
        0
    );

    let sibling = cache_root.join("previews");
    fs::create_dir_all(&sibling).expect("create previews sibling");
    let sibling_file = sibling.join("thumb.webp");
    fs::write(&sibling_file, b"keep-me").expect("write sibling");

    let orphan_a = cache_root
        .join(YT_SESSIONS_SUBDIR)
        .join(Uuid::new_v4().to_string())
        .join("media");
    let orphan_b = cache_root
        .join(YT_SESSIONS_SUBDIR)
        .join(Uuid::new_v4().to_string());
    fs::create_dir_all(&orphan_a).expect("create orphan a");
    fs::create_dir_all(&orphan_b).expect("create orphan b");
    fs::write(orphan_a.join("stale.mp4"), vec![0u8; 1024]).expect("write stale a");
    fs::write(orphan_b.join("leftover.part"), vec![0u8; 256]).expect("write stale b");

    let freed = sweep_stale_yt_sessions(&cache_root).expect("sweep stale sessions");
    assert_eq!(freed, 1280);
    assert!(!orphan_a.exists());
    assert!(!orphan_b.exists());
    assert!(
        sibling_file.exists(),
        "startup sweep must never touch sibling cache folders like previews/"
    );

    let _ = fs::remove_dir_all(&cache_root);
}

#[test]
fn build_download_args_enforces_720p_cap_video_only_sections_and_option_terminator() {
    let url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
    let media_dir = Path::new("C:\\cache\\yt_sessions\\abc\\media");
    let ffmpeg_dir = Path::new("C:\\app\\binaries");
    let sections = vec!["*0-60".to_string(), "*1800-1860".to_string()];

    let args = build_download_args(
        url,
        media_dir,
        &sections,
        720,
        MAX_DOWNLOAD_FILESIZE_MB,
        Some(ffmpeg_dir),
    );

    let fmt_idx = args
        .iter()
        .position(|a| a == "--format")
        .expect("must specify --format");
    assert!(
        args[fmt_idx + 1].contains("height<=720"),
        "format selector must cap height<=720, got {}",
        args[fmt_idx + 1]
    );
    assert!(args.iter().any(|a| a == "--no-playlist"));
    assert!(
        !args
            .iter()
            .any(|a| a == "--write-subs" || a == "--write-auto-subs"),
        "video download args must not couple subtitle flags"
    );
    assert!(args.iter().any(|a| a == "--newline"));
    assert!(args.iter().any(|a| a == "--max-filesize"));
    assert!(args.iter().any(|a| a == "512M"));
    assert!(args.iter().any(|a| a == "--ffmpeg-location"));
    assert_eq!(
        args.iter()
            .filter(|a| a.as_str() == "--download-sections")
            .count(),
        2
    );

    let sep_idx = args
        .iter()
        .position(|a| a == "--")
        .expect("must include '--' option terminator");
    assert_eq!(args.get(sep_idx + 1).map(String::as_str), Some(url));
    assert_eq!(args.len(), sep_idx + 2);
}

#[test]
fn build_caption_args_targets_single_language_without_downloading_video() {
    let url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
    let media_dir = Path::new("C:\\cache\\yt_sessions\\abc\\media");

    let args = build_caption_args(url, media_dir, "id");

    assert!(args.iter().any(|a| a == "--skip-download"));
    assert!(args.iter().any(|a| a == "--no-playlist"));
    assert!(args.iter().any(|a| a == "--write-subs"));
    assert!(args.iter().any(|a| a == "--write-auto-subs"));
    let lang_idx = args
        .iter()
        .position(|a| a == "--sub-langs")
        .expect("must specify --sub-langs");
    assert_eq!(args.get(lang_idx + 1).map(String::as_str), Some("id"));

    let sep_idx = args
        .iter()
        .position(|a| a == "--")
        .expect("must include '--' option terminator");
    assert_eq!(args.get(sep_idx + 1).map(String::as_str), Some(url));
    assert_eq!(args.len(), sep_idx + 2);
}

#[test]
fn parse_ytdlp_progress_line_handles_template_fallback_and_clamping() {
    let pct = parse_ytdlp_progress_line("MIG_PROGRESS| 42.5%|4250|10000|NA")
        .expect("must parse percent template");
    assert!((pct - 0.425).abs() < 1e-4);

    let by_bytes = parse_ytdlp_progress_line("MIG_PROGRESS|NA|2500|NA|10000")
        .expect("must fall back to downloaded/estimate ratio");
    assert!((by_bytes - 0.25).abs() < 1e-4);

    let clamped =
        parse_ytdlp_progress_line("MIG_PROGRESS|120.0%|120|100|100").expect("must clamp > 100%");
    assert!((clamped - 1.0).abs() < 1e-6);

    let standard = parse_ytdlp_progress_line("[download]  73.2% of ~12.40MiB at 2.10MiB/s")
        .expect("must parse standard yt-dlp progress line");
    assert!((standard - 0.732).abs() < 1e-4);

    assert_eq!(parse_ytdlp_progress_line("[youtube] Extracting URL"), None);
}

#[test]
fn streaming_line_capture_splits_cr_lf_and_bounds_tail() {
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_cb = Arc::clone(&seen);
    let callback = Arc::new(move |line: &str| {
        seen_cb.lock().expect("lock seen").push(line.to_string());
    });

    let mut capture = StreamingLineCapture::new(64, Some(callback));
    capture.push_bytes(b"first\rsecond\r\nthird\npart");
    capture.push_bytes(b"ial\r");
    capture.push_bytes(&[b'x'; 200]);
    capture.finish();

    let lines = seen.lock().expect("lock seen");
    assert_eq!(lines[0], "first");
    assert_eq!(lines[1], "second");
    assert_eq!(lines[2], "third");
    assert_eq!(lines[3], "partial");
    assert_eq!(lines[4].len(), 200);

    let tail = capture.into_tail_string();
    assert!(
        tail.len() <= 64,
        "retained diagnostic tail must stay bounded (got {} bytes)",
        tail.len()
    );
}

#[test]
fn run_binary_with_options_cancels_promptly_and_kills_child_process() {
    let cancel = CancellationToken::new();
    let cancel_trigger = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        cancel_trigger.cancel();
    });

    #[cfg(windows)]
    let (program, args) = (
        Path::new("cmd.exe"),
        vec!["/C".to_string(), "ping -n 10 127.0.0.1 >nul".to_string()],
    );
    #[cfg(not(windows))]
    let (program, args) = (Path::new("sleep"), vec!["10".to_string()]);

    let start = Instant::now();
    let result = run_binary_with_options(
        program,
        &args,
        SidecarRunOptions {
            timeout: Duration::from_secs(10),
            cancel,
            on_line: None,
        },
    );
    let elapsed = start.elapsed();

    assert_eq!(result, Err(AppError::ErrCancelled));
    assert!(
        elapsed < Duration::from_secs(1),
        "cancellation must kill child process within <= 1s, took {elapsed:?}"
    );
}

struct MockDiskChecker {
    available_bytes: u64,
}

impl DiskSpaceChecker for MockDiskChecker {
    fn available_bytes(&self, _path: &Path) -> Result<u64, AppError> {
        Ok(self.available_bytes)
    }
}

struct MockYtdlpReleaseClient {
    release: YtdlpReleaseInfo,
    checksums_text: String,
    binary_bytes: Vec<u8>,
    download_calls: Arc<AtomicUsize>,
}

impl YtdlpReleaseClient for MockYtdlpReleaseClient {
    fn fetch_latest_release<'a>(
        &'a self,
    ) -> Pin<Box<dyn Future<Output = Result<YtdlpReleaseInfo, AppError>> + Send + 'a>> {
        let info = self.release.clone();
        Box::pin(async move { Ok(info) })
    }

    fn fetch_checksums_text<'a>(
        &'a self,
        _url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, AppError>> + Send + 'a>> {
        let text = self.checksums_text.clone();
        Box::pin(async move { Ok(text) })
    }

    fn download_binary_to_part<'a>(
        &'a self,
        _url: &'a str,
        part_path: &'a Path,
    ) -> Pin<Box<dyn Future<Output = Result<u64, AppError>> + Send + 'a>> {
        let bytes = self.binary_bytes.clone();
        let target = part_path.to_path_buf();
        let calls = Arc::clone(&self.download_calls);
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            fs::write(&target, &bytes).expect("write mock .part binary");
            Ok(bytes.len() as u64)
        })
    }
}

struct MockVersionRunner {
    responses: Arc<Mutex<Vec<SidecarOutput>>>,
}

impl MockVersionRunner {
    fn with_outputs(outputs: Vec<SidecarOutput>) -> Self {
        Self {
            responses: Arc::new(Mutex::new(outputs)),
        }
    }
}

impl YtSidecarRunner for MockVersionRunner {
    fn run_ytdlp<'a>(
        &'a self,
        _args: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        let responses = Arc::clone(&self.responses);
        Box::pin(async move {
            let mut guard = responses.lock().expect("lock responses");
            if guard.is_empty() {
                Ok(SidecarOutput {
                    stdout: String::new(),
                    stderr: "unexpected call".to_string(),
                    exit_code: 1,
                })
            } else {
                Ok(guard.remove(0))
            }
        })
    }

    fn run_sidecar<'a>(
        &'a self,
        _kind: SidecarKind,
        args: &'a [String],
        _options: SidecarRunOptions,
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        self.run_ytdlp(args)
    }
}

#[test]
fn is_allowed_ytdlp_release_url_accepts_github_and_rejects_untrusted_hosts() {
    assert!(is_allowed_ytdlp_release_url(
        "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest"
    ));
    assert!(is_allowed_ytdlp_release_url(
        "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe"
    ));
    assert!(is_allowed_ytdlp_release_url(
        "https://objects.githubusercontent.com/github-production-release-asset/yt-dlp.exe"
    ));
    assert!(is_allowed_ytdlp_release_url(
        "https://release-assets.githubusercontent.com/github-production-release-asset/yt-dlp.exe"
    ));

    for bad in [
        "http://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe",
        "https://evilgithub.com/yt-dlp.exe",
        "https://example.com/yt-dlp.exe",
        "https://127.0.0.1/yt-dlp.exe",
        "https://user@github.com/yt-dlp/yt-dlp",
        "https://github.com:8443/yt-dlp/yt-dlp",
    ] {
        assert!(
            !is_allowed_ytdlp_release_url(bad),
            "must reject untrusted release URL '{bad}'"
        );
    }
}

#[test]
fn parse_sha256sums_for_asset_matches_windows_exe_and_rejects_invalid_hex() {
    let valid_hash = "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6";
    let sums = format!(
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  yt-dlp\n\
         {valid_hash}  yt-dlp.exe\n\
         bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb *yt-dlp_x86.exe\n"
    );
    assert_eq!(
        parse_sha256sums_for_asset(&sums, "yt-dlp.exe").as_deref(),
        Some(valid_hash)
    );
    assert_eq!(
        parse_sha256sums_for_asset(&sums, "yt-dlp_x86.exe").as_deref(),
        Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
    );
    assert_eq!(parse_sha256sums_for_asset(&sums, "missing.exe"), None);
    assert_eq!(
        parse_sha256sums_for_asset("not-a-valid-sha256  yt-dlp.exe\n", "yt-dlp.exe"),
        None
    );
}

#[tokio::test]
async fn update_ytdlp_binary_verifies_sha256_promotes_atomically_and_returns_version() {
    let app_data = std::env::temp_dir().join(format!("mig-update-ok-{}", Uuid::new_v4()));
    fs::create_dir_all(&app_data).expect("create app_data");

    let payload = b"fake-verified-yt-dlp-binary-v2026-12-31".to_vec();
    let hash_probe = app_data.join("probe.bin");
    fs::write(&hash_probe, &payload).expect("write probe");
    let expected_sha = compute_file_sha256(&hash_probe).expect("compute sha256");
    let _ = fs::remove_file(&hash_probe);

    let asset = SidecarKind::YtDlp.executable_name();
    let download_calls = Arc::new(AtomicUsize::new(0));
    let client = MockYtdlpReleaseClient {
        release: YtdlpReleaseInfo {
            version: "2026.12.31".to_string(),
            binary_url: format!(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.31/{asset}"
            ),
            checksums_url:
                "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.31/SHA2-256SUMS"
                    .to_string(),
            expected_bytes: Some(payload.len() as u64),
        },
        checksums_text: format!("{expected_sha}  {asset}\n"),
        binary_bytes: payload.clone(),
        download_calls: Arc::clone(&download_calls),
    };
    let runner = MockVersionRunner::with_outputs(vec![
        SidecarOutput {
            stdout: "2026.12.12\n".to_string(),
            stderr: String::new(),
            exit_code: 0,
        },
        SidecarOutput {
            stdout: "2026.12.31\n".to_string(),
            stderr: String::new(),
            exit_code: 0,
        },
    ]);
    let disk = MockDiskChecker {
        available_bytes: 512 * 1024 * 1024,
    };

    let version = update_ytdlp_binary(&app_data, &client, &runner, &disk)
        .await
        .expect("verified yt-dlp update must succeed");
    assert_eq!(version, "2026.12.31");
    assert_eq!(download_calls.load(Ordering::SeqCst), 1);

    let promoted = app_data.join("bin").join(asset);
    assert_eq!(fs::read(&promoted).expect("read promoted"), payload);
    assert!(!app_data.join("bin").join(format!("{asset}.part")).exists());
    assert!(!app_data.join("bin").join(format!("{asset}.bak")).exists());

    let _ = fs::remove_dir_all(&app_data);
}

#[tokio::test]
async fn update_ytdlp_binary_deletes_part_on_checksum_mismatch_without_touching_existing_override()
{
    let app_data = std::env::temp_dir().join(format!("mig-update-tamper-{}", Uuid::new_v4()));
    let bin_dir = app_data.join("bin");
    fs::create_dir_all(&bin_dir).expect("create bin dir");

    let asset = SidecarKind::YtDlp.executable_name();
    let existing_path = bin_dir.join(asset);
    fs::write(&existing_path, b"known-good-previous-binary").expect("write existing");

    let client = MockYtdlpReleaseClient {
        release: YtdlpReleaseInfo {
            version: "2026.12.31".to_string(),
            binary_url: format!(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.31/{asset}"
            ),
            checksums_url:
                "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.31/SHA2-256SUMS"
                    .to_string(),
            expected_bytes: Some(16),
        },
        checksums_text: format!(
            "0000000000000000000000000000000000000000000000000000000000000000  {asset}\n"
        ),
        binary_bytes: b"tampered-payload".to_vec(),
        download_calls: Arc::new(AtomicUsize::new(0)),
    };
    let runner = MockVersionRunner::with_outputs(vec![SidecarOutput {
        stdout: "2026.12.12\n".to_string(),
        stderr: String::new(),
        exit_code: 0,
    }]);
    let disk = MockDiskChecker {
        available_bytes: 512 * 1024 * 1024,
    };

    let err = update_ytdlp_binary(&app_data, &client, &runner, &disk)
        .await
        .expect_err("tampered payload must fail checksum");
    assert!(matches!(err, AppError::ErrModelChecksum(_)));
    assert!(!bin_dir.join(format!("{asset}.part")).exists());
    assert_eq!(
        fs::read(&existing_path).expect("read existing override"),
        b"known-good-previous-binary"
    );

    let _ = fs::remove_dir_all(&app_data);
}

#[tokio::test]
async fn update_ytdlp_binary_skips_download_when_current_version_matches_latest() {
    let app_data = std::env::temp_dir().join(format!("mig-update-same-{}", Uuid::new_v4()));
    fs::create_dir_all(&app_data).expect("create app_data");

    let asset = SidecarKind::YtDlp.executable_name();
    let download_calls = Arc::new(AtomicUsize::new(0));
    let client = MockYtdlpReleaseClient {
        release: YtdlpReleaseInfo {
            version: "2026.12.12".to_string(),
            binary_url: format!(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/{asset}"
            ),
            checksums_url:
                "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/SHA2-256SUMS"
                    .to_string(),
            expected_bytes: Some(16),
        },
        checksums_text: String::new(),
        binary_bytes: Vec::new(),
        download_calls: Arc::clone(&download_calls),
    };
    let runner = MockVersionRunner::with_outputs(vec![SidecarOutput {
        stdout: "2026.12.12\n".to_string(),
        stderr: String::new(),
        exit_code: 0,
    }]);
    let disk = MockDiskChecker {
        available_bytes: 512 * 1024 * 1024,
    };

    let version = update_ytdlp_binary(&app_data, &client, &runner, &disk)
        .await
        .expect("already up-to-date must succeed");
    assert_eq!(version, "2026.12.12");
    assert_eq!(download_calls.load(Ordering::SeqCst), 0);

    let _ = fs::remove_dir_all(&app_data);
}

#[tokio::test]
async fn update_ytdlp_binary_rolls_back_when_new_binary_fails_version_check() {
    let app_data = std::env::temp_dir().join(format!("mig-update-rollback-{}", Uuid::new_v4()));
    let bin_dir = app_data.join("bin");
    fs::create_dir_all(&bin_dir).expect("create bin dir");

    let asset = SidecarKind::YtDlp.executable_name();
    let existing_path = bin_dir.join(asset);
    fs::write(&existing_path, b"known-good-previous-binary").expect("write existing");

    let payload = b"broken-new-binary".to_vec();
    let hash_probe = app_data.join("probe.bin");
    fs::write(&hash_probe, &payload).expect("write probe");
    let expected_sha = compute_file_sha256(&hash_probe).expect("compute sha256");
    let _ = fs::remove_file(&hash_probe);

    let client = MockYtdlpReleaseClient {
        release: YtdlpReleaseInfo {
            version: "2026.12.31".to_string(),
            binary_url: format!(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.31/{asset}"
            ),
            checksums_url:
                "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.31/SHA2-256SUMS"
                    .to_string(),
            expected_bytes: Some(payload.len() as u64),
        },
        checksums_text: format!("{expected_sha}  {asset}\n"),
        binary_bytes: payload,
        download_calls: Arc::new(AtomicUsize::new(0)),
    };
    let runner = MockVersionRunner::with_outputs(vec![
        SidecarOutput {
            stdout: "2026.12.12\n".to_string(),
            stderr: String::new(),
            exit_code: 0,
        },
        SidecarOutput {
            stdout: String::new(),
            stderr: "Exec format error".to_string(),
            exit_code: 1,
        },
    ]);
    let disk = MockDiskChecker {
        available_bytes: 512 * 1024 * 1024,
    };

    let err = update_ytdlp_binary(&app_data, &client, &runner, &disk)
        .await
        .expect_err("failed --version smoke check must fail and roll back");
    assert!(matches!(err, AppError::ErrYtUnavailable(_)));
    assert_eq!(
        fs::read(&existing_path).expect("previous override must be restored"),
        b"known-good-previous-binary"
    );
    assert!(!bin_dir.join(format!("{asset}.bak")).exists());
    assert!(!bin_dir.join(format!("{asset}.part")).exists());

    let _ = fs::remove_dir_all(&app_data);
}
