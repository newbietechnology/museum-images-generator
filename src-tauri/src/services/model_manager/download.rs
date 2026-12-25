use crate::model::catalog::{
    MODEL_DOWNLOAD_PROGRESS_EVENT, MODEL_MANIFEST_UPDATED_EVENT, ModelDownloadProgressEvent,
    ModelDownloadStatus, ModelManifestEntry, ModelManifestUpdatedEvent,
};
use crate::model::error::AppError;
use reqwest::StatusCode;
use reqwest::header::RANGE;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio_util::sync::CancellationToken;

/// Safety factor numerator (`1.2x` = `12 / 10`) required by `FR-SET-01` disk guard.
pub const DISK_SPACE_SAFETY_NUMERATOR: u64 = 12;
/// Safety factor denominator (`1.2x` = `12 / 10`).
pub const DISK_SPACE_SAFETY_DENOMINATOR: u64 = 10;

const HASH_BUFFER_BYTES: usize = 64 * 1024;
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(100);
const PROGRESS_EMIT_BYTES: u64 = 256 * 1024;
const BYTES_PER_MIB: u64 = 1024 * 1024;

/// Sink for `model://download-progress` and `model://manifest-updated` events,
/// decoupled from `AppHandle` for offline tests.
pub trait ModelDownloadEmitter: Send + Sync + 'static {
    fn emit_progress(&self, event: ModelDownloadProgressEvent);

    fn emit_manifest_updated(&self, _event: ModelManifestUpdatedEvent) {}
}

/// Production emitter backed by Tauri's `model://download-progress` and `model://manifest-updated`
/// event channels.
pub struct TauriModelDownloadEmitter {
    app: AppHandle,
}

impl TauriModelDownloadEmitter {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl ModelDownloadEmitter for TauriModelDownloadEmitter {
    fn emit_progress(&self, event: ModelDownloadProgressEvent) {
        let _ = self.app.emit(MODEL_DOWNLOAD_PROGRESS_EVENT, event);
    }

    fn emit_manifest_updated(&self, event: ModelManifestUpdatedEvent) {
        let _ = self.app.emit(MODEL_MANIFEST_UPDATED_EVENT, event);
    }
}

/// No-op emitter useful in headless contexts or tests that do not assert progress events.
pub struct NoopModelDownloadEmitter;

impl ModelDownloadEmitter for NoopModelDownloadEmitter {
    fn emit_progress(&self, _event: ModelDownloadProgressEvent) {}
}

/// Abstraction over host filesystem free-space inspection so tests can deterministically
/// verify the `< 1.2x` disk-space guard without filling real disks.
pub trait DiskSpaceChecker: Send + Sync + 'static {
    fn available_bytes(&self, dir: &Path) -> Result<u64, AppError>;
}

/// Zero-dependency OS disk space inspector (`GetDiskFreeSpaceExW` on Windows, `statvfs` on Unix).
pub struct SystemDiskSpaceChecker;

impl DiskSpaceChecker for SystemDiskSpaceChecker {
    fn available_bytes(&self, dir: &Path) -> Result<u64, AppError> {
        let existing_ancestor = find_existing_ancestor(dir)?;
        available_space_for_existing_path(&existing_ancestor)
    }
}

fn find_existing_ancestor(path: &Path) -> Result<PathBuf, AppError> {
    for ancestor in path.ancestors() {
        if !ancestor.as_os_str().is_empty() && ancestor.exists() {
            return Ok(ancestor.to_path_buf());
        }
    }
    std::env::current_dir().map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to resolve existing directory for disk space check: {err}"
        ))
    })
}

#[cfg(windows)]
unsafe extern "system" {
    fn GetDiskFreeSpaceExW(
        lp_directory_name: *const u16,
        lp_free_bytes_available_to_caller: *mut u64,
        lp_total_number_of_bytes: *mut u64,
        lp_total_number_of_free_bytes: *mut u64,
    ) -> i32;
}

#[cfg(windows)]
fn available_space_for_existing_path(path: &Path) -> Result<u64, AppError> {
    use std::os::windows::ffi::OsStrExt;

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut free_bytes_available: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut total_free_bytes: u64 = 0;

    // SAFETY: `wide` is a valid null-terminated UTF-16 path and all output pointers are valid
    // stack-allocated `u64` locations for the duration of the synchronous Win32 API call.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_bytes_available,
            &mut total_bytes,
            &mut total_free_bytes,
        )
    };

    if ok == 0 {
        let os_err = std::io::Error::last_os_error();
        return Err(AppError::ErrOutputNotWritable(format!(
            "Failed to query available disk space for '{}': {os_err}",
            path.display()
        )));
    }

    Ok(free_bytes_available)
}

