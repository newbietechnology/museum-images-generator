use crate::model::error::AppError;
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::download::{
    DiskSpaceChecker, check_disk_space, compute_file_sha256,
};
use serde_json::Value;
use std::collections::VecDeque;
use std::fs;
use std::future::Future;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_shell::ShellExt;
use tauri_plugin_shell::process::CommandEvent;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Writable subdirectory under `$APPDATA` holding user-updated sidecars (e.g. via `update_ytdlp`).
pub const SIDECAR_BIN_SUBDIR: &str = "bin";

/// Isolated cache subdirectory under `$APPCACHE` holding per-session YouTube temp files.
pub const YT_SESSIONS_SUBDIR: &str = "yt_sessions";

/// Official GitHub latest-release API endpoint for `yt-dlp` updates (`FR-YT-08`).
pub const YTDLP_LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";

/// Hard upper bound (`100 MiB`) on downloaded `yt-dlp` release binaries.
pub const MAX_YTDLP_BINARY_BYTES: u64 = 100 * 1024 * 1024;

const MAX_YTDLP_CHECKSUMS_BYTES: usize = 64 * 1024;
const UPDATE_HTTP_TIMEOUT_SECS: u64 = 120;
const DEFAULT_YTDLP_DISK_RESERVE_BYTES: u64 = 40 * 1024 * 1024;

const ALLOWED_YTDLP_RELEASE_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// Default upper bound for `yt-dlp` metadata extraction before aborting the child process.
pub const METADATA_TIMEOUT_SECS: u64 = 30;

/// Default upper bound for `yt-dlp` `<= 720p` video download (`10 min`).
pub const DOWNLOAD_TIMEOUT_SECS: u64 = 600;

/// Short upper bound for best-effort single-language `yt-dlp` caption download (`20 s`).
pub const CAPTION_TIMEOUT_SECS: u64 = 20;

/// Default upper bound for LGPL `ffmpeg` scene/interval frame scanning (`3 min`).
pub const FFMPEG_SCAN_TIMEOUT_SECS: u64 = 180;

/// Hard file-size cap (`512 MiB`) passed to `yt-dlp --max-filesize` for temp video downloads.
pub const MAX_DOWNLOAD_FILESIZE_MB: u64 = 512;

/// Maximum captured stdout/stderr bytes from a single `yt-dlp` metadata invocation (`8 MiB`).
const MAX_SIDECAR_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

/// Maximum retained stdout/stderr diagnostic tail for streaming downloads/scans (`256 KiB`).
pub const MAX_STREAMING_TAIL_BYTES: usize = 256 * 1024;

/// Prefix emitted by our custom `yt-dlp --progress-template` for structured progress parsing.
const PROGRESS_TEMPLATE_PREFIX: &str = "MIG_PROGRESS|";

/// Line-by-line streaming callback invoked on stdout/stderr progress lines from sidecars.
pub type SidecarLineCallback = Arc<dyn Fn(&str) + Send + Sync>;

/// Execution options for cancellable, streaming sidecar invocations.
#[derive(Clone)]
pub struct SidecarRunOptions {
    pub timeout: Duration,
    pub cancel: CancellationToken,
    pub on_line: Option<SidecarLineCallback>,
}

impl Default for SidecarRunOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(METADATA_TIMEOUT_SECS),
            cancel: CancellationToken::new(),
            on_line: None,
        }
    }
}

/// Splits raw stdout/stderr chunks on `\r` and `\n` for live progress callbacks while
/// retaining a bounded diagnostic tail (preventing unbounded memory growth on long runs).
pub struct StreamingLineCapture {
    pending: Vec<u8>,
    tail: VecDeque<u8>,
    tail_limit: usize,
    on_line: Option<SidecarLineCallback>,
}

impl StreamingLineCapture {
    /// Creates a new capture retaining at most `tail_limit` trailing bytes.
    pub fn new(tail_limit: usize, on_line: Option<SidecarLineCallback>) -> Self {
        Self {
            pending: Vec::new(),
            tail: VecDeque::with_capacity(tail_limit.min(4096)),
            tail_limit,
            on_line,
        }
    }

    /// Feeds raw output bytes, dispatching each `\r`/`\n`-terminated non-empty line to `on_line`.
    pub fn push_bytes(&mut self, bytes: &[u8]) {
        if self.tail_limit > 0 {
            if bytes.len() >= self.tail_limit {
                self.tail.clear();
                let start = bytes.len() - self.tail_limit;
                self.tail.extend(&bytes[start..]);
            } else {
                let overflow = self
                    .tail
                    .len()
                    .saturating_add(bytes.len())
                    .saturating_sub(self.tail_limit);
                if overflow > 0 {
                    self.tail.drain(..overflow);
                }
                self.tail.extend(bytes);
            }
        }

        for &byte in bytes {
            if byte == b'\r' || byte == b'\n' {
                self.flush_pending();
            } else if self.pending.len() < 16 * 1024 {
                self.pending.push(byte);
            }
        }
    }

    /// Flushes any trailing partial line at EOF.
    pub fn finish(&mut self) {
        self.flush_pending();
    }

    /// Returns the bounded diagnostic tail as UTF-8 (lossy if a multi-byte char was clipped).
    pub fn into_tail_string(mut self) -> String {
        let slice = self.tail.make_contiguous();
        String::from_utf8_lossy(slice).into_owned()
    }

    fn flush_pending(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        if let Some(callback) = &self.on_line {
            let line = String::from_utf8_lossy(&self.pending);
            callback(line.as_ref());
        }
        self.pending.clear();
    }
}

/// Managed external sidecar binaries registered under `bundle.externalBin`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidecarKind {
    YtDlp,
    Ffmpeg,
}

impl SidecarKind {
    /// Returns the Tauri `externalBin` sidecar identifier passed to `app.shell().sidecar(...)`.
    pub fn sidecar_name(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "ffmpeg",
        }
    }

    /// Returns the platform executable filename used under `$APPDATA/bin/`.
    pub fn executable_name(self) -> &'static str {
        #[cfg(windows)]
        {
            match self {
                Self::YtDlp => "yt-dlp.exe",
                Self::Ffmpeg => "ffmpeg.exe",
            }
        }
        #[cfg(not(windows))]
        {
            self.sidecar_name()
        }
    }
}

/// Captured output from a completed sidecar invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidecarOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

/// Injectable async sidecar runner so feature services remain testable 100% offline.
pub trait YtSidecarRunner: Send + Sync {
    fn run_ytdlp<'a>(
        &'a self,
        args: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>>;

