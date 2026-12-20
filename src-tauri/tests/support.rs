use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::support::{
    MAX_DESCRIPTION_LEN, MAX_EMAIL_LEN, MAX_IMAGE_BYTES, SupportTicketRequest,
    SupportTransportMode, is_valid_email,
};
use museum_image_generator_lib::services::logger::{
    LOG_FILENAME, LogLevel, LogOrigin, append_log_entry_to_path,
};
use museum_image_generator_lib::services::support::{
    MockSupportTransport, ReqwestSupportTransport, collect_diagnostics, resolve_transport,
    submit_support_ticket_with_transport, validate_support_endpoint, validate_support_request,
};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use uuid::Uuid;

fn make_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mig_{label}_{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&dir).expect("temp dir should be created");
    dir
}

fn valid_request(image_path: Option<String>, include_log: bool) -> SupportTicketRequest {
    SupportTicketRequest {
        email: "creator@example.com".to_string(),
        description: "Background removal froze on a 4K PNG.".to_string(),
        image_path,
        active_route: "/remove-bg".to_string(),
        include_log,
        active_language: Some("id".to_string()),
        active_theme: Some("dark".to_string()),
        active_profile: Some("balanced".to_string()),
    }
}

#[test]
fn validates_email_and_description_rules() {
    assert!(is_valid_email("user@example.com"));
    assert!(is_valid_email("  user.name+tag@sub.example.co.id  "));
    assert!(!is_valid_email(""));
    assert!(!is_valid_email("not-an-email"));
    assert!(!is_valid_email("user@localhost"));
    assert!(!is_valid_email("user@.com"));
    assert!(!is_valid_email("user@domain."));
    assert!(!is_valid_email("a@b@c.com"));
    assert!(!is_valid_email(&format!(
        "{}@example.com",
        "a".repeat(MAX_EMAIL_LEN)
    )));

    let mut bad_email = valid_request(None, false);
    bad_email.email = "invalid".to_string();
    assert!(matches!(
        validate_support_request(&bad_email),
        Err(AppError::ErrValidation(_))
    ));

    let mut empty_desc = valid_request(None, false);
    empty_desc.description = "   \n\t  ".to_string();
    assert!(matches!(
        validate_support_request(&empty_desc),
        Err(AppError::ErrValidation(_))
    ));

    let mut long_desc = valid_request(None, false);
    long_desc.description = "a".repeat(MAX_DESCRIPTION_LEN + 1);
    assert!(matches!(
        validate_support_request(&long_desc),
        Err(AppError::ErrValidation(_))
    ));
}

