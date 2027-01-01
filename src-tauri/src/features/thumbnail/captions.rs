use crate::features::thumbnail::dto::{
    YtMetadata, YtTranscript, YtTranscriptCue, YtTranscriptSource,
};
use crate::model::error::AppError;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Upper bound on normalized plain-text transcript characters passed to downstream VLM context.
pub const MAX_TRANSCRIPT_CHARS: usize = 16_000;

const SPARSE_TRANSCRIPT_MIN_CHARS: usize = 120;
const SPARSE_DESCRIPTION_MIN_CHARS: usize = 160;

/// Returns `true` when both captions and video description are too sparse to give rich context,
/// signaling that optional `P1` `whisper.cpp` audio transcription should run if installed (`FR-YT-05`).
pub fn is_context_sparse(metadata: &YtMetadata, transcript: &YtTranscript) -> bool {
    let transcript_len = transcript.full_text.trim().chars().count();
    let description_len = metadata.description.trim().chars().count();
    transcript_len < SPARSE_TRANSCRIPT_MIN_CHARS && description_len < SPARSE_DESCRIPTION_MIN_CHARS
}

/// Normalizes plain-text `whisper.cpp` stdout into a bounded [`YtTranscript`] tagged with
/// [`YtTranscriptSource::Whisper`].
pub fn parse_whisper_stdout_to_transcript(raw: &str, language: Option<&str>) -> YtTranscript {
    let mut lines: Vec<String> = Vec::new();
    let mut total_chars = 0usize;
    for raw_line in raw.lines() {
        let cleaned = raw_line.split_whitespace().collect::<Vec<_>>().join(" ");
        if cleaned.is_empty() {
            continue;
        }
        let line_chars = cleaned.chars().count();
        if total_chars.saturating_add(line_chars) > MAX_TRANSCRIPT_CHARS {
            let remaining = MAX_TRANSCRIPT_CHARS.saturating_sub(total_chars);
            if remaining > 0 {
                lines.push(cleaned.chars().take(remaining).collect());
            }
            break;
        }
        total_chars += line_chars + 1;
        lines.push(cleaned);
    }

    if lines.is_empty() {
        return YtTranscript::empty();
    }

    let full_text = lines.join(" ");
    let cues = lines
        .into_iter()
        .enumerate()
        .map(|(idx, text)| YtTranscriptCue {
            start_sec: (idx as f64) * 5.0,
            end_sec: ((idx + 1) as f64) * 5.0,
            text,
        })
        .collect();

    YtTranscript {
        language: language
            .map(|l| l.trim().to_ascii_lowercase())
            .filter(|l| !l.is_empty()),
        source: YtTranscriptSource::Whisper,
        cues,
        full_text,
    }
}

/// Maximum subtitle file size read into memory (`4 MiB`) to guard against malformed huge files.
const MAX_SUBTITLE_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Parses WebVTT (`.vtt`) captions into clean, tag-stripped, rolling-deduplicated cues.
pub fn parse_vtt_cues(raw: &str) -> Vec<YtTranscriptCue> {
    parse_subtitle_blocks(raw, true)
}

/// Parses SubRip (`.srt`) captions into clean, tag-stripped, deduplicated cues.
pub fn parse_srt_cues(raw: &str) -> Vec<YtTranscriptCue> {
    parse_subtitle_blocks(raw, false)
}

/// Scans `media_dir` for downloaded `.vtt`/`.srt` files, picks the best match for
/// `preferred_languages`, and returns a bounded [`YtTranscript`] (or `None` source if absent).
pub fn extract_best_transcript_from_dir(
    media_dir: &Path,
    preferred_languages: &[String],
) -> Result<YtTranscript, AppError> {
    let entries = match fs::read_dir(media_dir) {
        Ok(rd) => rd,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(YtTranscript::empty()),
        Err(err) => {
            return Err(AppError::ErrOutputNotWritable(format!(
                "Failed reading YouTube media directory for captions: {err}"
            )));
        }
    };

    let mut candidates: Vec<(PathBuf, bool, Option<String>)> = Vec::new();
    for entry_res in entries {
        let entry = entry_res.map_err(|err| {
            AppError::ErrOutputNotWritable(format!("Failed inspecting caption entry: {err}"))
        })?;
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_SUBTITLE_FILE_BYTES
        {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let is_vtt = if ext.eq_ignore_ascii_case("vtt") {
            true
        } else if ext.eq_ignore_ascii_case("srt") {
            false
        } else {
            continue;
        };
        let lang = extract_language_from_filename(&path);
        candidates.push((path, is_vtt, lang));
    }

    if candidates.is_empty() {
        return Ok(YtTranscript::empty());
    }

    candidates.sort_by(|a, b| {
        let rank_a = language_rank(a.2.as_deref(), preferred_languages);
        let rank_b = language_rank(b.2.as_deref(), preferred_languages);
        rank_a
            .cmp(&rank_b)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.0.cmp(&b.0))
    });

    for (path, is_vtt, lang) in candidates {
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let cues = if is_vtt {
            parse_vtt_cues(&raw)
        } else {
            parse_srt_cues(&raw)
        };
        if cues.is_empty() {
            continue;
        }
        let full_text = build_bounded_transcript_text(&cues, MAX_TRANSCRIPT_CHARS);
        return Ok(YtTranscript {
            language: lang,
            source: YtTranscriptSource::Captions,
            cues,
            full_text,
        });
    }

    Ok(YtTranscript::empty())
}