    fn run_sidecar<'a>(
        &'a self,
        kind: SidecarKind,
        args: &'a [String],
        options: SidecarRunOptions,
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>>;

    /// Optional directory containing the bundled LGPL `ffmpeg` executable for `yt-dlp --ffmpeg-location`.
    fn ffmpeg_binary_dir(&self) -> Option<PathBuf> {
        None
    }
}

/// Production sidecar runner preferring `$APPDATA/bin/yt-dlp` overrides and falling back
/// to the bundled `tauri-plugin-shell` sidecar binaries.
#[derive(Clone)]
pub struct TauriShellSidecarRunner {
    app: AppHandle,
    app_data_dir: Option<PathBuf>,
    timeout: Duration,
}

impl TauriShellSidecarRunner {
    /// Creates a sidecar runner backed by `app` with optional writable `$APPDATA` override lookup.
    pub fn new(app: AppHandle, app_data_dir: Option<PathBuf>) -> Self {
        Self {
            app,
            app_data_dir,
            timeout: Duration::from_secs(METADATA_TIMEOUT_SECS),
        }
    }

    async fn run_bundled_ytdlp(&self, args: &[String]) -> Result<SidecarOutput, AppError> {
        let command = self
            .app
            .shell()
            .sidecar(SidecarKind::YtDlp.sidecar_name())
            .map_err(|err| {
                AppError::ErrYtUnavailable(format!("Failed to resolve yt-dlp sidecar: {err}"))
            })?
            .args(args);

        let (mut rx, child) = command.spawn().map_err(|err| {
            AppError::ErrYtUnavailable(format!("Failed to spawn yt-dlp sidecar: {err}"))
        })?;
        let child_pid = child.pid();

        let collect = async {
            let mut stdout_buf: Vec<u8> = Vec::new();
            let mut stderr_buf: Vec<u8> = Vec::new();
            let mut exit_code: i32 = -1;

            while let Some(event) = rx.recv().await {
                match event {
                    CommandEvent::Stdout(bytes) => {
                        append_bounded(&mut stdout_buf, &bytes, MAX_SIDECAR_OUTPUT_BYTES)?;
                    }
                    CommandEvent::Stderr(bytes) => {
                        append_bounded(&mut stderr_buf, &bytes, MAX_SIDECAR_OUTPUT_BYTES)?;
                    }
                    CommandEvent::Error(err_msg) => {
                        return Err(AppError::ErrYtUnavailable(format!(
                            "yt-dlp process error: {err_msg}"
                        )));
                    }
                    CommandEvent::Terminated(payload) => {
                        exit_code = payload.code.unwrap_or(-1);
                    }
                    _ => {}
                }
            }

            Ok(SidecarOutput {
                stdout: String::from_utf8_lossy(&stdout_buf).into_owned(),
                stderr: String::from_utf8_lossy(&stderr_buf).into_owned(),
                exit_code,
            })
        };

        match tokio::time::timeout(self.timeout, collect).await {
            Ok(Ok(output)) => Ok(output),
            Ok(Err(err)) => {
                kill_pid_tree(child_pid);
                let _ = child.kill();
                Err(err)
            }
            Err(_) => {
                kill_pid_tree(child_pid);
                let _ = child.kill();
                log_backend(
                    LogLevel::Warn,
                    "services::sidecar_yt",
                    Some("/thumbnail"),
                    "yt-dlp metadata command timed out and child process was terminated",
                );
                Err(AppError::ErrNetworkOffline)
            }
        }
    }

    async fn run_bundled_sidecar_streaming(
        &self,
        kind: SidecarKind,
        args: &[String],
        options: SidecarRunOptions,
    ) -> Result<SidecarOutput, AppError> {
        if options.cancel.is_cancelled() {
            return Err(AppError::ErrCancelled);
        }

        let name = kind.sidecar_name();
        let command = self
            .app
            .shell()
            .sidecar(name)
            .map_err(|err| {
                AppError::ErrYtUnavailable(format!("Failed to resolve {name} sidecar: {err}"))
            })?
            .args(args);

        let (mut rx, child) = command.spawn().map_err(|err| {
            AppError::ErrYtUnavailable(format!("Failed to spawn {name} sidecar: {err}"))
        })?;
        let child_pid = child.pid();

        let mut stdout_cap =
            StreamingLineCapture::new(MAX_STREAMING_TAIL_BYTES, options.on_line.clone());
        let mut stderr_cap =
            StreamingLineCapture::new(MAX_STREAMING_TAIL_BYTES, options.on_line.clone());
        let mut exit_code: i32 = -1;
        let deadline = tokio::time::sleep(options.timeout);
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                biased;
                _ = options.cancel.cancelled() => {
                    kill_pid_tree(child_pid);
                    let _ = child.kill();
                    return Err(AppError::ErrCancelled);
                }
                _ = &mut deadline => {
                    kill_pid_tree(child_pid);
                    let _ = child.kill();
                    log_backend(
                        LogLevel::Warn,
                        "services::sidecar_yt",
                        Some("/thumbnail"),
                        &format!("{name} sidecar command timed out and was terminated"),
                    );
                    return Err(match kind {
                        SidecarKind::YtDlp => AppError::ErrNetworkOffline,
                        SidecarKind::Ffmpeg => AppError::ErrYtUnavailable(
                            "ffmpeg frame scanning timed out".to_string(),
                        ),
                    });
                }
                maybe_event = rx.recv() => {
                    match maybe_event {
                        Some(CommandEvent::Stdout(bytes)) => stdout_cap.push_bytes(&bytes),
                        Some(CommandEvent::Stderr(bytes)) => stderr_cap.push_bytes(&bytes),
                        Some(CommandEvent::Error(err_msg)) => {
                            kill_pid_tree(child_pid);
                            let _ = child.kill();
                            return Err(AppError::ErrYtUnavailable(format!(
                                "{name} process error: {err_msg}"
                            )));
                        }
                        Some(CommandEvent::Terminated(payload)) => {
                            exit_code = payload.code.unwrap_or(-1);
                        }
                        Some(_) => {}
                        None => break,
                    }
                }
            }
        }

        stdout_cap.finish();
        stderr_cap.finish();
        Ok(SidecarOutput {
            stdout: stdout_cap.into_tail_string(),
            stderr: stderr_cap.into_tail_string(),
            exit_code,
        })
    }

    async fn run_override_ytdlp(
        &self,
        binary_path: PathBuf,
        args: Vec<String>,
    ) -> Result<SidecarOutput, AppError> {
        let timeout = self.timeout;
        tokio::task::spawn_blocking(move || run_override_blocking(&binary_path, &args, timeout))
            .await
            .map_err(|err| {
                AppError::ErrYtUnavailable(format!("yt-dlp worker task failed: {err}"))
            })?
    }
}

