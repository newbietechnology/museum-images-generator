use crate::model::catalog::{ModelManifest, ModelManifestEntry, ModelManifestSource};
use crate::model::error::AppError;
use crate::services::file_ops::write_bytes_atomically;
use crate::services::logger::{LogLevel, log_backend};
use reqwest::StatusCode;
use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Embedded fallback model catalog compiled into the binary (`Tier 1`).
pub const EMBEDDED_MANIFEST_JSON: &str = include_str!("../../../resources/model_manifest.json");

/// Cached manifest filename stored under `$APPDATA/models/` (`Tier 2`).
pub const MANIFEST_CACHE_FILENAME: &str = "manifest_cache.json";

/// Public unauthenticated raw GitHub URL for the curated model catalog (`Tier 3`).
pub const PUBLIC_MANIFEST_URL: &str = "https://raw.githubusercontent.com/newbietechnology/museum-images-generator/main/src-tauri/resources/model_manifest.json";

/// Maximum accepted remote manifest response body size (`2 MiB`).
pub const MAX_REMOTE_MANIFEST_BYTES: usize = 2 * 1024 * 1024;

/// HTTP timeout applied to remote manifest fetches.
pub const REMOTE_MANIFEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Strict commercial-safe OSI-permissive license allowlist (`catalog-and-licensing.md`).
pub const ALLOWED_LICENSES: &[&str] = &["MIT", "Apache-2.0", "BSD-3-Clause"];

/// Explicitly banned non-commercial model identifiers/substrings (case-insensitive).
const BANNED_SUBSTRINGS: &[&str] = &[
    "rmbg-1.4",
    "rmbg-2.0",
    "rmbg_1.4",
    "rmbg_2.0",
    "rmbg 1.4",
    "rmbg 2.0",
    "briaai/rmbg",
];

/// Active manifest paired with the tier from which it was loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedManifest {
    pub manifest: ModelManifest,
    pub source: ModelManifestSource,
}

/// Outcome of a public remote manifest sync attempt (`Tier 3`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteManifestSyncResult {
    pub resolved: ResolvedManifest,
    pub updated: bool,
}

/// Parses and validates a JSON manifest string against schema, SHA-256, and licensing rules.
pub fn parse_and_validate_manifest(raw: &str) -> Result<ModelManifest, AppError> {
    let manifest: ModelManifest = serde_json::from_str(raw)
        .map_err(|err| AppError::ErrValidation(format!("Invalid model manifest JSON: {err}")))?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

/// Loads and validates the compiled-in embedded fallback manifest (`Tier 1`).
pub fn load_embedded_manifest() -> Result<ModelManifest, AppError> {
    parse_and_validate_manifest(EMBEDDED_MANIFEST_JSON)
}

/// Resolves the effective manifest using the 3-tier strategy's offline tiers:
/// 1. Embedded fallback (`src-tauri/resources/model_manifest.json`)
/// 2. Local cache (`<cache_dir>/manifest_cache.json`) when valid and carrying a strictly newer
///    `manifest_version` than the embedded fallback.
pub fn load_effective_manifest(cache_dir: &Path) -> Result<ResolvedManifest, AppError> {
    let embedded = load_embedded_manifest()?;
    let cache_path = cache_dir.join(MANIFEST_CACHE_FILENAME);

    match fs::read_to_string(&cache_path) {
        Ok(raw) => match parse_and_validate_manifest(&raw) {
            Ok(cached) if cached.manifest_version > embedded.manifest_version => {
                Ok(ResolvedManifest {
                    manifest: cached,
                    source: ModelManifestSource::Cache,
                })
            }
            Ok(_) => Ok(ResolvedManifest {
                manifest: embedded,
                source: ModelManifestSource::Embedded,
            }),
            Err(err) => {
                log_backend(
                    LogLevel::Warn,
                    "services::model_manager::manifest",
                    None,
                    &format!(
                        "Ignoring invalid cached model manifest '{}': {err}",
                        cache_path.display()
                    ),
                );
                Ok(ResolvedManifest {
                    manifest: embedded,
                    source: ModelManifestSource::Embedded,
                })
            }
        },
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(ResolvedManifest {
            manifest: embedded,
            source: ModelManifestSource::Embedded,
        }),
        Err(err) => {
            log_backend(
                LogLevel::Warn,
                "services::model_manager::manifest",
                None,
                &format!(
                    "Failed to read cached model manifest '{}': {err}",
                    cache_path.display()
                ),
            );
            Ok(ResolvedManifest {
                manifest: embedded,
                source: ModelManifestSource::Embedded,
            })
        }
    }
}

/// Validates and atomically persists `manifest` to `<cache_dir>/manifest_cache.json`.
///
/// Used as the storage seam for remote public manifest sync (`M2-BE-05`).
pub fn write_manifest_cache(
    cache_dir: &Path,
    manifest: &ModelManifest,
) -> Result<PathBuf, AppError> {
    validate_manifest(manifest)?;
    let target = cache_dir.join(MANIFEST_CACHE_FILENAME);
    let mut bytes = serde_json::to_vec_pretty(manifest).map_err(|err| {
        AppError::ErrValidation(format!("Failed to serialize model manifest: {err}"))
    })?;
    bytes.push(b'\n');
    write_bytes_atomically(&target, &bytes)?;
    Ok(target)
}

/// Fetches and validates a public model manifest from `url` without authentication.
///
/// Enforces allowed URL schemes (`https://` or loopback `http://` for offline tests),
/// bounded timeout (`REMOTE_MANIFEST_TIMEOUT`) and body size (`MAX_REMOTE_MANIFEST_BYTES`),
/// JSON schema validity, OSI-permissive licensing, banned model exclusion, and 64-char hex SHA-256.
pub async fn fetch_remote_manifest(
    client: &reqwest::Client,
    url: &str,
) -> Result<ModelManifest, AppError> {
    let trimmed = url.trim();
    if !is_allowed_download_url(trimmed) {
        return Err(AppError::ErrValidation(
            "Remote model manifest URL must use https:// (or loopback http:// for tests)"
                .to_string(),
        ));
    }

    let mut response = client
        .get(trimmed)
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(REMOTE_MANIFEST_TIMEOUT)
        .send()
        .await
        .map_err(|_| AppError::ErrNetworkOffline)?;

    if response.status() != StatusCode::OK {
        return Err(AppError::ErrNetworkOffline);
    }

    if let Some(content_len) = response.content_length()
        && content_len > MAX_REMOTE_MANIFEST_BYTES as u64
    {
        return Err(AppError::ErrValidation(format!(
            "Remote model manifest exceeds maximum allowed size of {MAX_REMOTE_MANIFEST_BYTES} bytes"
        )));
    }

    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| AppError::ErrNetworkOffline)?
    {
        if body.len().saturating_add(chunk.len()) > MAX_REMOTE_MANIFEST_BYTES {
            return Err(AppError::ErrValidation(format!(
                "Remote model manifest exceeds maximum allowed size of {MAX_REMOTE_MANIFEST_BYTES} bytes"
            )));
        }
        body.extend_from_slice(&chunk);
    }

    let raw = String::from_utf8(body).map_err(|_| {
        AppError::ErrValidation("Remote model manifest response is not valid UTF-8".to_string())
    })?;

    parse_and_validate_manifest(&raw)
}

