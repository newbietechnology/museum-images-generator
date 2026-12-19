/// Maximum allowed byte length for a user-configured filename suffix or pattern.
pub const MAX_FILENAME_SUFFIX_LEN: usize = 64;

/// Placeholder token supported inside suffix patterns (e.g. `{name}_nobg`).
pub const NAME_PLACEHOLDER: &str = "{name}";

/// Returns `true` when `ch` is forbidden in Windows/cross-platform filenames or path segments.
pub fn is_invalid_filename_char(ch: char) -> bool {
    ch.is_control() || matches!(ch, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
}

/// Returns `true` when `suffix` satisfies length and safe filename character constraints.
pub fn is_valid_filename_suffix(suffix: &str) -> bool {
    suffix.len() <= MAX_FILENAME_SUFFIX_LEN && !suffix.chars().any(is_invalid_filename_char)
}

/// Formats an output filename stem from `source_stem` and `suffix_pattern`.
///
/// Supports both template patterns containing `{name}` (e.g. `{name}_nobg`)
/// and plain suffixes appended after the stem (e.g. `_compressed`).
pub fn format_output_stem(source_stem: &str, suffix_pattern: &str) -> String {
    if suffix_pattern.contains(NAME_PLACEHOLDER) {
        suffix_pattern.replace(NAME_PLACEHOLDER, source_stem)
    } else {
        format!("{source_stem}{suffix_pattern}")
    }
}

/// Normalizes a file extension (strips whitespace and leading dots, lowercases)
/// and returns `None` if the result is empty or contains unsafe characters.
pub fn normalize_extension(ext: &str) -> Option<String> {
    let trimmed = ext.trim().trim_start_matches('.');
    if trimmed.is_empty() || trimmed.contains('.') || trimmed.chars().any(is_invalid_filename_char)
    {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

/// Builds a filename from `stem` and an optional normalized `extension`.
pub fn format_filename(stem: &str, extension: Option<&str>) -> String {
    match extension {
        Some(ext) if !ext.is_empty() => format!("{stem}.{ext}"),
        _ => stem.to_string(),
    }
}

/// Builds a collision-avoiding filename using the `Auto-rename (1)` pattern:
/// `<stem> (<index>).<ext>` (or `<stem> (<index>)` when no extension is present).
pub fn format_numbered_filename(stem: &str, index: u32, extension: Option<&str>) -> String {
    match extension {
        Some(ext) if !ext.is_empty() => format!("{stem} ({index}).{ext}"),
        _ => format!("{stem} ({index})"),
    }
}