impl YtSidecarRunner for TauriShellSidecarRunner {
    fn run_ytdlp<'a>(
        &'a self,
        args: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        let args_owned = args.to_vec();
        Box::pin(async move {
            if let Some(override_path) = self
                .app_data_dir
                .as_deref()
                .and_then(|dir| resolve_override_binary(dir, SidecarKind::YtDlp))
            {
                return self.run_override_ytdlp(override_path, args_owned).await;
            }
            self.run_bundled_ytdlp(&args_owned).await
        })
    }

    fn run_sidecar<'a>(
        &'a self,
        kind: SidecarKind,
        args: &'a [String],
        options: SidecarRunOptions,
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        let args_owned = args.to_vec();
        Box::pin(async move {
            if kind == SidecarKind::YtDlp
                && let Some(override_path) = self
                    .app_data_dir
                    .as_deref()
                    .and_then(|dir| resolve_override_binary(dir, SidecarKind::YtDlp))
            {
                return tokio::task::spawn_blocking(move || {
                    run_binary_with_options(&override_path, &args_owned, options)
                })
                .await
                .map_err(|err| {
                    AppError::ErrYtUnavailable(format!("yt-dlp worker task failed: {err}"))
                })?;
            }
            self.run_bundled_sidecar_streaming(kind, &args_owned, options)
                .await
        })
    }

    fn ffmpeg_binary_dir(&self) -> Option<PathBuf> {
        let dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))?;
        dir.join(SidecarKind::Ffmpeg.executable_name())
            .is_file()
            .then_some(dir)
    }
}

/// Runs a local binary synchronously with streaming `\r`/`\n` line callbacks, bounded
/// diagnostic tails, timeout enforcement, and immediate process-tree termination on cancel.
pub fn run_binary_with_options(
    binary_path: &Path,
    args: &[String],
    options: SidecarRunOptions,
) -> Result<SidecarOutput, AppError> {
    use std::io::Read;
    use std::process::Command;
    use std::time::Instant;

    if options.cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let mut command = Command::new(binary_path);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = command.spawn().map_err(|err| {
        AppError::ErrYtUnavailable(format!(
            "Failed to launch binary '{}': {err}",
            binary_path.display()
        ))
    })?;
    let child_pid = child.id();

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let on_stdout_line = options.on_line.clone();
    let on_stderr_line = options.on_line.clone();

    let stdout_thread = std::thread::spawn(move || -> String {
        let mut capture = StreamingLineCapture::new(MAX_STREAMING_TAIL_BYTES, on_stdout_line);
        if let Some(mut pipe) = stdout_pipe {
            let mut buf = [0u8; 4096];
            while let Ok(read) = pipe.read(&mut buf) {
                if read == 0 {
                    break;
                }
                capture.push_bytes(&buf[..read]);
            }
        }
        capture.finish();
        capture.into_tail_string()
    });

    let stderr_thread = std::thread::spawn(move || -> String {
        let mut capture = StreamingLineCapture::new(MAX_STREAMING_TAIL_BYTES, on_stderr_line);
        if let Some(mut pipe) = stderr_pipe {
            let mut buf = [0u8; 4096];
            while let Ok(read) = pipe.read(&mut buf) {
                if read == 0 {
                    break;
                }
                capture.push_bytes(&buf[..read]);
            }
        }
        capture.finish();
        capture.into_tail_string()
    });

    let start = Instant::now();
    let exit_code = loop {
        if options.cancel.is_cancelled() {
            kill_pid_tree(child_pid);
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::ErrCancelled);
        }

        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(-1),
            Ok(None) => {
                if start.elapsed() >= options.timeout {
                    kill_pid_tree(child_pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AppError::ErrNetworkOffline);
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => {
                kill_pid_tree(child_pid);
                let _ = child.kill();
                let _ = child.wait();
                return Err(AppError::ErrYtUnavailable(format!(
                    "Failed waiting for child process: {err}"
                )));
            }
        }
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();

    Ok(SidecarOutput {
        stdout,
        stderr,
        exit_code,
    })
}

fn kill_pid_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
    }
}

fn append_bounded(target: &mut Vec<u8>, chunk: &[u8], limit: usize) -> Result<(), AppError> {
    if target.len().saturating_add(chunk.len()) > limit {
        return Err(AppError::ErrYtUnavailable(
            "yt-dlp output exceeded safety limit".to_string(),
        ));
    }
    target.extend_from_slice(chunk);
    Ok(())
}

fn run_override_blocking(
    binary_path: &Path,
    args: &[String],
    timeout: Duration,
) -> Result<SidecarOutput, AppError> {
    use std::io::Read;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    let mut command = Command::new(binary_path);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = command.spawn().map_err(|err| {
        AppError::ErrYtUnavailable(format!("Failed to launch override yt-dlp binary: {err}"))
    })?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let overflowed = Arc::new(AtomicBool::new(false));
    let stdout_overflow = Arc::clone(&overflowed);
    let stderr_overflow = Arc::clone(&overflowed);

    let stdout_thread = std::thread::spawn(move || -> Result<Vec<u8>, AppError> {
        let mut buf = Vec::new();
        if let Some(pipe) = stdout_pipe {
            let mut limited = pipe.take((MAX_SIDECAR_OUTPUT_BYTES + 1) as u64);
            limited.read_to_end(&mut buf).map_err(|err| {
                AppError::ErrYtUnavailable(format!("Failed reading yt-dlp stdout: {err}"))
            })?;
            if buf.len() > MAX_SIDECAR_OUTPUT_BYTES {
                stdout_overflow.store(true, Ordering::Relaxed);
                return Err(AppError::ErrYtUnavailable(
                    "yt-dlp stdout exceeded safety limit".to_string(),
                ));
            }
        }
        Ok(buf)
    });

    let stderr_thread = std::thread::spawn(move || -> Result<Vec<u8>, AppError> {
        let mut buf = Vec::new();
        if let Some(pipe) = stderr_pipe {
            let mut limited = pipe.take((MAX_SIDECAR_OUTPUT_BYTES + 1) as u64);
            limited.read_to_end(&mut buf).map_err(|err| {
                AppError::ErrYtUnavailable(format!("Failed reading yt-dlp stderr: {err}"))
            })?;
            if buf.len() > MAX_SIDECAR_OUTPUT_BYTES {
                stderr_overflow.store(true, Ordering::Relaxed);
                return Err(AppError::ErrYtUnavailable(
                    "yt-dlp stderr exceeded safety limit".to_string(),
                ));
            }
        }
        Ok(buf)
    });

    let start = Instant::now();
    let exit_code = loop {
        if overflowed.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_thread.join();
            let _ = stderr_thread.join();
            return Err(AppError::ErrYtUnavailable(
                "yt-dlp output exceeded safety limit".to_string(),
            ));
        }

        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(-1),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    log_backend(
                        LogLevel::Warn,
                        "services::sidecar_yt",
                        Some("/thumbnail"),
                        "Override yt-dlp command timed out and child process was terminated",
                    );
                    return Err(AppError::ErrNetworkOffline);
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(AppError::ErrYtUnavailable(format!(
                    "Failed waiting for yt-dlp process: {err}"
                )));
            }
        }
    };

    let stdout_bytes = stdout_thread.join().map_err(|_| {
        AppError::ErrYtUnavailable(
            "yt-dlp stdout reader thread terminated unexpectedly".to_string(),
        )
    })??;
    let stderr_bytes = stderr_thread.join().map_err(|_| {
        AppError::ErrYtUnavailable(
            "yt-dlp stderr reader thread terminated unexpectedly".to_string(),
        )
    })??;

    Ok(SidecarOutput {
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
        exit_code,
    })
}

