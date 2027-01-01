use crate::model::error::AppError;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// RAII guard tracking currently active subprocess inference sessions for a runtime.
pub struct ActiveSessionGuard {
    counter: Arc<AtomicUsize>,
}

impl ActiveSessionGuard {
    pub fn acquire(counter: Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::SeqCst);
        Self { counter }
    }
}

impl Drop for ActiveSessionGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Extracts the last non-empty stderr line capped to 240 chars for sanitized error messages.
pub fn sanitize_stderr_tail(stderr: &str, fallback: &str) -> String {
    stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(fallback)
        .chars()
        .take(240)
        .collect()
}

/// Parameters for executing a bounded, cancellable one-shot local subprocess.
#[derive(Debug, Clone)]
pub struct BoundedProcessSpec {
    pub label: &'static str,
    pub binary_path: PathBuf,
    pub working_dir: PathBuf,
    pub args: Vec<String>,
    pub timeout: Duration,
    pub max_stdout_bytes: usize,
    pub max_stderr_bytes: usize,
}

/// Captured exit status and bounded UTF-8 outputs from [`run_bounded_process`].
#[derive(Debug, Clone)]
pub struct BoundedProcessOutput {
    pub status_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Terminates a child process and its descendant tree immediately (`<= 1s` on Windows).
pub fn kill_process_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = Command::new("taskkill")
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

/// Reads from `reader` until EOF while capping retained bytes at `limit` to avoid pipe deadlocks.
pub fn read_bounded_stream<R: Read>(mut reader: R, limit: usize) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let remaining = limit.saturating_sub(buf.len());
                if remaining > 0 {
                    buf.extend_from_slice(&chunk[..n.min(remaining)]);
                }
            }
            Err(_) => break,
        }
    }
    buf
}

/// Spawns and waits on a local one-shot subprocess with cooperative cancellation, timeout,
/// `CREATE_NO_WINDOW` on Windows, and bounded stdout/stderr pipes.
pub fn run_bounded_process(
    spec: BoundedProcessSpec,
    cancel: CancellationToken,
) -> Result<BoundedProcessOutput, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }

    let mut command = Command::new(&spec.binary_path);
    command
        .current_dir(&spec.working_dir)
        .args(&spec.args)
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
        AppError::ErrValidation(format!(
            "Failed to launch local {} binary '{}': {err}",
            spec.label,
            spec.binary_path.display()
        ))
    })?;

    let child_pid = child.id();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let max_out = spec.max_stdout_bytes;
    let max_err = spec.max_stderr_bytes;

    let stdout_handle = thread::spawn(move || {
        stdout_pipe.map_or_else(Vec::new, |r| read_bounded_stream(r, max_out))
    });
    let stderr_handle = thread::spawn(move || {
        stderr_pipe.map_or_else(Vec::new, |r| read_bounded_stream(r, max_err))
    });

    let started = Instant::now();
    let status = loop {
        if cancel.is_cancelled() {
            kill_process_tree(child_pid);
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            return Err(AppError::ErrCancelled);
        }

        if started.elapsed() >= spec.timeout {
            kill_process_tree(child_pid);
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            return Err(AppError::ErrValidation(format!(
                "Local {} process timed out after {}s",
                spec.label,
                spec.timeout.as_secs()
            )));
        }

        match child.try_wait() {
            Ok(Some(exit_status)) => break exit_status,
            Ok(None) => thread::sleep(PROCESS_POLL_INTERVAL),
            Err(err) => {
                kill_process_tree(child_pid);
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(AppError::ErrValidation(format!(
                    "Failed waiting on local {} process: {err}",
                    spec.label
                )));
            }
        }
    };

    let stdout_bytes = stdout_handle.join().unwrap_or_default();
    let stderr_bytes = stderr_handle.join().unwrap_or_default();

    Ok(BoundedProcessOutput {
        status_code: status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
    })
}
