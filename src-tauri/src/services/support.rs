use crate::model::error::AppError;
use crate::model::support::{
    MAX_DESCRIPTION_LEN, MAX_IMAGE_BYTES, SupportDiagnostics, SupportTicketRequest,
    SupportTicketResponse, SupportTransportMode, is_valid_email,
};
use crate::services::logger::{
    LogLevel, LogOrigin, MAX_TAIL_BYTES, MAX_TAIL_LINES, append_log_entry_to_path, log_backend,
    read_log_tail, read_log_tail_from_path,
};
use crate::utils::path::normalize_extension;
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::fs;
use std::future::Future;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;
use uuid::Uuid;

/// Environment variable configuring the live support submission HTTP endpoint.
///
/// When unset or blank, `submit_support_ticket` falls back to `MockSupportTransport`.
pub const SUPPORT_ENDPOINT_ENV: &str = "MIG_SUPPORT_ENDPOINT";

const REQUEST_TIMEOUT_SECS: u64 = 20;

/// Validated screenshot attachment read from disk prior to transport dispatch.
#[derive(Debug, Clone)]
pub struct ValidatedImageAttachment {
    pub file_name: String,
    pub mime_type: &'static str,
    pub bytes: Vec<u8>,
}

/// Fully validated and assembled support ticket ready for transport delivery.
#[derive(Debug, Clone)]
pub struct PreparedSupportSubmission {
    pub ticket_id: String,
    pub email: String,
    pub description: String,
    pub active_route: String,
    pub include_log: bool,
    pub diagnostics: Option<SupportDiagnostics>,
    pub log_tail: Option<String>,
    pub attachment: Option<ValidatedImageAttachment>,
}

/// Object-safe async future returned by `SupportTransport::send`.
pub type TransportFuture<'a> =
    Pin<Box<dyn Future<Output = Result<SupportTicketResponse, AppError>> + Send + 'a>>;

/// Outbound transport abstraction for support ticket submission (live `reqwest` or mock).
pub trait SupportTransport: Send + Sync {
    fn send<'a>(&'a self, submission: PreparedSupportSubmission) -> TransportFuture<'a>;
}

/// Validates a `SupportTicketRequest` and returns an optional `(path, mime_type)` for the
/// screenshot attachment.
pub fn validate_support_request(
    request: &SupportTicketRequest,
) -> Result<Option<(PathBuf, &'static str)>, AppError> {
    if !is_valid_email(&request.email) {
        return Err(AppError::ErrValidation(
            "Please enter a valid email address (max 254 characters)".to_string(),
        ));
    }

    let trimmed_desc = request.description.trim();
    if trimmed_desc.is_empty() {
        return Err(AppError::ErrValidation(
            "Description must not be empty".to_string(),
        ));
    }
    if trimmed_desc.chars().count() > MAX_DESCRIPTION_LEN {
        return Err(AppError::ErrValidation(format!(
            "Description must not exceed {MAX_DESCRIPTION_LEN} characters"
        )));
    }

    let raw_image = match request.image_path.as_deref().map(str::trim) {
        Some(path) if !path.is_empty() => path,
        _ => return Ok(None),
    };

    let path = PathBuf::from(raw_image);
    let metadata = fs::metadata(&path).map_err(|_| {
        AppError::ErrValidation("Attached image file does not exist or is unreadable".to_string())
    })?;

    if !metadata.is_file() {
        return Err(AppError::ErrValidation(
            "Attached image path must point to a regular file".to_string(),
        ));
    }

    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .and_then(normalize_extension);

    let mime_type = match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => {
            return Err(AppError::ErrValidation(
                "Unsupported image extension; allowed: png, jpg, jpeg, webp".to_string(),
            ));
        }
    };

    if metadata.len() > MAX_IMAGE_BYTES {
        return Err(AppError::ErrValidation(
            "Attached image exceeds the 10 MB limit".to_string(),
        ));
    }

    Ok(Some((path, mime_type)))
}

/// Collects zero-extra-dependency system and runtime diagnostics for support tickets.
pub fn collect_diagnostics(request: &SupportTicketRequest) -> SupportDiagnostics {
    let logical_cpus = std::thread::available_parallelism()
        .map(NonZeroUsize::get)
        .unwrap_or(1);

    let active_route = {
        let trimmed = request.active_route.trim();
        if trimmed.is_empty() {
            "/".to_string()
        } else {
            trimmed.to_string()
        }
    };

    SupportDiagnostics {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        logical_cpus,
        ram_mb: None,
        gpu: "unknown".to_string(),
        active_route,
        active_language: request.active_language.clone(),
        active_theme: request.active_theme.clone(),
        active_profile: request.active_profile.clone(),
    }
}

