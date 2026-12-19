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
}

#[cfg(test)]
mod tests {
    use super::{JobKind, JobProgressEvent, JobStatus, MessageParam};
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn job_kind_enforces_v1_batch_scope() {
        assert!(JobKind::Compress.is_batch_supported());
        assert!(JobKind::Convert.is_batch_supported());
        assert!(JobKind::RemoveBg.is_batch_supported());
        assert!(!JobKind::Upscale.is_batch_supported());
        assert!(!JobKind::Inpaint.is_batch_supported());
        assert!(!JobKind::YtAnalyze.is_batch_supported());
    }

    #[test]
    fn job_progress_event_serializes_with_snake_case_contract() {
        let mut params = BTreeMap::new();
        params.insert("current".to_string(), MessageParam::Uint(2));
        params.insert("total".to_string(), MessageParam::Uint(5));

        let event = JobProgressEvent {
            job_id: "job-123".to_string(),
            kind: JobKind::RemoveBg,
            status: JobStatus::Running,
            progress: 0.4,
            message_key: "job_processing_item".to_string(),
            message_params: Some(params),
            item_index: 2,
            item_total: 5,
            result: None,
            error_code: None,
        };

        let value = serde_json::to_value(&event).expect("JobProgressEvent should serialize");
        assert_eq!(
            value,
            json!({
                "job_id": "job-123",
                "kind": "remove_bg",
                "status": "running",
                "progress": 0.4_f32,
                "message_key": "job_processing_item",
                "message_params": {
                    "current": 2,
                    "total": 5
                },
                "item_index": 2,
                "item_total": 5
            })
        );
    }

    #[test]
    fn job_status_terminal_flags_match_state_machine() {
        assert!(!JobStatus::Queued.is_terminal());
        assert!(!JobStatus::Running.is_terminal());
        assert!(JobStatus::Completed.is_terminal());
        assert!(JobStatus::Failed.is_terminal());
        assert!(JobStatus::Cancelled.is_terminal());
    }
}
