use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Subdirectory under `app_local_data_dir` where log files are stored.
pub const LOGS_SUBDIR: &str = "logs";

/// Primary unified log filename.
pub const LOG_FILENAME: &str = "app.log";

/// Single rotated backup log filename.
pub const LOG_BACKUP_FILENAME: &str = "app.log.1";

/// Maximum file size in bytes before rotating `app.log` -> `app.log.1` (2 MB).
pub const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

/// Maximum number of lines before rotating `app.log` -> `app.log.1`.
pub const MAX_LOG_LINES: usize = 5_000;

/// Maximum sanitized message length in Unicode scalar characters.
pub const MAX_MESSAGE_CHARS: usize = 2_048;

/// Maximum sanitized length for inline metadata fields (`source`, `route`).
pub const MAX_FIELD_CHARS: usize = 128;

/// Default maximum number of lines returned by `read_log_tail`.
pub const MAX_TAIL_LINES: usize = 500;

/// Default maximum number of bytes returned by `read_log_tail` (100 KB).
pub const MAX_TAIL_BYTES: usize = 100 * 1024;

const REDACTED: &str = "[REDACTED]";

/// Sensitive key prefixes redacted case-insensitively when followed by `=` or `:`.
const SENSITIVE_KEYS: &[&str] = &[
    "authorization",
    "api_key",
    "apikey",
    "password",
    "secret",
    "token",
    "cookie",
];

static LOG_FILE_PATH: OnceLock<PathBuf> = OnceLock::new();
static LOG_WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Origin tag identifying whether a log entry came from Rust backend or Svelte frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogOrigin {
    Be,
    Fe,
}

impl LogOrigin {
    pub fn as_tag(self) -> &'static str {
        match self {
            Self::Be => "BE",
            Self::Fe => "FE",
        }
    }
}

/// Normalized severity level written to `app.log`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
}

impl LogLevel {
    pub fn as_tag(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
        }
    }
}

/// Normalizes an arbitrary severity string to `ERROR`, `WARN`, or `INFO`.
pub fn normalize_level(raw: &str) -> LogLevel {
    match raw.trim().to_ascii_lowercase().as_str() {
        "warn" | "warning" => LogLevel::Warn,
        "info" => LogLevel::Info,
        _ => LogLevel::Error,
    }
}

/// Initializes the global log file path at `<app_local_data_dir>/logs/app.log`.
///
/// Safe to call once during Tauri `.setup()`. Subsequent calls return the already
/// initialized path without panicking.
pub fn init_logger(app_local_data_dir: PathBuf) -> PathBuf {
    let candidate = app_local_data_dir.join(LOGS_SUBDIR).join(LOG_FILENAME);
    if let Some(parent) = candidate.parent() {
        let _ = fs::create_dir_all(parent);
    }
    LOG_FILE_PATH.get_or_init(|| candidate).clone()
}

/// Returns the globally initialized log file path, if `init_logger` has been called.
pub fn global_log_path() -> Option<PathBuf> {
    LOG_FILE_PATH.get().cloned()
}

/// Formats a UTC Unix timestamp (`unix_secs`, `millis`) as ISO-8601 `YYYY-MM-DDTHH:MM:SS.mmmZ`
/// using pure-Rust integer arithmetic (Howard Hinnant's civil-from-days algorithm).
pub fn format_utc_timestamp(unix_secs: u64, millis: u32) -> String {
    let clamped_millis = millis.min(999);
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{clamped_millis:03}Z")
}

fn current_utc_timestamp() -> String {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format_utc_timestamp(duration.as_secs(), duration.subsec_millis())
}

