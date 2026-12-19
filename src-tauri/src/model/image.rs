use serde::{Deserialize, Serialize};

/// Metadata and cached preview location returned by the `get_image_info` IPC command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageInfo {
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub size_bytes: u64,
    pub has_alpha: bool,
    pub preview_path: String,
}
