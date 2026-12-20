use crate::model::error::AppError;
use crate::model::support::{SupportTicketRequest, SupportTicketResponse};
use crate::services::logger;
use crate::services::support;

/// Appends a sanitized `[FE]` entry to `app.log` on a blocking worker thread.
#[tauri::command]
pub async fn log_frontend_error(
    level: String,
    source: String,
    route: String,
    message: String,
) -> Result<(), AppError> {
    tokio::task::spawn_blocking(move || logger::log_frontend(&level, &source, &route, &message))
        .await
        .map_err(|err| AppError::ErrOutputNotWritable(format!("Frontend log task failed: {err}")))?
        .map_err(|err| AppError::ErrOutputNotWritable(format!("Failed to write log entry: {err}")))
}

/// Validates and submits a user-initiated support ticket via `MIG_SUPPORT_ENDPOINT`
/// (live `reqwest` multipart upload) or the local mock fallback when unset.
#[tauri::command]
pub async fn submit_support_ticket(
    request: SupportTicketRequest,
) -> Result<SupportTicketResponse, AppError> {
    let route = request.active_route.clone();
    support::submit_support_ticket(request)
        .await
        .map_err(|err| err.logged_at("commands::support::submit_support_ticket", &route))
}