/// Sanitizes a log message:
/// 1. Replaces `\r` and `\n` with spaces to prevent multi-line log injection.
/// 2. Redacts sensitive values case-insensitively (`bearer <token>`, `sk-...`,
///    `api_key=...`, `apikey=...`, `password=...`, `secret=...`, `token=...`,
///    `cookie=...`, `authorization=...`) with `[REDACTED]`.
/// 3. Truncates to `MAX_MESSAGE_CHARS` (`2048`) characters along UTF-8 boundaries.
pub fn sanitize_message(input: &str) -> String {
    let single_line: String = input
        .chars()
        .map(|ch| if ch == '\r' || ch == '\n' { ' ' } else { ch })
        .collect();

    let redacted = redact_secrets(&single_line);

    if redacted.chars().count() > MAX_MESSAGE_CHARS {
        redacted.chars().take(MAX_MESSAGE_CHARS).collect()
    } else {
        redacted
    }
}

fn sanitize_inline_field(input: &str, fallback: &str) -> String {
    let cleaned = sanitize_message(input);
    let compact: String = cleaned
        .trim()
        .chars()
        .map(|ch| if ch.is_whitespace() { '_' } else { ch })
        .take(MAX_FIELD_CHARS)
        .collect();

    if compact.is_empty() {
        fallback.to_string()
    } else {
        compact
    }
}

fn redact_secrets(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let prev_is_word = i > 0 && is_ascii_word_byte(bytes[i - 1]);

        // 1. Key-value secrets: `authorization:`, `api_key=`, `apikey=`, `password=`,
        //    `secret=`, `token=`, `cookie=` (case-insensitive).
        if !prev_is_word {
            if let Some((key_len, next_idx)) = match_sensitive_kv(input, i) {
                let sep_end = find_separator_end(bytes, i + key_len);
                out.push_str(&input[i..sep_end]);
                out.push_str(REDACTED);
                i = next_idx;
                continue;
            }

            // 2. Standalone `bearer <token>` (case-insensitive).
            if let Some(next_idx) = match_bearer_token(input, i) {
                out.push_str(REDACTED);
                i = next_idx;
                continue;
            }

            // 3. OpenAI/API-style `sk-<token>` (case-insensitive).
            if let Some(next_idx) = match_sk_token(input, i) {
                out.push_str(REDACTED);
                i = next_idx;
                continue;
            }
        }

        // Advance safely by one full UTF-8 character.
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    out
}

fn is_ascii_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_value_delimiter(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'&' | b';' | b',' | b')' | b']' | b'}' | b'"' | b'\'' | b'<' | b'>'
        )
}

fn starts_with_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    haystack
        .as_bytes()
        .get(..needle.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(needle.as_bytes()))
}

fn find_separator_end(bytes: &[u8], after_key: usize) -> usize {
    let mut j = after_key;
    while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
        j += 1;
    }
    if j < bytes.len() && (bytes[j] == b'=' || bytes[j] == b':') {
        j += 1;
    }
    while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
        j += 1;
    }
    j
}

fn consume_value(input: &str, start: usize, allow_bearer_prefix: bool) -> usize {
    let bytes = input.as_bytes();
    let mut j = start;

    if j >= bytes.len() {
        return j;
    }

    // Handle quoted values (`"..."` or `'...'`).
    if bytes[j] == b'"' || bytes[j] == b'\'' {
        let quote = bytes[j];
        j += 1;
        while j < bytes.len() {
            if bytes[j] == b'\\' && j + 1 < bytes.len() {
                j += 2;
                continue;
            }
            if bytes[j] == quote {
                j += 1;
                break;
            }
            j += 1;
        }
        return j;
    }

    // Handle `Authorization: Bearer <token>` so the token after `Bearer ` is also redacted.
    if allow_bearer_prefix && starts_with_ascii_ignore_case(&input[j..], "bearer") {
        let after_bearer = j + "bearer".len();
        if after_bearer < bytes.len()
            && (bytes[after_bearer] == b' ' || bytes[after_bearer] == b'\t')
        {
            j = after_bearer;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
        }
    }

    while j < bytes.len() && !is_value_delimiter(bytes[j]) {
        j += 1;
    }

    j
}

