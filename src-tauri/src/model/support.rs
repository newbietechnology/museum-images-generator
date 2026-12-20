use serde::{Deserialize, Serialize};

/// Maximum length of a support ticket email address (RFC 5321).
pub const MAX_EMAIL_LEN: usize = 254;

/// Maximum length of a support ticket description in Unicode scalar characters.
pub const MAX_DESCRIPTION_LEN: usize = 4_000;

/// Maximum allowed attachment size for an optional support screenshot (10 MB).
pub const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;

/// Allowed lowercase file extensions for optional support screenshot attachments.
pub const ALLOWED_IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp"];

/// Request payload sent from the frontend Help modal to `submit_support_ticket`.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SupportTicketRequest {
    pub email: String,
    pub description: String,
    #[serde(default)]
    pub image_path: Option<String>,
    pub active_route: String,
    pub include_log: bool,
    #[serde(default)]
    pub active_language: Option<String>,
    #[serde(default)]
    pub active_theme: Option<String>,
    #[serde(default)]
    pub active_profile: Option<String>,
}

/// Transport mode used when dispatching a support ticket.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SupportTransportMode {
    Live,
    Mock,
}

/// Response payload returned by `submit_support_ticket`.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SupportTicketResponse {
    pub ticket_id: String,
    pub mode: SupportTransportMode,
}

/// Zero-extra-dependency system and app diagnostics attached when `include_log` is enabled.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SupportDiagnostics {
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub logical_cpus: usize,
    pub ram_mb: Option<u64>,
    pub gpu: String,
    pub active_route: String,
    pub active_language: Option<String>,
    pub active_theme: Option<String>,
    pub active_profile: Option<String>,
}

/// Pure basic email validation (`local@domain.tld`, no whitespace/controls, `<= 254` chars).
pub fn is_valid_email(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_EMAIL_LEN {
        return false;
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }

    let mut parts = trimmed.split('@');
    let local = match parts.next() {
        Some(value) if !value.is_empty() => value,
        _ => return false,
    };
    let domain = match parts.next() {
        Some(value) if !value.is_empty() => value,
        _ => return false,
    };
    if parts.next().is_some() {
        return false;
    }

    let _ = local;
    if !domain.contains('.') || domain.starts_with('.') || domain.ends_with('.') {
        return false;
    }

    domain.split('.').all(|label| !label.is_empty())
}