/// Validates that `MIG_SUPPORT_ENDPOINT` is a valid `https://` or `http://localhost` URL.
pub fn validate_support_endpoint(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(AppError::ErrSupportSubmit(
            "MIG_SUPPORT_ENDPOINT must be a valid https:// or http://localhost URL".to_string(),
        ));
    }

    if let Some(rest) = trimmed.strip_prefix("https://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        if !host.is_empty() && !host.starts_with(':') {
            return Ok(trimmed.to_string());
        }
    } else if let Some(rest) = trimmed.strip_prefix("http://localhost")
        && (rest.is_empty()
            || rest.starts_with('/')
            || rest.starts_with(':')
            || rest.starts_with('?'))
    {
        return Ok(trimmed.to_string());
    }

    Err(AppError::ErrSupportSubmit(
        "MIG_SUPPORT_ENDPOINT must use https:// or http://localhost".to_string(),
    ))
}

fn generate_ticket_id() -> String {
    let short: String = Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .take(12)
        .collect();
    format!("SUP-{}", short.to_ascii_uppercase())
}

/// Validates `request`, reads optional screenshot bytes, and attaches diagnostics/log tail
/// when `include_log` is true.
pub fn prepare_submission(
    request: &SupportTicketRequest,
    log_path_override: Option<&Path>,
) -> Result<PreparedSupportSubmission, AppError> {
    let validated_image = validate_support_request(request)?;

    let attachment = match validated_image {
        Some((path, mime_type)) => {
            let bytes = fs::read(&path).map_err(|err| {
                AppError::ErrValidation(format!("Failed to read attached image: {err}"))
            })?;
            if bytes.len() as u64 > MAX_IMAGE_BYTES {
                return Err(AppError::ErrValidation(
                    "Attached image exceeds the 10 MB limit".to_string(),
                ));
            }
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .unwrap_or("screenshot")
                .to_string();
            Some(ValidatedImageAttachment {
                file_name,
                mime_type,
                bytes,
            })
        }
        None => None,
    };

    let (diagnostics, log_tail) = if request.include_log {
        let diag = collect_diagnostics(request);
        let tail = match log_path_override {
            Some(path) => read_log_tail_from_path(path, MAX_TAIL_LINES, MAX_TAIL_BYTES),
            None => read_log_tail(),
        };
        (Some(diag), Some(tail))
    } else {
        (None, None)
    };

    let active_route = {
        let trimmed = request.active_route.trim();
        if trimmed.is_empty() {
            "/".to_string()
        } else {
            trimmed.to_string()
        }
    };

    Ok(PreparedSupportSubmission {
        ticket_id: generate_ticket_id(),
        email: request.email.trim().to_string(),
        description: request.description.trim().to_string(),
        active_route,
        include_log: request.include_log,
        diagnostics,
        log_tail,
        attachment,
    })
}

/// Live HTTP `multipart/form-data` support transport powered by `reqwest`.
pub struct ReqwestSupportTransport {
    endpoint: String,
    client: reqwest::Client,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LiveTicketAck {
    ticket_id: Option<String>,
}

impl ReqwestSupportTransport {
    /// Creates a new live transport after validating `endpoint`.
    pub fn new(endpoint: &str) -> Result<Self, AppError> {
        let validated = validate_support_endpoint(endpoint)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .map_err(|err| {
                AppError::ErrSupportSubmit(format!("Failed to initialize HTTP client: {err}"))
            })?;
        Ok(Self {
            endpoint: validated,
            client,
        })
    }
}

impl SupportTransport for ReqwestSupportTransport {
    fn send<'a>(&'a self, submission: PreparedSupportSubmission) -> TransportFuture<'a> {
        Box::pin(async move {
            let mut form = Form::new()
                .text("ticketId", submission.ticket_id.clone())
                .text("email", submission.email)
                .text("description", submission.description)
                .text("activeRoute", submission.active_route)
                .text(
                    "includeLog",
                    if submission.include_log {
                        "true"
                    } else {
                        "false"
                    },
                );

            if let Some(diagnostics) = submission.diagnostics {
                let diag_json = serde_json::to_string(&diagnostics).map_err(|err| {
                    AppError::ErrSupportSubmit(format!("Failed to serialize diagnostics: {err}"))
                })?;
                form = form.text("diagnostics", diag_json);
            }

            if let Some(log_tail) = submission.log_tail {
                let part = Part::text(log_tail)
                    .file_name("app.log")
                    .mime_str("text/plain")
                    .map_err(|err| {
                        AppError::ErrSupportSubmit(format!("Failed to attach log tail: {err}"))
                    })?;
                form = form.part("appLog", part);
            }

            if let Some(att) = submission.attachment {
                let part = Part::bytes(att.bytes)
                    .file_name(att.file_name)
                    .mime_str(att.mime_type)
                    .map_err(|err| {
                        AppError::ErrSupportSubmit(format!("Failed to attach image: {err}"))
                    })?;
                form = form.part("screenshot", part);
            }

            let response = self
                .client
                .post(&self.endpoint)
                .multipart(form)
                .send()
                .await
                .map_err(|err| {
                    if err.is_connect() || err.is_timeout() {
                        AppError::ErrNetworkOffline
                    } else {
                        AppError::ErrSupportSubmit(format!("Support request failed: {err}"))
                    }
                })?;

            let status = response.status();
            if !status.is_success() {
                return Err(AppError::ErrSupportSubmit(format!(
                    "Support endpoint responded with HTTP {}",
                    status.as_u16()
                )));
            }

            let body = response.text().await.unwrap_or_default();
            let ticket_id = serde_json::from_str::<LiveTicketAck>(&body)
                .ok()
                .and_then(|ack| ack.ticket_id)
                .filter(|id| !id.trim().is_empty())
                .unwrap_or(submission.ticket_id);

            Ok(SupportTicketResponse {
                ticket_id,
                mode: SupportTransportMode::Live,
            })
        })
    }
}