fn match_sensitive_kv(input: &str, start: usize) -> Option<(usize, usize)> {
    let rest = &input[start..];
    let bytes = input.as_bytes();

    for &key in SENSITIVE_KEYS {
        if !starts_with_ascii_ignore_case(rest, key) {
            continue;
        }

        let after_key = start + key.len();
        let mut j = after_key;
        while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
            j += 1;
        }

        if j < bytes.len() && (bytes[j] == b'=' || bytes[j] == b':') {
            j += 1;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            let is_auth = key == "authorization";
            let value_end = consume_value(input, j, is_auth);
            return Some((key.len(), value_end));
        }
    }

    None
}

fn match_bearer_token(input: &str, start: usize) -> Option<usize> {
    let rest = &input[start..];
    if !starts_with_ascii_ignore_case(rest, "bearer") {
        return None;
    }

    let bytes = input.as_bytes();
    let mut j = start + "bearer".len();
    let ws_start = j;
    while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
        j += 1;
    }

    if j == ws_start || j >= bytes.len() || is_value_delimiter(bytes[j]) {
        return None;
    }

    while j < bytes.len() && !is_value_delimiter(bytes[j]) {
        j += 1;
    }

    Some(j)
}

fn match_sk_token(input: &str, start: usize) -> Option<usize> {
    let rest = &input[start..];
    if !starts_with_ascii_ignore_case(rest, "sk-") {
        return None;
    }

    let bytes = input.as_bytes();
    let mut j = start + 3;
    let token_start = j;
    while j < bytes.len()
        && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'-' || bytes[j] == b'_')
    {
        j += 1;
    }

    if j > token_start { Some(j) } else { None }
}

/// Formats a single sanitized log line matching the unified `app.log` schema.
pub fn format_log_line(
    origin: LogOrigin,
    level: LogLevel,
    source: &str,
    route: &str,
    message: &str,
) -> String {
    let ts = current_utc_timestamp();
    let clean_source = sanitize_inline_field(source, "unknown");
    let clean_route = sanitize_inline_field(route, "-");
    let clean_msg = sanitize_message(message);
    format!(
        "{ts} [{}] [{}] [{clean_source}] route={clean_route} msg={clean_msg}",
        origin.as_tag(),
        level.as_tag(),
    )
}

fn backup_path_for(log_path: &Path) -> PathBuf {
    match log_path.parent() {
        Some(parent) => parent.join(LOG_BACKUP_FILENAME),
        None => PathBuf::from(LOG_BACKUP_FILENAME),
    }
}

fn count_lines_in_file(path: &Path) -> std::io::Result<usize> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut buf = Vec::new();
    let mut lines = 0usize;

    loop {
        buf.clear();
        let read = reader.read_until(b'\n', &mut buf)?;
        if read == 0 {
            break;
        }
        lines += 1;
    }

    Ok(lines)
}

fn rotate_if_needed(log_path: &Path, max_bytes: u64, max_lines: usize) -> std::io::Result<()> {
    let metadata = match fs::metadata(log_path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };

    let exceeds_size = metadata.len() >= max_bytes;
    let exceeds_lines = !exceeds_size && count_lines_in_file(log_path)? >= max_lines;

    if exceeds_size || exceeds_lines {
        let backup = backup_path_for(log_path);
        match fs::remove_file(&backup) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
        fs::rename(log_path, backup)?;
    }

    Ok(())
}

/// Rotation thresholds for `app.log` -> `app.log.1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogRotationLimits {
    pub max_bytes: u64,
    pub max_lines: usize,
}

impl Default for LogRotationLimits {
    fn default() -> Self {
        Self {
            max_bytes: MAX_LOG_BYTES,
            max_lines: MAX_LOG_LINES,
        }
    }
}

/// Appends a sanitized log entry to `log_path` using custom rotation thresholds.
pub fn append_log_entry_to_path_with_limits(
    log_path: &Path,
    origin: LogOrigin,
    level: LogLevel,
    source: &str,
    route: &str,
    message: &str,
    limits: LogRotationLimits,
) -> std::io::Result<()> {
    let line = format_log_line(origin, level, source, route, message);
    let _guard = LOG_WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    if let Some(parent) = log_path.parent() {
        fs::create_dir_all(parent)?;
    }

    rotate_if_needed(log_path, limits.max_bytes, limits.max_lines)?;

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    writeln!(file, "{line}")?;
    Ok(())
}

