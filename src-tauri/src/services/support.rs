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
const DISCORD_EMBED_TITLE_LIMIT: usize = 256;
const DISCORD_EMBED_DESCRIPTION_LIMIT: usize = 4_096;
const DISCORD_EMBED_FIELD_VALUE_LIMIT: usize = 1_024;
const DISCORD_EMBED_COLOR_INDIGO: u32 = 0x4F46E5;
const DISCORD_WEBHOOK_HOSTS: &[&str] = &[
    "discord.com",
    "discordapp.com",
    "ptb.discord.com",
    "canary.discord.com",
];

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

/// Wire payload format used by `ReqwestSupportTransport`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportPayloadFormat {
    /// Generic `multipart/form-data` fields (`ticketId`, `email`, `description`, `activeRoute`,
    /// `includeLog`, `diagnostics`, `appLog`, `screenshot`).
    GenericMultipart,
    /// Discord Webhook Execute API `multipart/form-data` (`payload_json` embed + `files[n]`).
    DiscordWebhook,
}

impl SupportPayloadFormat {
    /// Infers the wire payload format from the configured endpoint URL.
    pub fn from_endpoint(endpoint: &str) -> Self {
        if is_discord_webhook_url(endpoint) {
            Self::DiscordWebhook
        } else {
            Self::GenericMultipart
        }
    }
}

/// Returns `true` when `endpoint` is an official Discord webhook URL
/// (`https://[ptb.|canary.]discord[app].com/api/[v<N>/]webhooks/<id>/<token>`).
pub fn is_discord_webhook_url(endpoint: &str) -> bool {
    let trimmed = endpoint.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return false;
    };

    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => return false,
    };

    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if !DISCORD_WEBHOOK_HOSTS.contains(&host.as_str()) {
        return false;
    }

    let path = path_and_query.split(['?', '#']).next().unwrap_or("");
    let segments: Vec<&str> = path.split('/').filter(|seg| !seg.is_empty()).collect();

    let webhook_tail = match segments.as_slice() {
        ["api", "webhooks", id, token, ..] => Some((*id, *token)),
        ["api", version, "webhooks", id, token, ..]
            if version.starts_with('v')
                && version.len() > 1
                && version[1..].bytes().all(|b| b.is_ascii_digit()) =>
        {
            Some((*id, *token))
        }
        _ => None,
    };

    matches!(
        webhook_tail,
        Some((id, token))
            if !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_digit())
                && !token.is_empty()
    )
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let budget = max_chars.saturating_sub(3);
        let shortened: String = prefix.chars().take(budget).collect();
        format!("{shortened}...")
    } else {
        prefix
    }
}

/// Builds the Discord Webhook `payload_json` body containing an embed with ticket metadata
/// and `attachments` metadata aligned with sequential `files[n]` multipart parts.
pub fn build_discord_payload_json(submission: &PreparedSupportSubmission) -> serde_json::Value {
    let mut fields = vec![
        serde_json::json!({
            "name": "Ticket ID",
            "value": truncate_chars(&submission.ticket_id, DISCORD_EMBED_FIELD_VALUE_LIMIT),
            "inline": true,
        }),
        serde_json::json!({
            "name": "Email",
            "value": truncate_chars(&submission.email, DISCORD_EMBED_FIELD_VALUE_LIMIT),
            "inline": true,
        }),
        serde_json::json!({
            "name": "Active Route",
            "value": truncate_chars(&submission.active_route, DISCORD_EMBED_FIELD_VALUE_LIMIT),
            "inline": true,
        }),
        serde_json::json!({
            "name": "Include Log",
            "value": if submission.include_log { "true" } else { "false" },
            "inline": true,
        }),
    ];

    if let Some(diagnostics) = &submission.diagnostics {
        let raw_diag = serde_json::to_string_pretty(diagnostics)
            .or_else(|_| serde_json::to_string(diagnostics))
            .unwrap_or_else(|_| "{}".to_string());
        // Reserve 11 chars for "```json\n" (8) + "\n```" (4) = 12 chars.
        let bounded = truncate_chars(&raw_diag, DISCORD_EMBED_FIELD_VALUE_LIMIT - 12);
        fields.push(serde_json::json!({
            "name": "Diagnostics",
            "value": format!("```json\n{bounded}\n```"),
            "inline": false,
        }));
    }

    let mut attachments = Vec::new();
    let mut next_attachment_id: usize = 0;

    if submission.log_tail.is_some() {
        attachments.push(serde_json::json!({
            "id": next_attachment_id,
            "filename": "app.log",
        }));
        next_attachment_id += 1;
    }

    let mut embed = serde_json::json!({
        "title": truncate_chars(
            &format!("Support Ticket {}", submission.ticket_id),
            DISCORD_EMBED_TITLE_LIMIT,
        ),
        "description": truncate_chars(&submission.description, DISCORD_EMBED_DESCRIPTION_LIMIT),
        "color": DISCORD_EMBED_COLOR_INDIGO,
        "fields": fields,
    });

    if let Some(att) = &submission.attachment {
        attachments.push(serde_json::json!({
            "id": next_attachment_id,
            "filename": att.file_name,
        }));
        if let Some(obj) = embed.as_object_mut() {
            obj.insert(
                "image".to_string(),
                serde_json::json!({
                    "url": format!("attachment://{}", att.file_name),
                }),
            );
        }
    }

    let mut payload = serde_json::json!({
        "embeds": [embed],
    });
    if !attachments.is_empty()
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert(
            "attachments".to_string(),
            serde_json::Value::Array(attachments),
        );
    }
    payload
}