/// Local fallback transport used when `MIG_SUPPORT_ENDPOINT` is unset.
///
/// Records a sanitized `[BE] [INFO] [support.mock]` summary to `app.log` without
/// ever writing raw user email or description text.
pub struct MockSupportTransport {
    log_path: Option<PathBuf>,
}

impl MockSupportTransport {
    /// Creates a mock transport that writes summaries to the global `app.log`.
    pub fn global() -> Self {
        Self { log_path: None }
    }

    /// Creates a mock transport targeting an explicit log file path (for isolated tests).
    pub fn with_log_path(log_path: PathBuf) -> Self {
        Self {
            log_path: Some(log_path),
        }
    }
}

impl SupportTransport for MockSupportTransport {
    fn send<'a>(&'a self, submission: PreparedSupportSubmission) -> TransportFuture<'a> {
        Box::pin(async move {
            let summary = format!(
                "ticket_id={} include_log={} has_image={}",
                submission.ticket_id,
                submission.include_log,
                submission.attachment.is_some(),
            );

            match &self.log_path {
                Some(path) => {
                    let _ = append_log_entry_to_path(
                        path,
                        LogOrigin::Be,
                        LogLevel::Info,
                        "support.mock",
                        &submission.active_route,
                        &summary,
                    );
                }
                None => {
                    log_backend(
                        LogLevel::Info,
                        "support.mock",
                        Some(&submission.active_route),
                        &summary,
                    );
                }
            }

            Ok(SupportTicketResponse {
                ticket_id: submission.ticket_id,
                mode: SupportTransportMode::Mock,
            })
        })
    }
}

/// Selects live (`ReqwestSupportTransport`) when `endpoint` is set and valid,
/// or falls back to `MockSupportTransport` when unset/blank.
pub fn resolve_transport(endpoint: Option<&str>) -> Result<Box<dyn SupportTransport>, AppError> {
    match endpoint.map(str::trim) {
        Some(url) if !url.is_empty() => Ok(Box::new(ReqwestSupportTransport::new(url)?)),
        _ => Ok(Box::new(MockSupportTransport::global())),
    }
}

/// Prepares and submits a support ticket through the supplied `SupportTransport`.
pub async fn submit_support_ticket_with_transport(
    request: SupportTicketRequest,
    transport: &dyn SupportTransport,
    log_path_override: Option<PathBuf>,
) -> Result<SupportTicketResponse, AppError> {
    let prepared = tokio::task::spawn_blocking(move || {
        prepare_submission(&request, log_path_override.as_deref())
    })
    .await
    .map_err(|err| {
        AppError::ErrSupportSubmit(format!("Support preparation task failed: {err}"))
    })??;

    transport.send(prepared).await
}

/// Validates and submits a support ticket using `MIG_SUPPORT_ENDPOINT` (or mock fallback).
pub async fn submit_support_ticket(
    request: SupportTicketRequest,
) -> Result<SupportTicketResponse, AppError> {
    let endpoint = std::env::var(SUPPORT_ENDPOINT_ENV).ok();
    let transport = resolve_transport(endpoint.as_deref())?;
    submit_support_ticket_with_transport(request, transport.as_ref(), None).await
}
