use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::services::sidecar_yt::{
    SidecarKind, build_metadata_args, map_ytdlp_stderr_to_error, resolve_override_binary,
    verify_ffmpeg_lgpl_banner,
};
use std::fs;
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