fn attach_submission_files(
    mut form: Form,
    log_tail: Option<String>,
    attachment: Option<ValidatedImageAttachment>,
    format: SupportPayloadFormat,
) -> Result<Form, AppError> {
    let mut next_index: usize = 0;

    if let Some(log_tail) = log_tail {
        let field_name = match format {
            SupportPayloadFormat::GenericMultipart => "appLog".to_string(),
            SupportPayloadFormat::DiscordWebhook => {
                let name = format!("files[{next_index}]");
                next_index += 1;
                name
            }
        };
        let part = Part::text(log_tail)
            .file_name("app.log")
            .mime_str("text/plain")
            .map_err(|err| {
                AppError::ErrSupportSubmit(format!("Failed to attach log tail: {err}"))
            })?;
        form = form.part(field_name, part);
    }

    if let Some(att) = attachment {
        let field_name = match format {
            SupportPayloadFormat::GenericMultipart => "screenshot".to_string(),
            SupportPayloadFormat::DiscordWebhook => format!("files[{next_index}]"),
        };
        let part = Part::bytes(att.bytes)
            .file_name(att.file_name)
            .mime_str(att.mime_type)
            .map_err(|err| AppError::ErrSupportSubmit(format!("Failed to attach image: {err}")))?;
        form = form.part(field_name, part);
    }

    Ok(form)
}

fn build_multipart_form(
    submission: PreparedSupportSubmission,
    format: SupportPayloadFormat,
) -> Result<Form, AppError> {
    let (form, log_tail, attachment) = match format {
        SupportPayloadFormat::DiscordWebhook => {
            let payload_json = serde_json::to_string(&build_discord_payload_json(&submission))
                .map_err(|err| {
                    AppError::ErrSupportSubmit(format!(
                        "Failed to serialize Discord payload: {err}"
                    ))
                })?;
            (
                Form::new().text("payload_json", payload_json),
                submission.log_tail,
                submission.attachment,
            )
        }
        SupportPayloadFormat::GenericMultipart => {
            let mut form = Form::new()
                .text("ticketId", submission.ticket_id)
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

            (form, submission.log_tail, submission.attachment)
        }
    };

    attach_submission_files(form, log_tail, attachment, format)
}

/// Live HTTP `multipart/form-data` support transport powered by `reqwest`.
pub struct ReqwestSupportTransport {
    endpoint: String,
    format: SupportPayloadFormat,
    client: reqwest::Client,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LiveTicketAck {
    ticket_id: Option<String>,
}

impl ReqwestSupportTransport {
    /// Creates a new live transport after validating `endpoint` and auto-detecting its format.
    pub fn new(endpoint: &str) -> Result<Self, AppError> {
        let format = SupportPayloadFormat::from_endpoint(endpoint);
        Self::with_format(endpoint, format)
    }

    /// Creates a new live transport with an explicit `SupportPayloadFormat`.
    pub fn with_format(endpoint: &str, format: SupportPayloadFormat) -> Result<Self, AppError> {
        let validated = validate_support_endpoint(endpoint)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .map_err(|err| {
                AppError::ErrSupportSubmit(format!("Failed to initialize HTTP client: {err}"))
            })?;
        Ok(Self {
            endpoint: validated,
            format,
            client,
        })
    }

    /// Returns the active wire payload format selected for this transport.
    pub fn payload_format(&self) -> SupportPayloadFormat {
        self.format
    }
}

impl SupportTransport for ReqwestSupportTransport {
    fn send<'a>(&'a self, submission: PreparedSupportSubmission) -> TransportFuture<'a> {
        Box::pin(async move {
            let fallback_ticket_id = submission.ticket_id.clone();
            let form = build_multipart_form(submission, self.format)?;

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
                .unwrap_or(fallback_ticket_id);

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