/// Checks for a writable user-updated sidecar binary under `<app_data_dir>/bin/<executable>`.
///
/// Rejects symlinks and Windows reparse points to prevent unexpected binary redirection.
pub fn resolve_override_binary(app_data_dir: &Path, kind: SidecarKind) -> Option<PathBuf> {
    let candidate = app_data_dir
        .join(SIDECAR_BIN_SUBDIR)
        .join(kind.executable_name());
    let meta = std::fs::symlink_metadata(&candidate).ok()?;
    if meta.file_type().is_symlink() || is_windows_reparse_point(&meta) {
        return None;
    }
    if meta.is_file() {
        Some(candidate)
    } else {
        None
    }
}

#[cfg(windows)]
fn is_windows_reparse_point(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

#[cfg(not(windows))]
fn is_windows_reparse_point(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Builds the hardened argument vector for `yt-dlp` metadata & captions inspection.
///
/// Always passes `--no-playlist`, `--skip-download`, `--no-warnings`, and `--` directly
/// before `normalized_url` so crafted URLs cannot be parsed as CLI flags.
pub fn build_metadata_args(normalized_url: &str) -> Vec<String> {
    vec![
        "--dump-single-json".to_string(),
        "--no-playlist".to_string(),
        "--skip-download".to_string(),
        "--no-warnings".to_string(),
        "--".to_string(),
        normalized_url.to_string(),
    ]
}

/// Builds the hardened argument vector for controlled `<= max_height` (default `720p`) video-only
/// download into `media_dir` (captions are fetched separately as best-effort so subtitle rate
/// limits cannot abort the video download).
pub fn build_download_args(
    normalized_url: &str,
    media_dir: &Path,
    download_sections: &[String],
    max_height: u32,
    max_filesize_mb: u64,
    ffmpeg_location: Option<&Path>,
) -> Vec<String> {
    let capped_height = max_height.clamp(144, 720);
    let capped_mb = max_filesize_mb.clamp(32, MAX_DOWNLOAD_FILESIZE_MB);
    let format_selector = format!(
        "best[height<={capped_height}][ext=mp4]/bestvideo[height<={capped_height}][ext=mp4]+bestaudio[ext=m4a]/best[height<={capped_height}]"
    );
    let output_template = media_dir
        .join("video.%(ext)s")
        .to_string_lossy()
        .into_owned();

    let mut args = vec![
        "--format".to_string(),
        format_selector,
        "--merge-output-format".to_string(),
        "mp4".to_string(),
        "--max-filesize".to_string(),
        format!("{capped_mb}M"),
        "--no-playlist".to_string(),
        "--no-warnings".to_string(),
        "--newline".to_string(),
        "--progress-template".to_string(),
        format!(
            "download:{PROGRESS_TEMPLATE_PREFIX}%(progress._percent_str)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s"
        ),
        "--output".to_string(),
        output_template,
    ];

    if let Some(dir) = ffmpeg_location {
        args.push("--ffmpeg-location".to_string());
        args.push(dir.to_string_lossy().into_owned());
    }

    for section in download_sections {
        let trimmed = section.trim();
        if !trimmed.is_empty() {
            args.push("--download-sections".to_string());
            args.push(trimmed.to_string());
        }
    }

    args.push("--".to_string());
    args.push(normalized_url.to_string());
    args
}

/// Builds the hardened argument vector for best-effort, single-language caption download into
/// `media_dir` without downloading the video stream.
pub fn build_caption_args(normalized_url: &str, media_dir: &Path, sub_lang: &str) -> Vec<String> {
    let output_template = media_dir
        .join("video.%(ext)s")
        .to_string_lossy()
        .into_owned();

    vec![
        "--skip-download".to_string(),
        "--no-playlist".to_string(),
        "--no-warnings".to_string(),
        "--write-subs".to_string(),
        "--write-auto-subs".to_string(),
        "--sub-langs".to_string(),
        sub_lang.trim().to_string(),
        "--sub-format".to_string(),
        "vtt/srt/best".to_string(),
        "--output".to_string(),
        output_template,
        "--".to_string(),
        normalized_url.to_string(),
    ]
}

/// Parses a `yt-dlp` progress output line into a normalized fraction in `0.0..=1.0`.
pub fn parse_ytdlp_progress_line(line: &str) -> Option<f32> {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix(PROGRESS_TEMPLATE_PREFIX) {
        let mut parts = rest.split('|');
        let pct_str = parts.next().unwrap_or("").trim();
        let downloaded_str = parts.next().unwrap_or("").trim();
        let total_str = parts.next().unwrap_or("").trim();
        let est_str = parts.next().unwrap_or("").trim();

        if let Some(pct) = parse_percent_token(pct_str) {
            return Some((pct / 100.0).clamp(0.0, 1.0));
        }

        if let Ok(downloaded) = downloaded_str.parse::<f64>()
            && downloaded.is_finite()
            && downloaded >= 0.0
        {
            let denom = total_str
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
                .or_else(|| {
                    est_str
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && *v > 0.0)
                });
            if let Some(total) = denom {
                return Some(((downloaded / total) as f32).clamp(0.0, 1.0));
            }
        }
        return None;
    }

    if let Some(after) = trimmed.strip_prefix("[download]") {
        for token in after.split_whitespace() {
            if let Some(pct) = parse_percent_token(token) {
                return Some((pct / 100.0).clamp(0.0, 1.0));
            }
        }
    }

    None
}

fn parse_percent_token(raw: &str) -> Option<f32> {
    let stripped = raw.trim().strip_suffix('%')?.trim();
    let value = stripped.parse::<f32>().ok()?;
    if value.is_finite() && value >= 0.0 {
        Some(value)
    } else {
        None
    }
}

/// Maps `yt-dlp` stderr output into a typed, sanitized [`AppError`].
pub fn map_ytdlp_stderr_to_error(stderr: &str) -> AppError {
    let lower = stderr.to_ascii_lowercase();

    let http_unavailable_markers = [
        ("http error 403", "YouTube denied access (HTTP 403)"),
        ("http error 404", "YouTube video not found (HTTP 404)"),
        (
            "http error 410",
            "YouTube video is no longer available (HTTP 410)",
        ),
        (
            "http error 429",
            "YouTube rate-limited the request (HTTP 429)",
        ),
        (
            "http error 451",
            "YouTube video unavailable for legal reasons (HTTP 451)",
        ),
    ];
    for (marker, summary) in http_unavailable_markers {
        if lower.contains(marker) {
            return AppError::ErrYtUnavailable(summary.to_string());
        }
    }

    let network_markers = [
        "getaddrinfo failed",
        "temporary failure in name resolution",
        "failed to resolve",
        "name or service not known",
        "nodename nor servname provided",
        "network is unreachable",
        "connection refused",
        "connection reset",
        "timed out",
        "urlopen error",
        "ssl: ",
        "proxyerror",
    ];
    if network_markers.iter().any(|marker| lower.contains(marker)) {
        return AppError::ErrNetworkOffline;
    }

    if lower.contains("unsupported url") || lower.contains("is not a valid url") {
        return AppError::ErrValidation("Unsupported or invalid YouTube URL".to_string());
    }

    let unavailable_markers = [
        ("private video", "YouTube video is private"),
        (
            "sign in to confirm your age",
            "YouTube video is age-restricted",
        ),
        ("members-only", "YouTube video is members-only"),
        (
            "not available in your country",
            "YouTube video is geo-restricted",
        ),
        ("copyright", "YouTube video was removed due to copyright"),
        ("video unavailable", "YouTube video is unavailable"),
        ("this video has been removed", "YouTube video was removed"),
        ("premieres in", "YouTube premiere has not started yet"),
        (
            "live event will begin",
            "YouTube live event has not started yet",
        ),
    ];
    for (marker, summary) in unavailable_markers {
        if lower.contains(marker) {
            return AppError::ErrYtUnavailable(summary.to_string());
        }
    }

    let sanitized_line = stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| {
            if line.len() > 240 {
                let mut end = 240;
                while !line.is_char_boundary(end) {
                    end -= 1;
                }
                format!("{}...", &line[..end])
            } else {
                line.to_string()
            }
        })
        .unwrap_or_else(|| "Failed to fetch YouTube video metadata".to_string());

    AppError::ErrYtUnavailable(sanitized_line)
}

