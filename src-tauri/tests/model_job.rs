use museum_image_generator_lib::model::job::{JobKind, JobProgressEvent, JobStatus, MessageParam};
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
        error_message: None,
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