#[cfg(unix)]
#[repr(C)]
struct StatVfs {
    f_bsize: u64,
    f_frsize: u64,
    f_blocks: u64,
    f_bfree: u64,
    f_bavail: u64,
    f_files: u64,
    f_ffree: u64,
    f_favail: u64,
    f_fsid: u64,
    f_flag: u64,
    f_namemax: u64,
    __f_spare: [i32; 6],
}

#[cfg(unix)]
unsafe extern "C" {
    fn statvfs(path: *const i8, buf: *mut StatVfs) -> i32;
}

#[cfg(unix)]
fn available_space_for_existing_path(path: &Path) -> Result<u64, AppError> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        AppError::ErrValidation("Directory path contains an interior null byte".to_string())
    })?;

    let mut stat = std::mem::MaybeUninit::<StatVfs>::zeroed();
    // SAFETY: `c_path` is a valid null-terminated C string and `stat` is a properly aligned buffer.
    let rc = unsafe { statvfs(c_path.as_ptr(), stat.as_mut_ptr()) };
    if rc != 0 {
        let os_err = std::io::Error::last_os_error();
        return Err(AppError::ErrOutputNotWritable(format!(
            "Failed to query available disk space for '{}': {os_err}",
            path.display()
        )));
    }

    // SAFETY: `statvfs` returned 0, indicating `stat` was initialized by the kernel.
    let stat = unsafe { stat.assume_init() };
    let block_size = if stat.f_frsize > 0 {
        stat.f_frsize
    } else {
        stat.f_bsize
    };
    Ok(stat.f_bavail.saturating_mul(block_size))
}

/// Computes required free bytes (`1.2x` remaining artifact bytes, ceiling division).
pub fn required_disk_bytes(remaining_bytes: u64) -> u64 {
    remaining_bytes
        .saturating_mul(DISK_SPACE_SAFETY_NUMERATOR)
        .div_ceil(DISK_SPACE_SAFETY_DENOMINATOR)
}

/// Verifies that `dir` has at least `1.2x` `remaining_bytes` of free disk space.
pub fn check_disk_space(
    checker: &dyn DiskSpaceChecker,
    dir: &Path,
    remaining_bytes: u64,
) -> Result<(), AppError> {
    if remaining_bytes == 0 {
        return Ok(());
    }
    let required = required_disk_bytes(remaining_bytes);
    let available = checker.available_bytes(dir)?;
    if available < required {
        let needed_mb = required.div_ceil(BYTES_PER_MIB).max(1);
        return Err(AppError::ErrDiskSpace { needed_mb });
    }
    Ok(())
}

/// Computes the streaming lowercase hex SHA-256 digest of a file on disk.
pub fn compute_file_sha256(path: &Path) -> Result<String, AppError> {
    let file = File::open(path).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to open '{}' for SHA-256 verification: {err}",
            path.display()
        ))
    })?;

    let mut reader = BufReader::with_capacity(HASH_BUFFER_BYTES, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; HASH_BUFFER_BYTES];

    loop {
        let read = reader.read(&mut buf).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed while hashing '{}': {err}",
                path.display()
            ))
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }

    Ok(encode_hex_lower(&hasher.finalize()))
}