/// Validates that an `ffmpeg -version` banner represents a genuine LGPL-compliant build
/// (requiring `ffmpeg version` and `configuration:` headers and strictly forbidding
/// `--enable-gpl` / `--enable-nonfree` flags).
pub fn verify_ffmpeg_lgpl_banner(version_output: &str) -> Result<(), AppError> {
    let trimmed = version_output.trim();
    if trimmed.is_empty() {
        return Err(AppError::ErrValidation(
            "ffmpeg version output is empty".to_string(),
        ));
    }

    let lower = trimmed.to_ascii_lowercase();
    if !lower.contains("ffmpeg version") || !lower.contains("configuration:") {
        return Err(AppError::ErrValidation(
            "Unexpected ffmpeg version output: missing version or configuration header".to_string(),
        ));
    }

    for token in lower.split_whitespace() {
        if token == "--enable-gpl" || token == "--enable-nonfree" {
            return Err(AppError::ErrValidation(
                "Refusing non-LGPL ffmpeg binary containing GPL or nonfree flags".to_string(),
            ));
        }
    }

    Ok(())
}

/// RAII temp-directory guard for a single `/thumbnail` YouTube session under
/// `$APPCACHE/yt_sessions/<uuid>/`.
///
/// Guarantees automatic cleanup of downloaded videos, captions, and extracted frames
/// on completion, cancellation, error, or panic unwind.
#[derive(Debug)]
pub struct YtSessionTempDir {
    session_id: String,
    root_dir: PathBuf,
    cleaned: AtomicBool,
}

impl YtSessionTempDir {
    /// Creates a new isolated UUID session directory with `media/` and `frames/` subfolders.
    pub fn create(cache_root: &Path) -> Result<Self, AppError> {
        let sessions_root = cache_root.join(YT_SESSIONS_SUBDIR);
        reject_symlink_path(&sessions_root)?;
        fs::create_dir_all(&sessions_root).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to create YouTube sessions cache directory: {err}"
            ))
        })?;

        let session_id = Uuid::new_v4().to_string();
        let root_dir = sessions_root.join(&session_id);
        let media_dir = root_dir.join("media");
        let frames_dir = root_dir.join("frames");

        fs::create_dir_all(&media_dir).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to create YouTube session media directory: {err}"
            ))
        })?;
        fs::create_dir_all(&frames_dir).map_err(|err| {
            let _ = remove_dir_tree_safe(&root_dir);
            AppError::ErrOutputNotWritable(format!(
                "Failed to create YouTube session frames directory: {err}"
            ))
        })?;

        Ok(Self {
            session_id,
            root_dir,
            cleaned: AtomicBool::new(false),
        })
    }

    /// Returns the UUID v4 session identifier.
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Returns the session root path (`$APPCACHE/yt_sessions/<uuid>`).
    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// Returns the subdirectory storing the temporary video stream and downloaded captions.
    pub fn media_dir(&self) -> PathBuf {
        self.root_dir.join("media")
    }

    /// Returns the subdirectory storing candidate JPEG frames scanned by LGPL `ffmpeg`.
    pub fn frames_dir(&self) -> PathBuf {
        self.root_dir.join("frames")
    }

    /// Deletes downloaded video/stream files inside `media/` immediately while keeping
    /// subtitle files (`.vtt`/`.srt`) and scanned `frames/` intact until session drop.
    pub fn delete_video_files(&self) -> Result<u64, AppError> {
        let media_dir = self.media_dir();
        let entries = match fs::read_dir(&media_dir) {
            Ok(rd) => rd,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(err) => {
                return Err(AppError::ErrOutputNotWritable(format!(
                    "Failed reading YouTube session media directory: {err}"
                )));
            }
        };

        let mut freed_bytes: u64 = 0;
        for entry_res in entries {
            let entry = entry_res.map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed inspecting YouTube media entry: {err}"
                ))
            })?;
            let path = entry.path();
            let is_caption = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("vtt") || ext.eq_ignore_ascii_case("srt")
                });
            if is_caption {
                continue;
            }
            freed_bytes = freed_bytes.saturating_add(remove_path_safe(&path)?);
        }

        Ok(freed_bytes)
    }

    /// Idempotently removes the entire session directory and returns total bytes freed.
    pub fn cleanup(&self) -> Result<u64, AppError> {
        if self.cleaned.swap(true, Ordering::AcqRel) {
            return Ok(0);
        }
        remove_dir_tree_safe(&self.root_dir)
    }
}