#[test]
fn validates_optional_image_attachment_extension_and_size() {
    let dir = make_temp_dir("support_img_val");

    // Missing file
    let missing = valid_request(
        Some(dir.join("missing.png").to_string_lossy().into_owned()),
        false,
    );
    assert!(matches!(
        validate_support_request(&missing),
        Err(AppError::ErrValidation(_))
    ));

    // Directory path rejected
    let as_dir = valid_request(Some(dir.to_string_lossy().into_owned()), false);
    assert!(matches!(
        validate_support_request(&as_dir),
        Err(AppError::ErrValidation(_))
    ));

    // Disallowed extension rejected
    let exe_path = dir.join("script.exe");
    fs::write(&exe_path, b"MZ").expect("write exe");
    let bad_ext = valid_request(Some(exe_path.to_string_lossy().into_owned()), false);
    assert!(matches!(
        validate_support_request(&bad_ext),
        Err(AppError::ErrValidation(_))
    ));

    // Oversized file (> 10 MB) rejected
    let huge_path = dir.join("huge.png");
    let huge_file = fs::File::create(&huge_path).expect("create huge file");
    huge_file
        .set_len(MAX_IMAGE_BYTES + 1)
        .expect("set oversized length");
    let oversized = valid_request(Some(huge_path.to_string_lossy().into_owned()), false);
    assert!(matches!(
        validate_support_request(&oversized),
        Err(AppError::ErrValidation(_))
    ));

    // Valid PNG accepted
    let ok_path = dir.join("capture.PNG");
    fs::write(&ok_path, b"\x89PNG\r\n\x1a\n").expect("write png");
    let ok_req = valid_request(Some(ok_path.to_string_lossy().into_owned()), false);
    let (_, mime) = validate_support_request(&ok_req)
        .expect("valid png should pass")
        .expect("attachment should be present");
    assert_eq!(mime, "image/png");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn collect_diagnostics_populates_zero_dep_fields() {
    let req = valid_request(None, true);
    let diag = collect_diagnostics(&req);
    assert!(!diag.app_version.is_empty());
    assert_eq!(diag.os, std::env::consts::OS);
    assert_eq!(diag.arch, std::env::consts::ARCH);
    assert!(diag.logical_cpus >= 1);
    assert_eq!(diag.ram_mb, None);
    assert_eq!(diag.gpu, "unknown");
    assert_eq!(diag.active_route, "/remove-bg");
    assert_eq!(diag.active_language.as_deref(), Some("id"));
    assert_eq!(diag.active_theme.as_deref(), Some("dark"));
    assert_eq!(diag.active_profile.as_deref(), Some("balanced"));
}

#[test]
fn validate_support_endpoint_accepts_https_and_localhost_only() {
    assert!(validate_support_endpoint("https://support.example.com/v1/tickets").is_ok());
    assert!(validate_support_endpoint("http://localhost:8080/tickets").is_ok());
    assert!(validate_support_endpoint("http://localhost/tickets").is_ok());

    assert!(matches!(
        validate_support_endpoint("http://example.com/tickets"),
        Err(AppError::ErrSupportSubmit(_))
    ));
    assert!(matches!(
        validate_support_endpoint("http://localhost.evil.com/tickets"),
        Err(AppError::ErrSupportSubmit(_))
    ));
    assert!(matches!(
        validate_support_endpoint("ftp://support.example.com"),
        Err(AppError::ErrSupportSubmit(_))
    ));
    assert!(matches!(
        validate_support_endpoint("https://"),
        Err(AppError::ErrSupportSubmit(_))
    ));

    // Unset/blank endpoint resolves cleanly to mock fallback.
    assert!(resolve_transport(None).is_ok());
    assert!(resolve_transport(Some("   ")).is_ok());
}

#[tokio::test]
async fn mock_transport_submits_and_logs_sanitized_summary_without_pii() {
    let dir = make_temp_dir("support_mock");
    let log_path = dir.join(LOG_FILENAME);

    let transport = MockSupportTransport::with_log_path(log_path.clone());
    let req = valid_request(None, true);

    let resp =
        submit_support_ticket_with_transport(req.clone(), &transport, Some(log_path.clone()))
            .await
            .expect("mock submission should succeed");

    assert_eq!(resp.mode, SupportTransportMode::Mock);
    assert!(resp.ticket_id.starts_with("SUP-"));

    let logged = fs::read_to_string(&log_path).expect("mock summary should be logged");
    assert!(logged.contains("[BE] [INFO] [support.mock]"));
    assert!(logged.contains(&resp.ticket_id));
    assert!(logged.contains("route=/remove-bg"));
    assert!(logged.contains("include_log=true"));
    assert!(logged.contains("has_image=false"));
    // Never log raw email or description.
    assert!(!logged.contains(&req.email));
    assert!(!logged.contains(&req.description));

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn reqwest_transport_posts_multipart_with_log_and_screenshot_to_localhost() {
    let dir = make_temp_dir("support_live");
    let log_path = dir.join(LOG_FILENAME);
    let img_path = dir.join("bug.webp");
    fs::write(&img_path, b"RIFF\x00\x00\x00\x00WEBP").expect("write dummy webp");
    append_log_entry_to_path(
        &log_path,
        LogOrigin::Be,
        LogLevel::Error,
        "ErrImageDecode",
        "/remove-bg",
        "bad header token=secret_value",
    )
    .expect("seed log");

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback listener");
    let port = listener.local_addr().expect("local addr").port();
    let (tx, rx) = mpsc::channel::<String>();

    let server_thread = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let mut content_length: Option<usize> = None;
            let mut header_end: Option<usize> = None;

            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&buf[..n]);
                        if header_end.is_none()
                            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            header_end = Some(pos + 4);
                            let headers = String::from_utf8_lossy(&raw[..pos]);
                            for line in headers.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.eq_ignore_ascii_case("content-length")
                                {
                                    content_length = v.trim().parse::<usize>().ok();
                                }
                            }
                        }
                        if let (Some(h_end), Some(c_len)) = (header_end, content_length)
                            && raw.len() >= h_end + c_len
                        {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }

            let _ = tx.send(String::from_utf8_lossy(&raw).into_owned());
            let body = r#"{"ticketId":"LIVE-9988"}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });

    let endpoint = format!("http://localhost:{port}/support");
    let transport = ReqwestSupportTransport::new(&endpoint).expect("localhost transport");
    let req = valid_request(Some(img_path.to_string_lossy().into_owned()), true);

    let resp = submit_support_ticket_with_transport(req, &transport, Some(log_path.clone()))
        .await
        .expect("live multipart request should succeed");

    server_thread.join().expect("server thread finished");
    let captured = rx.recv().expect("captured http request");

    assert_eq!(resp.mode, SupportTransportMode::Live);
    assert_eq!(resp.ticket_id, "LIVE-9988");
    assert!(captured.contains("multipart/form-data"));
    assert!(captured.contains("name=\"email\""));
    assert!(captured.contains("creator@example.com"));
    assert!(captured.contains("name=\"diagnostics\""));
    assert!(captured.contains("name=\"appLog\"; filename=\"app.log\""));
    assert!(captured.contains("token=[REDACTED]"));
    assert!(!captured.contains("secret_value"));
    assert!(captured.contains("name=\"screenshot\"; filename=\"bug.webp\""));
    assert!(captured.contains("RIFF"));

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn reqwest_transport_maps_non_2xx_to_err_support_submit() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback listener");
    let port = listener.local_addr().expect("local addr").port();

    let server_thread = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let mut sink = [0u8; 4096];
            let _ = stream.read(&mut sink);
            let response = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(response.as_bytes());
        }
    });

    let endpoint = format!("http://localhost:{port}/support");
    let transport = ReqwestSupportTransport::new(&endpoint).expect("localhost transport");
    let req = valid_request(None, false);

    let err = submit_support_ticket_with_transport(req, &transport, None)
        .await
        .expect_err("503 should return ErrSupportSubmit");

    server_thread.join().expect("server thread finished");
    assert!(matches!(err, AppError::ErrSupportSubmit(_)));
}
