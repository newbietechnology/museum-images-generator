use museum_image_generator_lib::services::logger::{
    LOG_BACKUP_FILENAME, LOG_FILENAME, LogLevel, LogOrigin, LogRotationLimits, MAX_MESSAGE_CHARS,
    MAX_TAIL_BYTES, MAX_TAIL_LINES, append_log_entry_to_path, append_log_entry_to_path_with_limits,
    format_log_line, format_utc_timestamp, normalize_level, read_log_tail_from_path,
    sanitize_message,
};
use std::fs;
use std::path::PathBuf;
use std::thread;
use uuid::Uuid;

fn make_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mig_{label}_{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&dir).expect("temp dir should be created");
    dir
}

#[test]
fn format_utc_timestamp_handles_epoch_and_leap_year() {
    assert_eq!(format_utc_timestamp(0, 0), "1970-01-01T00:00:00.000Z");
    // 2024-02-29T23:59:59.456Z (leap day)
    assert_eq!(
        format_utc_timestamp(1_709_251_199, 456),
        "2024-02-29T23:59:59.456Z"
    );
    // 2026-12-19T04:10:00.123Z
    assert_eq!(
        format_utc_timestamp(1_797_653_400, 123),
        "2026-12-19T04:10:00.123Z"
    );
    // Clamps subsec millis > 999
    assert_eq!(format_utc_timestamp(0, 1500), "1970-01-01T00:00:00.999Z");
}

#[test]
fn normalize_level_maps_known_and_unknown_values() {
    assert_eq!(normalize_level("ERROR"), LogLevel::Error);
    assert_eq!(normalize_level("error"), LogLevel::Error);
    assert_eq!(normalize_level("WARN"), LogLevel::Warn);
    assert_eq!(normalize_level("warning"), LogLevel::Warn);
    assert_eq!(normalize_level("Info"), LogLevel::Info);
    assert_eq!(normalize_level("debug"), LogLevel::Error);
    assert_eq!(normalize_level(""), LogLevel::Error);
}

#[test]
fn sanitize_message_strips_newlines_and_redacts_secrets() {
    let raw = "Line1\r\nAuthorization: Bearer super_secret_jwt\n\
               api_key=key123 APIKEY=key456 password=\"my pass\" \
               Secret: top_secret token=tok_789 cookie=sess_abc \
               standalone bearer raw_bearer_tok and sk-proj-9999_test";
    let sanitized = sanitize_message(raw);

    assert!(!sanitized.contains('\r'));
    assert!(!sanitized.contains('\n'));
    assert!(!sanitized.contains("super_secret_jwt"));
    assert!(!sanitized.contains("key123"));
    assert!(!sanitized.contains("key456"));
    assert!(!sanitized.contains("my pass"));
    assert!(!sanitized.contains("top_secret"));
    assert!(!sanitized.contains("tok_789"));
    assert!(!sanitized.contains("sess_abc"));
    assert!(!sanitized.contains("raw_bearer_tok"));
    assert!(!sanitized.contains("sk-proj-9999_test"));
    assert!(sanitized.contains("[REDACTED]"));
}

#[test]
fn sanitize_message_truncates_utf8_safely_at_2048_chars() {
    let input = "é".repeat(MAX_MESSAGE_CHARS + 50);
    let sanitized = sanitize_message(&input);
    assert_eq!(sanitized.chars().count(), MAX_MESSAGE_CHARS);
}

#[test]
fn format_log_line_matches_schema_for_be_and_fe() {
    let be = format_log_line(
        LogOrigin::Be,
        LogLevel::Error,
        "ErrImageDecode",
        "/compress",
        "Failed to decode\nheader",
    );
    assert!(
        be.contains(" [BE] [ERROR] [ErrImageDecode] route=/compress msg=Failed to decode header")
    );

    let fe = format_log_line(
        LogOrigin::Fe,
        LogLevel::Warn,
        "window.error",
        "/",
        "TypeError: bad value",
    );
    assert!(fe.contains(" [FE] [WARN] [window.error] route=/ msg=TypeError: bad value"));
}

