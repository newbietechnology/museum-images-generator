use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Tauri event name emitted for all job lifecycle and progress updates.
pub const JOB_PROGRESS_EVENT: &str = "job://progress";

/// Supported background job categories across v1.0 tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Upscale,
    RemoveBg,
    Compress,
    Convert,
    Inpaint,
    YtAnalyze,
}

impl JobKind {
    /// Returns whether v1.0 supports multi-file / folder batch execution for this job kind.
    pub fn is_batch_supported(self) -> bool {
        matches!(self, Self::Compress | Self::Convert | Self::RemoveBg)
    }

    /// Returns whether this job kind runs AI inference (ONNX / VLM).
    pub fn is_ai_job(self) -> bool {
        matches!(
            self,
            Self::RemoveBg | Self::Upscale | Self::Inpaint | Self::YtAnalyze
        )
    }
}

/// Lifecycle state machine for a queued background job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    /// Returns `true` when the job has reached a final state and will not transition further.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// Typed interpolation value for localized progress message parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MessageParam {
    Text(String),
    Int(i64),
    Uint(u64),
    Float(f64),
}

/// Input payload passed to `enqueue_job`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JobPayload {
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default)]
    pub output_dir: Option<String>,
    #[serde(default)]
    pub options: Map<String, Value>,
}

/// Handle returned immediately when a job is enqueued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobHandle {
    pub job_id: String,
}

/// Summary snapshot returned by `list_jobs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobSummary {
    pub job_id: String,
    pub kind: JobKind,
    pub status: JobStatus,
    pub progress: f32,
    pub message_key: String,
    pub item_index: usize,
    pub item_total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

/// Event payload emitted on `job://progress`.
///
/// Mirrors the TypeScript `JobProgressEvent` contract in `docs/prd/frontend/state-and-ipc.md`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobProgressEvent {
    pub job_id: String,
    pub kind: JobKind,
    pub status: JobStatus,
    pub progress: f32,
    pub message_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_params: Option<BTreeMap<String, MessageParam>>,
    pub item_index: usize,
    pub item_total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}