impl Drop for YtSessionTempDir {
    fn drop(&mut self) {
        if !self.cleaned.swap(true, Ordering::AcqRel)
            && let Err(err) = remove_dir_tree_safe(&self.root_dir)
        {
            log_backend(
                LogLevel::Warn,
                "services::sidecar_yt",
                Some("/thumbnail"),
                &format!(
                    "Failed to clean YouTube temp session '{}' on drop: {err}",
                    self.session_id
                ),
            );
        }
    }
}

/// Sweeps any stale `$APPCACHE/yt_sessions/*` folders left behind by a prior crash.
///
/// Never traverses symlinks/reparse points and leaves sibling cache folders untouched.
pub fn sweep_stale_yt_sessions(cache_root: &Path) -> Result<u64, AppError> {
    let sessions_root = cache_root.join(YT_SESSIONS_SUBDIR);
    let meta = match fs::symlink_metadata(&sessions_root) {
        Ok(m) => m,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(err) => {
            return Err(AppError::ErrOutputNotWritable(format!(
                "Failed to inspect YouTube sessions cache directory: {err}"
            )));
        }
    };

    if meta.file_type().is_symlink() || is_windows_reparse_point(&meta) {
        return Err(AppError::ErrValidation(
            "Refusing to sweep symlinked YouTube sessions directory".to_string(),
        ));
    }
    if !meta.is_dir() {
        return Ok(0);
    }

    let entries = fs::read_dir(&sessions_root).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to read YouTube sessions cache directory: {err}"
        ))
    })?;

    let mut freed_bytes: u64 = 0;
    for entry_res in entries {
        let entry = entry_res.map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed to enumerate stale YouTube session entry: {err}"
            ))
        })?;
        freed_bytes = freed_bytes.saturating_add(remove_path_safe(&entry.path())?);
    }

    Ok(freed_bytes)
}

fn reject_symlink_path(path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || is_windows_reparse_point(&meta) => {
            Err(AppError::ErrValidation(
                "Refusing to operate on symlink or reparse point in YouTube cache".to_string(),
            ))
        }
        Ok(_) | Err(_) => Ok(()),
    }
}

fn remove_path_safe(path: &Path) -> Result<u64, AppError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(err) => {
            return Err(AppError::ErrOutputNotWritable(format!(
                "Failed to inspect temp path: {err}"
            )));
        }
    };

    if meta.file_type().is_symlink() || is_windows_reparse_point(&meta) {
        let _ = fs::remove_file(path).or_else(|_| fs::remove_dir(path));
        return Ok(0);
    }

    if meta.is_dir() {
        return remove_dir_tree_safe(path);
    }

    let len = meta.len();
    match fs::remove_file(path) {
        Ok(()) => Ok(len),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(err) => Err(AppError::ErrOutputNotWritable(format!(
            "Failed to remove temp file: {err}"
        ))),
    }
}

fn remove_dir_tree_safe(dir: &Path) -> Result<u64, AppError> {
    let meta = match fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(err) => {
            return Err(AppError::ErrOutputNotWritable(format!(
                "Failed to inspect temp directory: {err}"
            )));
        }
    };

    if meta.file_type().is_symlink() || is_windows_reparse_point(&meta) {
        let _ = fs::remove_file(dir).or_else(|_| fs::remove_dir(dir));
        return Ok(0);
    }

    if !meta.is_dir() {
        return remove_path_safe(dir);
    }

    let mut freed_bytes: u64 = 0;
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(err) => {
            return Err(AppError::ErrOutputNotWritable(format!(
                "Failed to read temp directory: {err}"
            )));
        }
    };

    for entry_res in entries {
        let entry = entry_res.map_err(|err| {
            AppError::ErrOutputNotWritable(format!("Failed to read temp entry: {err}"))
        })?;
        freed_bytes = freed_bytes.saturating_add(remove_path_safe(&entry.path())?);
    }

    match fs::remove_dir(dir) {
        Ok(()) => Ok(freed_bytes),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(freed_bytes),
        Err(err) => Err(AppError::ErrOutputNotWritable(format!(
            "Failed to remove temp directory: {err}"
        ))),
    }
}

/// Release metadata for an official `yt-dlp` GitHub release asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YtdlpReleaseInfo {
    pub version: String,
    pub binary_url: String,
    pub checksums_url: String,
    pub expected_bytes: Option<u64>,
}

/// Injectable client for fetching and downloading official `yt-dlp` releases so tests run offline.
pub trait YtdlpReleaseClient: Send + Sync {
    fn fetch_latest_release<'a>(
        &'a self,
    ) -> Pin<Box<dyn Future<Output = Result<YtdlpReleaseInfo, AppError>> + Send + 'a>>;

    fn fetch_checksums_text<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, AppError>> + Send + 'a>>;

    fn download_binary_to_part<'a>(
        &'a self,
        url: &'a str,
        part_path: &'a Path,
    ) -> Pin<Box<dyn Future<Output = Result<u64, AppError>> + Send + 'a>>;
}

/// Returns `true` strictly for HTTPS URLs hosted on official GitHub release domains.
pub fn is_allowed_ytdlp_release_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }

    let Some(rest) = trimmed
        .get(..8)
        .filter(|prefix| prefix.eq_ignore_ascii_case("https://"))
        .map(|_| &trimmed[8..])
    else {
        return false;
    };
    if rest.contains('\\') {
        return false;
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return false;
    }

    let host = authority.to_ascii_lowercase();
    ALLOWED_YTDLP_RELEASE_HOSTS.contains(&host.as_str())
}