#[test]
fn rotates_log_when_byte_limit_exceeded_and_overwrites_previous_backup() {
    let dir = make_temp_dir("logger_bytes");
    let log_path = dir.join(LOG_FILENAME);
    let backup_path = dir.join(LOG_BACKUP_FILENAME);

    let payload = "x".repeat(64);
    for idx in 0..8 {
        append_log_entry_to_path_with_limits(
            &log_path,
            LogOrigin::Be,
            LogLevel::Info,
            "test.bytes",
            "/test",
            &format!("{idx}:{payload}"),
            LogRotationLimits {
                max_bytes: 256,
                max_lines: 5_000,
            },
        )
        .expect("append should succeed");
    }

    assert!(log_path.exists());
    assert!(backup_path.exists());

    let current = fs::read_to_string(&log_path).expect("current log readable");
    let backup = fs::read_to_string(&backup_path).expect("backup log readable");
    assert!(current.contains("7:"));
    assert!(!backup.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rotates_log_when_line_limit_exceeded() {
    let dir = make_temp_dir("logger_lines");
    let log_path = dir.join(LOG_FILENAME);
    let backup_path = dir.join(LOG_BACKUP_FILENAME);

    for idx in 0..6 {
        append_log_entry_to_path_with_limits(
            &log_path,
            LogOrigin::Fe,
            LogLevel::Error,
            "test.lines",
            "/convert",
            &format!("entry-{idx}"),
            LogRotationLimits {
                max_bytes: 2 * 1024 * 1024,
                max_lines: 5,
            },
        )
        .expect("append should succeed");
    }

    assert!(backup_path.exists());
    let backup = fs::read_to_string(&backup_path).expect("backup readable");
    let current = fs::read_to_string(&log_path).expect("current readable");
    assert_eq!(backup.lines().count(), 5);
    assert_eq!(current.lines().count(), 1);
    assert!(current.contains("entry-5"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_log_tail_handles_missing_file_and_enforces_line_and_byte_caps() {
    let dir = make_temp_dir("logger_tail");
    let log_path = dir.join(LOG_FILENAME);

    // Missing file returns empty string safely.
    assert_eq!(
        read_log_tail_from_path(&log_path, MAX_TAIL_LINES, MAX_TAIL_BYTES),
        ""
    );

    // Write 600 short lines; tail should return at most 500 lines ending at line-599.
    let mut bulk = String::new();
    for idx in 0..600 {
        bulk.push_str(&format!(
            "2026-12-19T00:00:00.000Z [BE] [INFO] [bulk] route=/ msg=line-{idx}\n"
        ));
    }
    fs::write(&log_path, bulk).expect("bulk log write");

    let tail = read_log_tail_from_path(&log_path, MAX_TAIL_LINES, MAX_TAIL_BYTES);
    let lines: Vec<&str> = tail.lines().collect();
    assert_eq!(lines.len(), MAX_TAIL_LINES);
    assert!(lines.first().is_some_and(|l| l.contains("line-100")));
    assert!(lines.last().is_some_and(|l| l.contains("line-599")));
    assert!(tail.len() <= MAX_TAIL_BYTES);

    // Enforce tight byte cap (200 bytes) cleanly.
    let tight = read_log_tail_from_path(&log_path, MAX_TAIL_LINES, 200);
    assert!(tight.len() <= 200);
    assert!(tight.contains("line-599"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_appends_preserve_all_lines_without_corruption() {
    let dir = make_temp_dir("logger_concurrent");
    let log_path = dir.join(LOG_FILENAME);

    let mut handles = Vec::new();
    for worker in 0..4 {
        let path = log_path.clone();
        handles.push(thread::spawn(move || {
            for idx in 0..15 {
                append_log_entry_to_path(
                    &path,
                    LogOrigin::Be,
                    LogLevel::Info,
                    "worker",
                    "/",
                    &format!("w{worker}-{idx}"),
                )
                .expect("concurrent append should succeed");
            }
        }));
    }

    for handle in handles {
        handle.join().expect("worker thread should finish");
    }

    let content = fs::read_to_string(&log_path).expect("log file readable");
    assert_eq!(content.lines().count(), 60);

    let _ = fs::remove_dir_all(&dir);
}
