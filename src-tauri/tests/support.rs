use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::support::{
    MAX_DESCRIPTION_LEN, MAX_EMAIL_LEN, MAX_IMAGE_BYTES, SupportTicketRequest,
    SupportTransportMode, is_valid_email,
};
use museum_image_generator_lib::services::logger::{
    LOG_FILENAME, LogLevel, LogOrigin, append_log_entry_to_path,
};
use museum_image_generator_lib::services::support::{
    MockSupportTransport, PreparedSupportSubmission, ReqwestSupportTransport, SupportPayloadFormat,
    ValidatedImageAttachment, build_discord_payload_json, collect_diagnostics,
    is_discord_webhook_url, resolve_transport, submit_support_ticket_with_transport,
    validate_support_endpoint, validate_support_request,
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

fn spawn_loopback_capture_server(
    status_line: &'static str,
    response_body: &'static str,
) -> (u16, mpsc::Receiver<String>, thread::JoinHandle<()>) {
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
            let response = if response_body.is_empty() {
                format!("HTTP/1.1 {status_line}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            } else {
                format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    response_body.len(),
                    response_body
                )
            };
            let _ = stream.write_all(response.as_bytes());
        }
    });

    (port, rx, server_thread)
}

#[test]
fn detects_discord_webhook_urls_strictly() {
    let valid_discord = [
        "https://discord.com/api/webhooks/123456789012345678/abcDEF_123-xyz",
        "https://discordapp.com/api/webhooks/123456789012345678/token",
        "https://ptb.discord.com/api/webhooks/123456789012345678/token",
        "https://canary.discord.com/api/webhooks/123456789012345678/token",
        "https://discord.com/api/v10/webhooks/123456789012345678/token?wait=true",
        "https://DISCORD.COM/api/webhooks/123456789012345678/token",
    ];
    for url in valid_discord {
        assert!(is_discord_webhook_url(url), "expected Discord URL: {url}");
        let transport = ReqwestSupportTransport::new(url).expect("valid discord url");
        assert_eq!(
            transport.payload_format(),
            SupportPayloadFormat::DiscordWebhook
        );
    }

    let non_discord = [
        "https://support.example.com/api/webhooks/123456/token",
        "https://discord.com.evil.com/api/webhooks/123456/token",
        "https://evil-discord.com/api/webhooks/123456/token",
        "https://discord.com/api/webhooks/",
        "https://discord.com/api/webhooks/notdigits/token",
        "http://discord.com/api/webhooks/123456/token",
        "http://localhost:8080/api/webhooks/123456/token",
    ];
    for url in non_discord {
        assert!(
            !is_discord_webhook_url(url),
            "expected non-Discord URL: {url}"
        );
    }

    let generic = ReqwestSupportTransport::new("https://support.example.com/v1/tickets")
        .expect("valid generic url");
    assert_eq!(
        generic.payload_format(),
        SupportPayloadFormat::GenericMultipart
    );
}

