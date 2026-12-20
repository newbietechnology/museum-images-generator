use crate::services::logger::{LogLevel, log_backend};
use serde::Serialize;

/// Typed application error returned by all Tauri IPC commands.
///
/// Serializes with a stable machine-readable `code` tag and optional `details` payload
/// so the frontend can map errors directly to localized Paraglide strings.
#[derive(Debug, thiserror::Error, Serialize, PartialEq, Eq)]
#[serde(tag = "code", content = "details")]
pub enum AppError {
    #[error("Failed to decode image: {0}")]
    ErrImageDecode(String),

    #[error("Output directory is not writable: {0}")]
    ErrOutputNotWritable(String),

    #[error("Required AI model is not installed: {0}")]
    ErrModelMissing(String),

    #[error("Model SHA-256 checksum mismatch for {0}")]
    ErrModelChecksum(String),

    #[error("Insufficient disk space: needed {needed_mb} MB")]
    ErrDiskSpace { needed_mb: u64 },

    #[error("DirectML execution failed, CPU fallback suggested: {0}")]
    ErrGpuExecution(String),

    #[error("YouTube video unavailable or private: {0}")]
    ErrYtUnavailable(String),

    #[error("Network offline or unreachable")]
    ErrNetworkOffline,

    #[error("Operation cancelled")]
    ErrCancelled,

    #[error("Validation failed: {0}")]
    ErrValidation(String),

    #[error("Failed to submit support ticket: {0}")]
    ErrSupportSubmit(String),
}

impl AppError {
    /// Returns the stable machine-readable error code matching the serialized `code` tag.
    pub fn code(&self) -> &'static str {
        match self {
            Self::ErrImageDecode(_) => "ErrImageDecode",
            Self::ErrOutputNotWritable(_) => "ErrOutputNotWritable",
            Self::ErrModelMissing(_) => "ErrModelMissing",
            Self::ErrModelChecksum(_) => "ErrModelChecksum",
            Self::ErrDiskSpace { .. } => "ErrDiskSpace",
            Self::ErrGpuExecution(_) => "ErrGpuExecution",
            Self::ErrYtUnavailable(_) => "ErrYtUnavailable",
            Self::ErrNetworkOffline => "ErrNetworkOffline",
            Self::ErrCancelled => "ErrCancelled",
            Self::ErrValidation(_) => "ErrValidation",
            Self::ErrSupportSubmit(_) => "ErrSupportSubmit",
        }
    }

    /// Writes a sanitized `[BE]` entry for this error to `app.log` without altering it.
    pub fn log_with_context(&self, source: &str, route: Option<&str>) {
        let context_source = format!("{}:{}", self.code(), source);
        let message = self.to_string();
        log_backend(LogLevel::Error, &context_source, route, &message);
    }

    /// Logs this error under `source` and returns `self` for ergonomic `?` chaining.
    pub fn logged(self, source: &str) -> Self {
        self.log_with_context(source, None);
        self
    }

    /// Logs this error under `source` and `route` and returns `self` for ergonomic `?` chaining.
    pub fn logged_at(self, source: &str, route: &str) -> Self {
        self.log_with_context(source, Some(route));
        self
    }
}