pub(crate) fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX_DIGITS[(byte >> 4) as usize] as char);
        out.push(HEX_DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Hook invoked when the download transitions into the SHA-256 verification phase.
pub type PhaseCallback<'a> = &'a (dyn Fn(ModelDownloadStatus) + Send + Sync);

/// Downloads `entry` resumably into `<storage_dir>/<id>.<ext>.part`, verifies SHA-256,
/// and atomically promotes it to `<storage_dir>/<id>.<ext>`.
///
/// Guarantees:
/// - Checks `< 1.2x` remaining disk space before starting HTTP transfer (`ErrDiskSpace`).
/// - Preserves `.part` on cancellation so subsequent downloads resume via HTTP `Range`.
/// - Deletes `.part` immediately on SHA-256 mismatch (`ErrModelChecksum`).
pub async fn download_and_verify_model(
    client: &reqwest::Client,
    entry: &ModelManifestEntry,
    storage_dir: &Path,
    disk_checker: &dyn DiskSpaceChecker,
    emitter: &Arc<dyn ModelDownloadEmitter>,
    token: CancellationToken,
    on_phase: PhaseCallback<'_>,
) -> Result<PathBuf, AppError> {
    fs::create_dir_all(storage_dir).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to create model storage directory '{}': {err}",
            storage_dir.display()
        ))
    })?;

    let final_path = storage_dir.join(entry.filename());
    let part_path = storage_dir.join(entry.part_filename());

    let mut existing_bytes = match fs::metadata(&part_path) {
        Ok(meta) if meta.is_file() => meta.len(),
        _ => 0,
    };

    if existing_bytes > entry.size_bytes {
        let _ = fs::remove_file(&part_path);
        existing_bytes = 0;
    }

    let remaining_bytes = entry.size_bytes.saturating_sub(existing_bytes);
    if let Err(err) = check_disk_space(disk_checker, storage_dir, remaining_bytes) {
        emit_terminal_failure(emitter, &entry.id, existing_bytes, entry.size_bytes, &err);
        return Err(err);
    }

    if token.is_cancelled() {
        emit_cancelled(emitter, &entry.id, existing_bytes, entry.size_bytes);
        return Err(AppError::ErrCancelled);
    }

    let mut total_bytes = entry.size_bytes;

    if existing_bytes < entry.size_bytes {
        let (response, resumed_offset, resolved_total) = open_resumable_response(
            client,
            entry,
            &part_path,
            existing_bytes,
            storage_dir,
            disk_checker,
        )
        .await
        .inspect_err(|err| {
            emit_terminal_failure(emitter, &entry.id, existing_bytes, total_bytes, err);
        })?;

        total_bytes = resolved_total;
        if resumed_offset < total_bytes {
            stream_response_to_part(
                response,
                &entry.id,
                &part_path,
                resumed_offset,
                total_bytes,
                emitter,
                &token,
            )
            .await?;
        }
    }

    if token.is_cancelled() {
        emit_cancelled(emitter, &entry.id, total_bytes, total_bytes);
        return Err(AppError::ErrCancelled);
    }

    on_phase(ModelDownloadStatus::Verifying);
    emitter.emit_progress(ModelDownloadProgressEvent {
        model_id: entry.id.clone(),
        status: ModelDownloadStatus::Verifying,
        bytes_downloaded: total_bytes,
        total_bytes,
        speed_bps: 0,
        error_code: None,
    });

    let hash_target = part_path.clone();
    let computed_sha256 = tokio::task::spawn_blocking(move || compute_file_sha256(&hash_target))
        .await
        .map_err(|err| {
            AppError::ErrOutputNotWritable(format!("SHA-256 verification task failed: {err}"))
        })
        .and_then(|res| res)
        .inspect_err(|err| {
            emit_terminal_failure(emitter, &entry.id, total_bytes, total_bytes, err);
        })?;

    if computed_sha256 != entry.sha256 {
        let _ = fs::remove_file(&part_path);
        let err = AppError::ErrModelChecksum(entry.id.clone());
        emit_terminal_failure(emitter, &entry.id, total_bytes, total_bytes, &err);
        return Err(err);
    }

    promote_part_to_final(&part_path, &final_path).inspect_err(|err| {
        emit_terminal_failure(emitter, &entry.id, total_bytes, total_bytes, err);
    })?;

    emitter.emit_progress(ModelDownloadProgressEvent {
        model_id: entry.id.clone(),
        status: ModelDownloadStatus::Completed,
        bytes_downloaded: total_bytes,
        total_bytes,
        speed_bps: 0,
        error_code: None,
    });

    Ok(final_path)
}

async fn open_resumable_response(
    client: &reqwest::Client,
    entry: &ModelManifestEntry,
    part_path: &Path,
    existing_bytes: u64,
    storage_dir: &Path,
    disk_checker: &dyn DiskSpaceChecker,
) -> Result<(reqwest::Response, u64, u64), AppError> {
    let mut request = client.get(&entry.url);
    if existing_bytes > 0 {
        request = request.header(RANGE, format!("bytes={existing_bytes}-"));
    }

    let response = request
        .send()
        .await
        .map_err(|_| AppError::ErrNetworkOffline)?;

    match response.status() {
        StatusCode::PARTIAL_CONTENT if existing_bytes > 0 => {
            let total = response
                .content_length()
                .map(|rem| existing_bytes.saturating_add(rem))
                .unwrap_or(entry.size_bytes);
            Ok((response, existing_bytes, total))
        }
        StatusCode::OK => {
            let total = response.content_length().unwrap_or(entry.size_bytes);
            if existing_bytes > 0 {
                // Server ignored `Range`; verify disk space for the full restart transfer.
                check_disk_space(disk_checker, storage_dir, total)?;
            }
            Ok((response, 0, total))
        }
        StatusCode::RANGE_NOT_SATISFIABLE if existing_bytes > 0 => {
            // Stale or mismatched `.part`; clear and retry cleanly from byte 0.
            let _ = fs::remove_file(part_path);
            check_disk_space(disk_checker, storage_dir, entry.size_bytes)?;
            let retry_resp = client
                .get(&entry.url)
                .send()
                .await
                .map_err(|_| AppError::ErrNetworkOffline)?;
            if retry_resp.status() != StatusCode::OK {
                return Err(AppError::ErrNetworkOffline);
            }
            let total = retry_resp.content_length().unwrap_or(entry.size_bytes);
            Ok((retry_resp, 0, total))
        }
        _ => Err(AppError::ErrNetworkOffline),
    }
}

