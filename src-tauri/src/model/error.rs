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
}

#[cfg(test)]
mod tests {
    use super::AppError;
    use serde_json::json;

    #[test]
    fn code_matches_all_variants() {
        assert_eq!(
            AppError::ErrImageDecode("bad header".into()).code(),
            "ErrImageDecode"
        );
        assert_eq!(
            AppError::ErrOutputNotWritable("C:/ro".into()).code(),
            "ErrOutputNotWritable"
        );
        assert_eq!(
            AppError::ErrModelMissing("birefnet".into()).code(),
            "ErrModelMissing"
        );
        assert_eq!(
            AppError::ErrModelChecksum("isnet.onnx".into()).code(),
            "ErrModelChecksum"
        );
        assert_eq!(
            AppError::ErrDiskSpace { needed_mb: 512 }.code(),
            "ErrDiskSpace"
        );
        assert_eq!(
            AppError::ErrGpuExecution("dml error".into()).code(),
            "ErrGpuExecution"
        );
        assert_eq!(
            AppError::ErrYtUnavailable("private".into()).code(),
            "ErrYtUnavailable"
        );
        assert_eq!(AppError::ErrNetworkOffline.code(), "ErrNetworkOffline");
        assert_eq!(AppError::ErrCancelled.code(), "ErrCancelled");
        assert_eq!(
            AppError::ErrValidation("invalid email".into()).code(),
            "ErrValidation"
        );
        assert_eq!(
            AppError::ErrSupportSubmit("timeout".into()).code(),
            "ErrSupportSubmit"
        );
    }

    #[test]
    fn serializes_with_code_tag_and_details() {
        let unit_err =
            serde_json::to_value(AppError::ErrNetworkOffline).expect("unit error should serialize");
        assert_eq!(unit_err, json!({ "code": "ErrNetworkOffline" }));

        let tuple_err = serde_json::to_value(AppError::ErrImageDecode("corrupt".into()))
            .expect("tuple error should serialize");
        assert_eq!(
            tuple_err,
            json!({ "code": "ErrImageDecode", "details": "corrupt" })
        );

        let struct_err = serde_json::to_value(AppError::ErrDiskSpace { needed_mb: 1024 })
            .expect("struct error should serialize");
        assert_eq!(
            struct_err,
            json!({ "code": "ErrDiskSpace", "details": { "needed_mb": 1024 } })
        );
    }

    #[test]
    fn display_formats_messages() {
        assert_eq!(
            AppError::ErrDiskSpace { needed_mb: 256 }.to_string(),
            "Insufficient disk space: needed 256 MB"
        );
        assert_eq!(AppError::ErrCancelled.to_string(), "Operation cancelled");
    }
}