#[test]
fn build_discord_payload_json_formats_embed_diagnostics_and_attachments() {
    let req = valid_request(None, true);
    let diag = collect_diagnostics(&req);
    let submission = PreparedSupportSubmission {
        ticket_id: "SUP-ABC123DEF456".to_string(),
        email: req.email.clone(),
        description: req.description.clone(),
        active_route: req.active_route.clone(),
        include_log: true,
        diagnostics: Some(diag),
        log_tail: Some("2026-12-20T00:00:00.000Z [BE] [ERROR] sample".to_string()),
        attachment: Some(ValidatedImageAttachment {
            file_name: "capture.png".to_string(),
            mime_type: "image/png",
            bytes: vec![0x89, b'P', b'N', b'G'],
        }),
    };

    let payload = build_discord_payload_json(&submission);
    let embed = &payload["embeds"][0];
    assert_eq!(embed["title"], "Support Ticket SUP-ABC123DEF456");
    assert_eq!(embed["description"], req.description);
    assert_eq!(embed["image"]["url"], "attachment://capture.png");

    let fields = embed["fields"].as_array().expect("embed fields array");
    assert_eq!(fields.len(), 5);
    assert_eq!(fields[0]["name"], "Ticket ID");
    assert_eq!(fields[0]["value"], "SUP-ABC123DEF456");
    assert_eq!(fields[1]["name"], "Email");
    assert_eq!(fields[1]["value"], "creator@example.com");
    assert_eq!(fields[2]["name"], "Active Route");
    assert_eq!(fields[2]["value"], "/remove-bg");
    assert_eq!(fields[3]["name"], "Include Log");
    assert_eq!(fields[3]["value"], "true");
    assert_eq!(fields[4]["name"], "Diagnostics");
    let diag_value = fields[4]["value"].as_str().expect("diagnostics string");
    assert!(diag_value.starts_with("```json\n"));
    assert!(diag_value.ends_with("\n```"));
    assert!(diag_value.contains("appVersion"));
    assert!(diag_value.chars().count() <= 1_024);

    let attachments = payload["attachments"]
        .as_array()
        .expect("attachments array");
    assert_eq!(attachments.len(), 2);
    assert_eq!(attachments[0]["id"], 0);
    assert_eq!(attachments[0]["filename"], "app.log");
    assert_eq!(attachments[1]["id"], 1);
    assert_eq!(attachments[1]["filename"], "capture.png");

    // Without log or screenshot: no attachments key, no image key, no Diagnostics field.
    let minimal = PreparedSupportSubmission {
        diagnostics: None,
        log_tail: None,
        attachment: None,
        include_log: false,
        ..submission
    };
    let minimal_payload = build_discord_payload_json(&minimal);
    assert!(minimal_payload.get("attachments").is_none());
    assert!(minimal_payload["embeds"][0].get("image").is_none());
    assert_eq!(
        minimal_payload["embeds"][0]["fields"]
            .as_array()
            .expect("fields")
            .len(),
        4
    );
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

    let (port, rx, server_thread) =
        spawn_loopback_capture_server("200 OK", r#"{"ticketId":"LIVE-9988"}"#);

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
async fn reqwest_transport_posts_discord_payload_json_and_files_on_204() {
    let dir = make_temp_dir("support_discord");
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

    let (port, rx, server_thread) = spawn_loopback_capture_server("204 No Content", "");

    let endpoint = format!("http://localhost:{port}/discord-webhook");
    let transport =
        ReqwestSupportTransport::with_format(&endpoint, SupportPayloadFormat::DiscordWebhook)
            .expect("discord transport");
    let req = valid_request(Some(img_path.to_string_lossy().into_owned()), true);

    let resp = submit_support_ticket_with_transport(req, &transport, Some(log_path.clone()))
        .await
        .expect("discord webhook request should succeed on 204");

    server_thread.join().expect("server thread finished");
    let captured = rx.recv().expect("captured discord request");

    assert_eq!(resp.mode, SupportTransportMode::Live);
    assert!(resp.ticket_id.starts_with("SUP-"));
    assert!(captured.contains("multipart/form-data"));
    assert!(captured.contains("name=\"payload_json\""));
    assert!(captured.contains("creator@example.com"));
    assert!(captured.contains("Diagnostics"));
    assert!(captured.contains("attachment://bug.webp"));
    assert!(captured.contains("name=\"files[0]\"; filename=\"app.log\""));
    assert!(captured.contains("token=[REDACTED]"));
    assert!(!captured.contains("secret_value"));
    assert!(captured.contains("name=\"files[1]\"; filename=\"bug.webp\""));
    assert!(!captured.contains("name=\"appLog\""));
    assert!(!captured.contains("name=\"screenshot\""));

    // Screenshot-only submission (include_log=false) maps screenshot to files[0].
    let (port2, rx2, server_thread2) = spawn_loopback_capture_server("204 No Content", "");
    let endpoint2 = format!("http://localhost:{port2}/discord-webhook");
    let transport2 =
        ReqwestSupportTransport::with_format(&endpoint2, SupportPayloadFormat::DiscordWebhook)
            .expect("discord transport");
    let req_no_log = valid_request(Some(img_path.to_string_lossy().into_owned()), false);

    let resp2 = submit_support_ticket_with_transport(req_no_log, &transport2, None)
        .await
        .expect("discord screenshot-only request should succeed");

    server_thread2.join().expect("server thread finished");
    let captured2 = rx2.recv().expect("captured screenshot-only request");

    assert_eq!(resp2.mode, SupportTransportMode::Live);
    assert!(captured2.contains("name=\"files[0]\"; filename=\"bug.webp\""));
    assert!(!captured2.contains("name=\"files[1]\""));
    assert!(!captured2.contains("filename=\"app.log\""));

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn reqwest_transport_maps_non_2xx_to_err_support_submit() {
    let (port, _rx, server_thread) = spawn_loopback_capture_server("503 Service Unavailable", "");

    let endpoint = format!("http://localhost:{port}/support");
    let transport = ReqwestSupportTransport::new(&endpoint).expect("localhost transport");
    let req = valid_request(None, false);

    let err = submit_support_ticket_with_transport(req, &transport, None)
        .await
        .expect_err("503 should return ErrSupportSubmit");

    server_thread.join().expect("server thread finished");
    assert!(matches!(err, AppError::ErrSupportSubmit(_)));
}