/// Synchronizes the local manifest cache (`<cache_dir>/manifest_cache.json`) against the
/// public remote manifest at `url` (`Tier 3`).
///
/// Promotes and atomically persists the remote manifest **only** when it passes all schema,
/// OSI license, denylist, and SHA-256 checks AND carries a strictly newer `manifest_version`
/// than the current effective manifest (embedded fallback or existing valid cache).
pub async fn sync_remote_manifest(
    client: &reqwest::Client,
    cache_dir: &Path,
    url: &str,
) -> Result<RemoteManifestSyncResult, AppError> {
    let current = load_effective_manifest(cache_dir)?;
    let remote = fetch_remote_manifest(client, url).await?;

    if remote.manifest_version > current.manifest.manifest_version {
        write_manifest_cache(cache_dir, &remote)?;
        return Ok(RemoteManifestSyncResult {
            resolved: ResolvedManifest {
                manifest: remote,
                source: ModelManifestSource::Remote,
            },
            updated: true,
        });
    }

    Ok(RemoteManifestSyncResult {
        resolved: current,
        updated: false,
    })
}

/// Validates every manifest invariant: monotonic version, ISO-8601 `updated_at`, unique safe IDs,
/// required 64-char lowercase hex SHA-256, strict OSI-permissive license allowlist, and denylist.
pub fn validate_manifest(manifest: &ModelManifest) -> Result<(), AppError> {
    if manifest.manifest_version == 0 {
        return Err(AppError::ErrValidation(
            "manifest_version must be >= 1".to_string(),
        ));
    }
    if !is_valid_iso8601_utc(&manifest.updated_at) {
        return Err(AppError::ErrValidation(format!(
            "manifest updated_at must be a non-empty ISO-8601 timestamp, got '{}'",
            manifest.updated_at
        )));
    }
    if manifest.models.is_empty() {
        return Err(AppError::ErrValidation(
            "Model manifest must contain at least one model entry".to_string(),
        ));
    }

    let mut seen_ids = HashSet::with_capacity(manifest.models.len());
    for entry in &manifest.models {
        validate_manifest_entry(entry)?;
        if !seen_ids.insert(entry.id.as_str()) {
            return Err(AppError::ErrValidation(format!(
                "Duplicate model id '{}' in manifest",
                entry.id
            )));
        }
    }

    Ok(())
}