/// Extracts the validated 64-char lowercase SHA-256 hex digest for `asset_name` from a
/// `SHA2-256SUMS` text manifest.
pub fn parse_sha256sums_for_asset(raw: &str, asset_name: &str) -> Option<String> {
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let digest = parts.next()?;
        let file_token = parts.next()?.trim_start_matches('*');
        if file_token != asset_name {
            continue;
        }
        if digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(digest.to_ascii_lowercase());
        }
        return None;
    }
    None
}

/// Production `reqwest`-backed `yt-dlp` release client pinned to official GitHub release hosts.
pub struct ReqwestYtdlpReleaseClient {
    client: reqwest::Client,
}

impl ReqwestYtdlpReleaseClient {
    /// Builds a hardened HTTPS client validating every redirect hop against
    /// [`is_allowed_ytdlp_release_url`].
    pub fn new() -> Result<Self, AppError> {
        let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("Too many redirects while updating yt-dlp")
            } else if is_allowed_ytdlp_release_url(attempt.url().as_str()) {
                attempt.follow()
            } else {
                attempt.error("Redirect to untrusted yt-dlp update host blocked")
            }
        });

        let client = reqwest::Client::builder()
            .user_agent("MuseumImageGenerator/0.1")
            .timeout(Duration::from_secs(UPDATE_HTTP_TIMEOUT_SECS))
            .redirect(redirect_policy)
            .build()
            .map_err(|err| {
                AppError::ErrYtUnavailable(format!(
                    "Failed to initialize update HTTP client: {err}"
                ))
            })?;

        Ok(Self { client })
    }
}

impl YtdlpReleaseClient for ReqwestYtdlpReleaseClient {
    fn fetch_latest_release<'a>(
        &'a self,
    ) -> Pin<Box<dyn Future<Output = Result<YtdlpReleaseInfo, AppError>> + Send + 'a>> {
        let client = self.client.clone();
        Box::pin(async move {
            let response = client
                .get(YTDLP_LATEST_RELEASE_API_URL)
                .header(reqwest::header::ACCEPT, "application/vnd.github+json")
                .send()
                .await
                .map_err(|_| AppError::ErrNetworkOffline)?;

            if !response.status().is_success() {
                return Err(AppError::ErrYtUnavailable(format!(
                    "GitHub releases API returned HTTP {}",
                    response.status().as_u16()
                )));
            }

            let root: Value = response.json().await.map_err(|err| {
                AppError::ErrYtUnavailable(format!("Failed parsing yt-dlp release metadata: {err}"))
            })?;

            let version = root
                .get("tag_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| {
                    AppError::ErrYtUnavailable(
                        "Latest yt-dlp release is missing tag_name".to_string(),
                    )
                })?
                .to_string();

            let asset_name = SidecarKind::YtDlp.executable_name();
            let assets = root
                .get("assets")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    AppError::ErrYtUnavailable("Latest yt-dlp release has no assets".to_string())
                })?;

            let mut binary_url: Option<String> = None;
            let mut expected_bytes: Option<u64> = None;
            let mut checksums_url: Option<String> = None;

            for asset in assets {
                let Some(name) = asset.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let Some(url) = asset
                    .get("browser_download_url")
                    .and_then(Value::as_str)
                    .map(str::trim)
                else {
                    continue;
                };
                if name == asset_name {
                    binary_url = Some(url.to_string());
                    expected_bytes = asset.get("size").and_then(Value::as_u64);
                } else if name == "SHA2-256SUMS" {
                    checksums_url = Some(url.to_string());
                }
            }

            let binary_url = binary_url.ok_or_else(|| {
                AppError::ErrYtUnavailable(format!(
                    "Latest yt-dlp release is missing '{asset_name}' asset"
                ))
            })?;
            let checksums_url = checksums_url.ok_or_else(|| {
                AppError::ErrModelChecksum(
                    "Latest yt-dlp release is missing SHA2-256SUMS manifest".to_string(),
                )
            })?;

            if !is_allowed_ytdlp_release_url(&binary_url)
                || !is_allowed_ytdlp_release_url(&checksums_url)
            {
                return Err(AppError::ErrValidation(
                    "Refusing yt-dlp release asset from untrusted host".to_string(),
                ));
            }

            Ok(YtdlpReleaseInfo {
                version,
                binary_url,
                checksums_url,
                expected_bytes,
            })
        })
    }

    fn fetch_checksums_text<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, AppError>> + Send + 'a>> {
        let client = self.client.clone();
        let url_owned = url.to_string();
        Box::pin(async move {
            if !is_allowed_ytdlp_release_url(&url_owned) {
                return Err(AppError::ErrValidation(
                    "Refusing SHA2-256SUMS URL from untrusted host".to_string(),
                ));
            }

            let mut response = client
                .get(&url_owned)
                .send()
                .await
                .map_err(|_| AppError::ErrNetworkOffline)?;
            if !response.status().is_success() {
                return Err(AppError::ErrYtUnavailable(format!(
                    "Failed downloading yt-dlp SHA2-256SUMS (HTTP {})",
                    response.status().as_u16()
                )));
            }

            let mut buf = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| AppError::ErrNetworkOffline)?
            {
                if buf.len().saturating_add(chunk.len()) > MAX_YTDLP_CHECKSUMS_BYTES {
                    return Err(AppError::ErrValidation(
                        "SHA2-256SUMS exceeded maximum allowed size".to_string(),
                    ));
                }
                buf.extend_from_slice(&chunk);
            }

            String::from_utf8(buf).map_err(|_| {
                AppError::ErrModelChecksum("SHA2-256SUMS was not valid UTF-8".to_string())
            })
        })
    }

    fn download_binary_to_part<'a>(
        &'a self,
        url: &'a str,
        part_path: &'a Path,
    ) -> Pin<Box<dyn Future<Output = Result<u64, AppError>> + Send + 'a>> {
        let client = self.client.clone();
        let url_owned = url.to_string();
        let part_owned = part_path.to_path_buf();
        Box::pin(async move {
            if !is_allowed_ytdlp_release_url(&url_owned) {
                return Err(AppError::ErrValidation(
                    "Refusing yt-dlp binary URL from untrusted host".to_string(),
                ));
            }

            let mut response = client
                .get(&url_owned)
                .send()
                .await
                .map_err(|_| AppError::ErrNetworkOffline)?;
            if !response.status().is_success() {
                return Err(AppError::ErrYtUnavailable(format!(
                    "Failed downloading yt-dlp binary (HTTP {})",
                    response.status().as_u16()
                )));
            }

            if let Some(len) = response.content_length()
                && len > MAX_YTDLP_BINARY_BYTES
            {
                return Err(AppError::ErrValidation(
                    "yt-dlp binary exceeded maximum allowed size (100 MiB)".to_string(),
                ));
            }

            let mut file = fs::File::create(&part_owned).map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed creating temporary yt-dlp .part file: {err}"
                ))
            })?;

            let mut written: u64 = 0;
            while let Some(chunk) = response.chunk().await.map_err(|_| {
                let _ = fs::remove_file(&part_owned);
                AppError::ErrNetworkOffline
            })? {
                written = written.saturating_add(chunk.len() as u64);
                if written > MAX_YTDLP_BINARY_BYTES {
                    drop(file);
                    let _ = fs::remove_file(&part_owned);
                    return Err(AppError::ErrValidation(
                        "yt-dlp binary exceeded maximum allowed size (100 MiB)".to_string(),
                    ));
                }
                if let Err(err) = file.write_all(&chunk) {
                    drop(file);
                    let _ = fs::remove_file(&part_owned);
                    return Err(AppError::ErrOutputNotWritable(format!(
                        "Failed writing yt-dlp .part file: {err}"
                    )));
                }
            }

            file.flush().and_then(|()| file.sync_all()).map_err(|err| {
                let _ = fs::remove_file(&part_owned);
                AppError::ErrOutputNotWritable(format!("Failed syncing yt-dlp .part file: {err}"))
            })?;

            Ok(written)
        })
    }
}