/// Appends a sanitized log entry to `log_path` with default rotation limits
/// (`2 MB` / `5,000` lines).
pub fn append_log_entry_to_path(
    log_path: &Path,
    origin: LogOrigin,
    level: LogLevel,
    source: &str,
    route: &str,
    message: &str,
) -> std::io::Result<()> {
    append_log_entry_to_path_with_limits(
        log_path,
        origin,
        level,
        source,
        route,
        message,
        LogRotationLimits::default(),
    )
}

/// Appends a sanitized `[BE]` entry to the globally initialized `app.log`.
///
/// Silently no-ops if the logger has not been initialized yet or if disk I/O fails.
pub fn log_backend(level: LogLevel, source: &str, route: Option<&str>, message: &str) {
    if let Some(path) = LOG_FILE_PATH.get() {
        let _ = append_log_entry_to_path(
            path,
            LogOrigin::Be,
            level,
            source,
            route.unwrap_or("-"),
            message,
        );
    }
}

/// Appends a sanitized `[FE]` entry to the globally initialized `app.log`.
///
/// Silently no-ops if the logger has not been initialized yet.
pub fn log_frontend(level: &str, source: &str, route: &str, message: &str) -> std::io::Result<()> {
    let normalized = normalize_level(level);
    if let Some(path) = LOG_FILE_PATH.get() {
        append_log_entry_to_path(path, LogOrigin::Fe, normalized, source, route, message)?;
    }
    Ok(())
}

/// Reads up to the latest `max_lines` lines and `max_bytes` bytes from `log_path`.
///
/// Returns an empty string if the file does not exist or cannot be read.
pub fn read_log_tail_from_path(log_path: &Path, max_lines: usize, max_bytes: usize) -> String {
    if max_lines == 0 || max_bytes == 0 {
        return String::new();
    }

    let _guard = LOG_WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let mut file = match File::open(log_path) {
        Ok(file) => file,
        Err(_) => return String::new(),
    };

    let file_len = match file.metadata() {
        Ok(meta) => meta.len(),
        Err(_) => return String::new(),
    };

    if file_len == 0 {
        return String::new();
    }

    let start_offset = file_len.saturating_sub(max_bytes as u64);
    if file.seek(SeekFrom::Start(start_offset)).is_err() {
        return String::new();
    }

    let mut raw = Vec::new();
    if file.read_to_end(&mut raw).is_err() {
        return String::new();
    }

    let text = String::from_utf8_lossy(&raw);
    let sliced = if start_offset > 0 {
        match text.find('\n') {
            Some(pos) => &text[pos + 1..],
            None => text.as_ref(),
        }
    } else {
        text.as_ref()
    };

    let mut lines: Vec<&str> = sliced.lines().collect();
    if lines.len() > max_lines {
        let drop_count = lines.len() - max_lines;
        lines.drain(..drop_count);
    }

    let mut joined = lines.join("\n");
    while joined.len() > max_bytes && lines.len() > 1 {
        lines.remove(0);
        joined = lines.join("\n");
    }

    if joined.len() > max_bytes {
        // Fallback if a single line itself exceeds `max_bytes`: keep a valid UTF-8 suffix.
        let mut start = joined.len().saturating_sub(max_bytes);
        while start < joined.len() && !joined.is_char_boundary(start) {
            start += 1;
        }
        return joined[start..].to_string();
    }

    joined
}

/// Reads up to the latest 500 lines / 100 KB from the globally initialized `app.log`.
pub fn read_log_tail() -> String {
    match LOG_FILE_PATH.get() {
        Some(path) => read_log_tail_from_path(path, MAX_TAIL_LINES, MAX_TAIL_BYTES),
        None => String::new(),
    }
}