/// Validates a single [`ModelManifestEntry`] for safety, compliance, and integrity fields.
pub fn validate_manifest_entry(entry: &ModelManifestEntry) -> Result<(), AppError> {
    if !is_safe_model_id(&entry.id) {
        return Err(AppError::ErrValidation(format!(
            "Invalid model id '{}': must contain only ASCII letters, digits, '-' or '_'",
            entry.id
        )));
    }
    if entry.name.trim().is_empty() {
        return Err(AppError::ErrValidation(format!(
            "Model '{}' must have a non-empty name",
            entry.id
        )));
    }
    if entry.version.trim().is_empty() {
        return Err(AppError::ErrValidation(format!(
            "Model '{}' must have a non-empty version",
            entry.id
        )));
    }
    if is_banned_model(entry) {
        return Err(AppError::ErrValidation(format!(
            "Model '{}' is excluded by commercial-safe licensing policy (non-commercial RMBG models are banned)",
            entry.id
        )));
    }
    if !ALLOWED_LICENSES.contains(&entry.license.as_str()) {
        return Err(AppError::ErrValidation(format!(
            "Model '{}' uses disallowed license '{}' (allowed: {})",
            entry.id,
            entry.license,
            ALLOWED_LICENSES.join(", ")
        )));
    }
    if !is_valid_sha256_hex(&entry.sha256) {
        return Err(AppError::ErrValidation(format!(
            "Model '{}' has invalid sha256 digest (expected 64 lowercase hex chars)",
            entry.id
        )));
    }
    if entry.size_bytes == 0 {
        return Err(AppError::ErrValidation(format!(
            "Model '{}' must declare a positive size_bytes",
            entry.id
        )));
    }
    if !is_allowed_download_url(&entry.url) {
        return Err(AppError::ErrValidation(format!(
            "Model '{}' has disallowed download URL scheme (must be https:// or loopback http://)",
            entry.id
        )));
    }

    let primary_filename = entry.filename();
    let mut seen_companions = HashSet::with_capacity(entry.companions.len());
    for comp in &entry.companions {
        if !is_safe_companion_filename(&comp.filename) || comp.filename == primary_filename {
            return Err(AppError::ErrValidation(format!(
                "Model '{}' has invalid companion filename '{}'",
                entry.id, comp.filename
            )));
        }
        if !seen_companions.insert(comp.filename.as_str()) {
            return Err(AppError::ErrValidation(format!(
                "Model '{}' has duplicate companion filename '{}'",
                entry.id, comp.filename
            )));
        }
        if !is_valid_sha256_hex(&comp.sha256) {
            return Err(AppError::ErrValidation(format!(
                "Model '{}' companion '{}' has invalid sha256 digest",
                entry.id, comp.filename
            )));
        }
        if comp.size_bytes == 0 {
            return Err(AppError::ErrValidation(format!(
                "Model '{}' companion '{}' must declare a positive size_bytes",
                entry.id, comp.filename
            )));
        }
        if !is_allowed_download_url(&comp.url) {
            return Err(AppError::ErrValidation(format!(
                "Model '{}' companion '{}' has disallowed download URL scheme",
                entry.id, comp.filename
            )));
        }
    }
    Ok(())
}

/// Returns `true` when `digest` is a 64-character lowercase hexadecimal SHA-256 string.
pub fn is_valid_sha256_hex(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_safe_model_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_safe_companion_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.contains("..")
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

fn is_banned_model(entry: &ModelManifestEntry) -> bool {
    let haystacks = [
        entry.id.to_ascii_lowercase(),
        entry.name.to_ascii_lowercase(),
        entry.url.to_ascii_lowercase(),
    ];
    haystacks.iter().any(|field| {
        BANNED_SUBSTRINGS
            .iter()
            .any(|banned| field.contains(banned))
    })
}

fn is_allowed_download_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.starts_with("https://") && trimmed.len() > "https://".len() {
        return true;
    }
    trimmed.starts_with("http://127.0.0.1:")
        || trimmed.starts_with("http://localhost:")
        || trimmed.starts_with("http://[::1]:")
}

fn is_valid_iso8601_utc(ts: &str) -> bool {
    let trimmed = ts.trim();
    if trimmed.len() < 20 {
        return false;
    }
    let bytes = trimmed.as_bytes();
    bytes[4] == b'-'
        && bytes[7] == b'-'
        && (bytes[10] == b'T' || bytes[10] == b't')
        && bytes[13] == b':'
        && bytes[16] == b':'
        && (trimmed.ends_with('Z')
            || trimmed.ends_with('z')
            || trimmed.contains('+')
            || trimmed[19..].contains('-'))
}