/// Downloads the latest official `yt-dlp` release into `<app_data_dir>/bin/<exe>` with
/// mandatory SHA-256 verification against `SHA2-256SUMS`, atomic promotion, `--version`
/// smoke verification, and automatic rollback on failure (`FR-YT-08`).
pub async fn update_ytdlp_binary(
    app_data_dir: &Path,
    client: &dyn YtdlpReleaseClient,
    runner: &dyn YtSidecarRunner,
    disk_checker: &dyn DiskSpaceChecker,
) -> Result<String, AppError> {
    let release = client.fetch_latest_release().await?;
    let latest_version = release.version.trim();
    if latest_version.is_empty() {
        return Err(AppError::ErrYtUnavailable(
            "Latest yt-dlp release version string was empty".to_string(),
        ));
    }
    if !is_allowed_ytdlp_release_url(&release.binary_url)
        || !is_allowed_ytdlp_release_url(&release.checksums_url)
    {
        return Err(AppError::ErrValidation(
            "Refusing yt-dlp update from untrusted host".to_string(),
        ));
    }

    let version_args = vec!["--version".to_string()];
    if let Ok(current_out) = runner.run_ytdlp(&version_args).await
        && current_out.exit_code == 0
        && let Some(current_ver) = extract_first_non_empty_line(&current_out.stdout)
        && current_ver == latest_version
    {
        return Ok(current_ver);
    }

    let asset_name = SidecarKind::YtDlp.executable_name();
    let checksums_text = client.fetch_checksums_text(&release.checksums_url).await?;
    let expected_sha256 =
        parse_sha256sums_for_asset(&checksums_text, asset_name).ok_or_else(|| {
            AppError::ErrModelChecksum(format!(
                "SHA2-256SUMS did not contain a valid SHA-256 entry for {asset_name}"
            ))
        })?;

    let bin_dir = app_data_dir.join(SIDECAR_BIN_SUBDIR);
    reject_symlink_path(&bin_dir)?;
    fs::create_dir_all(&bin_dir).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed creating sidecar bin directory '{}': {err}",
            bin_dir.display()
        ))
    })?;

    let target_path = bin_dir.join(asset_name);
    let part_path = bin_dir.join(format!("{asset_name}.part"));
    let backup_path = bin_dir.join(format!("{asset_name}.bak"));
    reject_symlink_path(&target_path)?;
    reject_symlink_path(&part_path)?;
    reject_symlink_path(&backup_path)?;

    let required_bytes = release
        .expected_bytes
        .unwrap_or(DEFAULT_YTDLP_DISK_RESERVE_BYTES)
        .min(MAX_YTDLP_BINARY_BYTES);
    check_disk_space(disk_checker, &bin_dir, required_bytes)?;

    let _ = fs::remove_file(&part_path);
    client
        .download_binary_to_part(&release.binary_url, &part_path)
        .await?;

    let part_for_hash = part_path.clone();
    let actual_sha256 = tokio::task::spawn_blocking(move || compute_file_sha256(&part_for_hash))
        .await
        .map_err(|err| {
            let _ = fs::remove_file(&part_path);
            AppError::ErrModelChecksum(format!("SHA-256 task failed for {asset_name}: {err}"))
        })??;

    if !actual_sha256.eq_ignore_ascii_case(&expected_sha256) {
        let _ = fs::remove_file(&part_path);
        return Err(AppError::ErrModelChecksum(asset_name.to_string()));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&part_path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&part_path, perms);
        }
    }

    let _ = fs::remove_file(&backup_path);
    let had_previous = target_path.exists();
    if had_previous {
        fs::rename(&target_path, &backup_path).map_err(|err| {
            let _ = fs::remove_file(&part_path);
            AppError::ErrOutputNotWritable(format!(
                "Failed backing up previous yt-dlp binary: {err}"
            ))
        })?;
    }

    if let Err(err) = fs::rename(&part_path, &target_path) {
        let _ = fs::remove_file(&part_path);
        if had_previous {
            let _ = fs::rename(&backup_path, &target_path);
        }
        return Err(AppError::ErrOutputNotWritable(format!(
            "Failed promoting verified yt-dlp binary: {err}"
        )));
    }

    let verify_result = runner.run_ytdlp(&version_args).await;
    match verify_result {
        Ok(out)
            if out.exit_code == 0
                && let Some(verified_ver) = extract_first_non_empty_line(&out.stdout) =>
        {
            let _ = fs::remove_file(&backup_path);
            log_backend(
                LogLevel::Info,
                "services::sidecar_yt",
                Some("/settings"),
                &format!("Updated yt-dlp sidecar override to version {verified_ver}"),
            );
            Ok(verified_ver)
        }
        _ => {
            let _ = fs::remove_file(&target_path);
            if had_previous {
                let _ = fs::rename(&backup_path, &target_path);
            }
            Err(AppError::ErrYtUnavailable(
                "Updated yt-dlp binary failed --version verification and was rolled back"
                    .to_string(),
            ))
        }
    }
}

fn extract_first_non_empty_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(ToString::to_string)
}