fn parse_subtitle_blocks(raw: &str, is_vtt: bool) -> Vec<YtTranscriptCue> {
    let normalized = raw
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut cues: Vec<YtTranscriptCue> = Vec::new();
    let mut last_emitted_line = String::new();

    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }

        let first = lines[0];
        if is_vtt
            && (first.starts_with("WEBVTT")
                || first.starts_with("NOTE")
                || first.starts_with("STYLE")
                || first.starts_with("REGION"))
        {
            continue;
        }

        let Some(ts_idx) = lines.iter().position(|line| line.contains("-->")) else {
            continue;
        };
        let Some((start_sec, end_sec)) = parse_timestamp_range(lines[ts_idx]) else {
            continue;
        };

        let mut novel_lines: Vec<String> = Vec::new();
        for &raw_line in &lines[ts_idx + 1..] {
            let cleaned = clean_caption_line(raw_line);
            if cleaned.is_empty() {
                continue;
            }
            if cleaned.eq_ignore_ascii_case(&last_emitted_line) {
                continue;
            }
            if novel_lines
                .last()
                .is_some_and(|prev| prev.eq_ignore_ascii_case(&cleaned))
            {
                continue;
            }
            last_emitted_line = cleaned.clone();
            novel_lines.push(cleaned);
        }

        if novel_lines.is_empty() {
            continue;
        }

        let text = novel_lines.join(" ");
        if cues
            .last()
            .is_some_and(|prev| prev.text.eq_ignore_ascii_case(&text))
        {
            continue;
        }

        cues.push(YtTranscriptCue {
            start_sec,
            end_sec: end_sec.max(start_sec),
            text,
        });
    }

    cues
}

fn parse_timestamp_range(line: &str) -> Option<(f64, f64)> {
    let (left, right) = line.split_once("-->")?;
    let start_token = left.split_whitespace().last()?;
    let end_token = right.split_whitespace().next()?;
    let start = parse_timestamp_secs(start_token)?;
    let end = parse_timestamp_secs(end_token)?;
    Some((start, end))
}

fn parse_timestamp_secs(token: &str) -> Option<f64> {
    let normalized = token.trim().replace(',', ".");
    let parts: Vec<&str> = normalized.split(':').collect();
    let total = match parts.as_slice() {
        [mm, ss] => {
            let m: f64 = mm.parse().ok()?;
            let s: f64 = ss.parse().ok()?;
            m * 60.0 + s
        }
        [hh, mm, ss] => {
            let h: f64 = hh.parse().ok()?;
            let m: f64 = mm.parse().ok()?;
            let s: f64 = ss.parse().ok()?;
            h * 3600.0 + m * 60.0 + s
        }
        _ => return None,
    };

    if total.is_finite() && total >= 0.0 {
        Some(total)
    } else {
        None
    }
}

fn clean_caption_line(raw: &str) -> String {
    let mut no_tags = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => no_tags.push(ch),
            _ => {}
        }
    }

    let decoded = no_tags
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");

    decoded.split_whitespace().collect::<Vec<&str>>().join(" ")
}

fn extract_language_from_filename(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let (_, lang) = stem.rsplit_once('.')?;
    let trimmed = lang.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn language_rank(candidate: Option<&str>, preferred: &[String]) -> (usize, usize) {
    let Some(lang) = candidate else {
        return (preferred.len() + 1, 2);
    };
    let lower = lang.to_ascii_lowercase();
    for (idx, pref) in preferred.iter().enumerate() {
        let pref_lower = pref.to_ascii_lowercase();
        if lower == pref_lower {
            return (idx, 0);
        }
        if lower.starts_with(&format!("{pref_lower}-"))
            || lower.starts_with(&format!("{pref_lower}_"))
        {
            return (idx, 1);
        }
    }
    (preferred.len(), 2)
}

fn build_bounded_transcript_text(cues: &[YtTranscriptCue], max_chars: usize) -> String {
    let mut out = String::new();
    let mut char_count = 0usize;

    for cue in cues {
        let piece = cue.text.trim();
        if piece.is_empty() {
            continue;
        }
        let sep_len = usize::from(!out.is_empty());
        if char_count + sep_len >= max_chars {
            break;
        }
        if sep_len == 1 {
            out.push(' ');
            char_count += 1;
        }
        for ch in piece.chars() {
            if char_count >= max_chars {
                break;
            }
            out.push(ch);
            char_count += 1;
        }
    }

    out
}