async fn stream_response_to_part(
    mut response: reqwest::Response,
    model_id: &str,
    part_path: &Path,
    start_offset: u64,
    total_bytes: u64,
    emitter: &Arc<dyn ModelDownloadEmitter>,
    token: &CancellationToken,
) -> Result<(), AppError> {
    let file = if start_offset > 0 {
        OpenOptions::new().create(true).append(true).open(part_path)
    } else {
        File::create(part_path)
    }
    .map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to open partial download file '{}': {err}",
            part_path.display()
        ))
    })?;

    let mut writer = BufWriter::with_capacity(HASH_BUFFER_BYTES, file);
    let mut downloaded = start_offset;
    let started_at = Instant::now();
    let mut session_bytes: u64 = 0;
    let mut last_emit = Instant::now();
    let mut bytes_since_emit: u64 = 0;

    emitter.emit_progress(ModelDownloadProgressEvent {
        model_id: model_id.to_string(),
        status: ModelDownloadStatus::Downloading,
        bytes_downloaded: downloaded,
        total_bytes,
        speed_bps: 0,
        error_code: None,
    });

    loop {
        let next_chunk = tokio::select! {
            biased;
            _ = token.cancelled() => {
                let _ = writer.flush();
                emit_cancelled(emitter, model_id, downloaded, total_bytes);
                return Err(AppError::ErrCancelled);
            }
            chunk = response.chunk() => chunk,
        };

        let chunk = match next_chunk {
            Ok(Some(bytes)) => bytes,
            Ok(None) => break,
            Err(_) => {
                let _ = writer.flush();
                let err = AppError::ErrNetworkOffline;
                emit_terminal_failure(emitter, model_id, downloaded, total_bytes, &err);
                return Err(err);
            }
        };

        if let Err(err) = writer.write_all(&chunk) {
            let app_err = AppError::ErrOutputNotWritable(format!(
                "Failed writing partial model file '{}': {err}",
                part_path.display()
            ));
            emit_terminal_failure(emitter, model_id, downloaded, total_bytes, &app_err);
            return Err(app_err);
        }

        let chunk_len = chunk.len() as u64;
        downloaded = downloaded.saturating_add(chunk_len);
        session_bytes = session_bytes.saturating_add(chunk_len);
        bytes_since_emit = bytes_since_emit.saturating_add(chunk_len);

        let elapsed = started_at.elapsed().as_secs_f64();
        let speed_bps = if elapsed > 0.001 {
            (session_bytes as f64 / elapsed) as u64
        } else {
            0
        };

        if last_emit.elapsed() >= PROGRESS_EMIT_INTERVAL
            || bytes_since_emit >= PROGRESS_EMIT_BYTES
            || downloaded >= total_bytes
        {
            emitter.emit_progress(ModelDownloadProgressEvent {
                model_id: model_id.to_string(),
                status: ModelDownloadStatus::Downloading,
                bytes_downloaded: downloaded,
                total_bytes,
                speed_bps,
                error_code: None,
            });
            last_emit = Instant::now();
            bytes_since_emit = 0;
        }
    }

    writer.flush().map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed flushing partial model file '{}': {err}",
            part_path.display()
        ))
    })?;
    if let Ok(inner_file) = writer.into_inner() {
        let _ = inner_file.sync_all();
    }

    Ok(())
}

fn promote_part_to_final(part_path: &Path, final_path: &Path) -> Result<(), AppError> {
    if final_path.exists() {
        fs::remove_file(final_path).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed replacing existing model file '{}': {err}",
                final_path.display()
            ))
        })?;
    }

    fs::rename(part_path, final_path).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed committing verified model file '{}': {err}",
            final_path.display()
        ))
    })
}

fn emit_cancelled(
    emitter: &Arc<dyn ModelDownloadEmitter>,
    model_id: &str,
    bytes_downloaded: u64,
    total_bytes: u64,
) {
    emitter.emit_progress(ModelDownloadProgressEvent {
        model_id: model_id.to_string(),
        status: ModelDownloadStatus::Cancelled,
        bytes_downloaded,
        total_bytes,
        speed_bps: 0,
        error_code: Some(AppError::ErrCancelled.code().to_string()),
    });
}

fn emit_terminal_failure(
    emitter: &Arc<dyn ModelDownloadEmitter>,
    model_id: &str,
    bytes_downloaded: u64,
    total_bytes: u64,
    err: &AppError,
) {
    emitter.emit_progress(ModelDownloadProgressEvent {
        model_id: model_id.to_string(),
        status: ModelDownloadStatus::Failed,
        bytes_downloaded,
        total_bytes,
        speed_bps: 0,
        error_code: Some(err.code().to_string()),
    });
}
