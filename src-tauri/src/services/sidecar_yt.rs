use crate::model::error::AppError;
use crate::services::logger::{LogLevel, log_backend};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_shell::ShellExt;
use tauri_plugin_shell::process::CommandEvent;

/// Writable subdirectory under `$APPDATA` holding user-updated sidecars (e.g. via `update_ytdlp`).
pub const SIDECAR_BIN_SUBDIR: &str = "bin";

/// Default upper bound for `yt-dlp` metadata extraction before aborting the child process.
pub const METADATA_TIMEOUT_SECS: u64 = 30;

/// Maximum captured stdout/stderr bytes from a single `yt-dlp` metadata invocation (`8 MiB`).
const MAX_SIDECAR_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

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
}

/// Production sidecar runner preferring `$APPDATA/bin/<exe>` overrides and falling back
/// to the bundled `tauri-plugin-shell` sidecar binary.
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
                let _ = child.kill();
                Err(err)
            }
            Err(_) => {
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
