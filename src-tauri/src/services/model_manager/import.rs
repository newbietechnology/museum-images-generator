use crate::model::catalog::{ModelFeature, ModelFormat, ModelManifestEntry};
use crate::model::error::AppError;
use crate::services::file_ops::write_bytes_atomically;
use crate::services::logger::{LogLevel, log_backend};
use crate::services::model_manager::download::{
    DiskSpaceChecker, check_disk_space, encode_hex_lower,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Filename inside `model_storage_dir` storing metadata for locally imported `.onnx`/`.gguf` models.
pub const IMPORTED_MODELS_FILENAME: &str = "imported_models.json";

/// License label assigned to user-supplied local model imports.
pub const LOCAL_IMPORT_LICENSE: &str = "Local Import";

/// Version label assigned to user-supplied local model imports.
pub const LOCAL_IMPORT_VERSION: &str = "local";

const IMPORTED_REGISTRY_VERSION: u32 = 1;
const COPY_BUFFER_BYTES: usize = 64 * 1024;
const HEADER_READ_BYTES: usize = 64;
const MIN_GGUF_HEADER_BYTES: usize = 24;
const MAX_MODEL_ID_LEN: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ImportedModelsRegistry {
    version: u32,
    models: Vec<ModelManifestEntry>,
}

/// Loads valid locally imported model entries registered inside `storage_dir`.
///
/// Missing or unreadable registry files yield an empty list (logging a warning on corrupt JSON).
pub fn load_imported_models(storage_dir: &Path) -> Vec<ModelManifestEntry> {
    let registry_path = storage_dir.join(IMPORTED_MODELS_FILENAME);
    let raw = match fs::read_to_string(&registry_path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            log_backend(
                LogLevel::Warn,
                "services::model_manager::import",
                None,
                &format!(
                    "Failed to read local imported models registry '{}': {err}",
                    registry_path.display()
                ),
            );
            return Vec::new();
        }
    };

    match serde_json::from_str::<ImportedModelsRegistry>(&raw) {
        Ok(registry) => registry
            .models
            .into_iter()
            .filter(|entry| {
                !entry.id.trim().is_empty()
                    && !entry.name.trim().is_empty()
                    && entry.size_bytes > 0
                    && matches!(entry.format, ModelFormat::Onnx | ModelFormat::Gguf)
            })
            .collect(),
        Err(err) => {
            log_backend(
                LogLevel::Warn,
                "services::model_manager::import",
                None,
                &format!(
                    "Ignoring invalid imported models registry '{}': {err}",
                    registry_path.display()
                ),
            );
            Vec::new()
        }
    }
}

/// Atomically persists the local imported models registry into `storage_dir`.
pub fn save_imported_models(
    storage_dir: &Path,
    models: &[ModelManifestEntry],
) -> Result<PathBuf, AppError> {
    let registry_path = storage_dir.join(IMPORTED_MODELS_FILENAME);
    let payload = ImportedModelsRegistry {
        version: IMPORTED_REGISTRY_VERSION,
        models: models.to_vec(),
    };
    let mut bytes = serde_json::to_vec_pretty(&payload).map_err(|err| {
        AppError::ErrValidation(format!(
            "Failed to serialize imported models registry: {err}"
        ))
    })?;
    bytes.push(b'\n');
    write_bytes_atomically(&registry_path, &bytes)?;
    Ok(registry_path)
}

/// Removes `model_id` from `<storage_dir>/imported_models.json` if present.
/// Returns `Ok(true)` if an entry was removed, `Ok(false)` otherwise.
pub fn remove_imported_model(storage_dir: &Path, model_id: &str) -> Result<bool, AppError> {
    let mut entries = load_imported_models(storage_dir);
    let before = entries.len();
    entries.retain(|entry| entry.id != model_id);
    if entries.len() == before {
        return Ok(false);
    }

    if entries.is_empty() {
        let registry_path = storage_dir.join(IMPORTED_MODELS_FILENAME);
        match fs::remove_file(&registry_path) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => {
                return Err(AppError::ErrOutputNotWritable(format!(
                    "Failed to remove empty imported models registry '{}': {err}",
                    registry_path.display()
                )));
            }
        }
    } else {
        save_imported_models(storage_dir, &entries)?;
    }

    Ok(true)
}

/// Returns the required local import [`ModelFormat`] for `feature`.
pub fn expected_format_for_feature(feature: ModelFeature) -> ModelFormat {
    match feature {
        ModelFeature::RemoveBg
        | ModelFeature::Upscale
        | ModelFeature::EraseObject
        | ModelFeature::YtFaceScoring => ModelFormat::Onnx,
        ModelFeature::YtContextVlm | ModelFeature::YtTranscript | ModelFeature::YtGenerative => {
            ModelFormat::Gguf
        }
    }
}

/// Validates and imports a local `.onnx` or `.gguf` file into `storage_dir`,
/// registers it atomically in `imported_models.json`, and returns its catalog entry.
pub fn import_local_model_file(
    feature: ModelFeature,
    source_path: &Path,
    storage_dir: &Path,
    disk_checker: &dyn DiskSpaceChecker,
) -> Result<(ModelManifestEntry, PathBuf), AppError> {
    let source_meta = fs::metadata(source_path).map_err(|err| {
        AppError::ErrValidation(format!(
            "Model file '{}' could not be read: {err}",
            source_path.display()
        ))
    })?;
    if !source_meta.is_file() {
        return Err(AppError::ErrValidation(format!(
            "Model import path '{}' is not a regular file",
            source_path.display()
        )));
    }

    let file_size = source_meta.len();
    if file_size == 0 {
        return Err(AppError::ErrValidation(format!(
            "Model file '{}' is empty",
            source_path.display()
        )));
    }

    let format = detect_import_format(source_path)?;
    let expected_format = expected_format_for_feature(feature);
    if format != expected_format {
        return Err(AppError::ErrValidation(format!(
            "Feature '{}' requires a .{} model file, but received .{}",
            feature.as_str(),
            expected_format.extension(),
            format.extension()
        )));
    }

    validate_model_file_header(source_path, format, file_size)?;
    check_disk_space(disk_checker, storage_dir, file_size)?;

    fs::create_dir_all(storage_dir).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to create model storage directory '{}': {err}",
            storage_dir.display()
        ))
    })?;

    let temp_path = storage_dir.join(format!(".import-{}.tmp", Uuid::new_v4()));
    let copy_result = stream_copy_and_hash(source_path, &temp_path);
    let (sha256, copied_bytes) = match copy_result {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_file(&temp_path);
            return Err(err);
        }
    };

    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("imported-model");

    let mut existing = load_imported_models(storage_dir);
    let id = build_imported_model_id(stem, feature, &sha256, &existing);

    let entry = ModelManifestEntry {
        id: id.clone(),
        name: stem.to_string(),
        feature,
        version: LOCAL_IMPORT_VERSION.to_string(),
        format,
        url: String::new(),
        sha256,
        size_bytes: copied_bytes,
        license: LOCAL_IMPORT_LICENSE.to_string(),
        default: false,
        min_ram_mb: 0,
    };

    let dest_path = storage_dir.join(entry.filename());
    if let Err(err) = replace_file_atomically(&temp_path, &dest_path) {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }

    existing.retain(|item| item.id != entry.id);
    existing.push(entry.clone());
    if let Err(err) = save_imported_models(storage_dir, &existing) {
        let _ = fs::remove_file(&dest_path);
        return Err(err);
    }

    Ok((entry, dest_path))
}

fn detect_import_format(path: &Path) -> Result<ModelFormat, AppError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    match ext.as_str() {
        "onnx" => Ok(ModelFormat::Onnx),
        "gguf" => Ok(ModelFormat::Gguf),
        _ => Err(AppError::ErrValidation(format!(
            "Unsupported local model extension '.{ext}': only .onnx and .gguf files are supported"
        ))),
    }
}

/// Validates binary container magic / wire headers for `.onnx` and `.gguf` files.
pub fn validate_model_file_header(
    path: &Path,
    format: ModelFormat,
    file_size: u64,
) -> Result<(), AppError> {
    let mut file = File::open(path).map_err(|err| {
        AppError::ErrValidation(format!(
            "Failed to open model file '{}' for header validation: {err}",
            path.display()
        ))
    })?;

    let mut buf = [0u8; HEADER_READ_BYTES];
    let n = file.read(&mut buf).map_err(|err| {
        AppError::ErrValidation(format!(
            "Failed to read header of '{}': {err}",
            path.display()
        ))
    })?;

    match format {
        ModelFormat::Gguf => validate_gguf_header(&buf[..n], file_size),
        ModelFormat::Onnx => validate_onnx_header(&buf[..n], file_size),
        ModelFormat::Ggml => Err(AppError::ErrValidation(
            "Only .onnx and .gguf local imports are supported".to_string(),
        )),
    }
}

fn validate_gguf_header(header: &[u8], file_size: u64) -> Result<(), AppError> {
    if file_size < MIN_GGUF_HEADER_BYTES as u64 || header.len() < MIN_GGUF_HEADER_BYTES {
        return Err(AppError::ErrValidation(
            "Invalid GGUF file: header is truncated (expected at least 24 bytes)".to_string(),
        ));
    }
    if &header[..4] != b"GGUF" {
        return Err(AppError::ErrValidation(
            "Invalid GGUF file: missing 'GGUF' magic header".to_string(),
        ));
    }
    let version = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    if !(1..=3).contains(&version) {
        return Err(AppError::ErrValidation(format!(
            "Invalid GGUF file: unsupported header version {version} (expected 1..=3)"
        )));
    }
    Ok(())
}

fn validate_onnx_header(header: &[u8], file_size: u64) -> Result<(), AppError> {
    if header.len() < 2 {
        return Err(AppError::ErrValidation(
            "Invalid ONNX file: file is too small to contain a ModelProto header".to_string(),
        ));
    }

    const DISALLOWED_MAGICS: &[&[u8]] = &[
        b"MZ",
        b"\x7fELF",
        b"PK\x03\x04",
        b"\x89PNG",
        b"\xff\xd8\xff",
        b"GIF8",
        b"GGUF",
        b"RIFF",
        b"<",
        b"{",
        b"[",
    ];
    if DISALLOWED_MAGICS
        .iter()
        .any(|magic| header.starts_with(magic))
    {
        return Err(AppError::ErrValidation(
            "Invalid ONNX file: unrecognized binary or text header".to_string(),
        ));
    }

    let (tag, after_tag) = decode_varint(header).ok_or_else(|| {
        AppError::ErrValidation(
            "Invalid ONNX file: malformed protobuf field tag in header".to_string(),
        )
    })?;
    let field_number = tag >> 3;
    let wire_type = tag & 0x07;

    let valid_model_proto_field = matches!(
        (field_number, wire_type),
        (1, 0)
            | (2, 2)
            | (3, 2)
            | (4, 2)
            | (5, 0)
            | (6, 2)
            | (7, 2)
            | (8, 2)
            | (14, 2)
            | (20, 2)
            | (25, 2)
    );
    if !valid_model_proto_field {
        return Err(AppError::ErrValidation(format!(
            "Invalid ONNX file: unexpected ModelProto protobuf field ({field_number}, wire type {wire_type})"
        )));
    }

    let (value, _) = decode_varint(&header[after_tag..]).ok_or_else(|| {
        AppError::ErrValidation(
            "Invalid ONNX file: malformed protobuf field value in header".to_string(),
        )
    })?;

    if field_number == 1 && !(1..=100).contains(&value) {
        return Err(AppError::ErrValidation(format!(
            "Invalid ONNX file: out-of-range ir_version {value}"
        )));
    }
    if wire_type == 2 && value > file_size {
        return Err(AppError::ErrValidation(
            "Invalid ONNX file: protobuf length prefix exceeds file size".to_string(),
        ));
    }

    Ok(())
}

fn decode_varint(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut value: u64 = 0;
    let mut shift: u32 = 0;
    for (idx, &byte) in bytes.iter().take(10).enumerate() {
        value |= u64::from(byte & 0x7f) << shift;
        if (byte & 0x80) == 0 {
            return Some((value, idx + 1));
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
    None
}

fn build_imported_model_id(
    stem: &str,
    feature: ModelFeature,
    sha256: &str,
    existing: &[ModelManifestEntry],
) -> String {
    let mut sanitized = String::with_capacity(stem.len());
    let mut last_dash = false;
    for ch in stem.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() || lower == '_' {
            sanitized.push(lower);
            last_dash = false;
        } else if !last_dash && !sanitized.is_empty() {
            sanitized.push('-');
            last_dash = true;
        }
    }
    while sanitized.ends_with('-') {
        sanitized.pop();
    }
    if sanitized.is_empty() {
        sanitized.push_str("model");
    }

    let short_hash = &sha256[..8.min(sha256.len())];
    let feature_suffix = feature.as_str();
    let max_stem_len = MAX_MODEL_ID_LEN
        .saturating_sub("local-".len())
        .saturating_sub(1 + short_hash.len())
        .saturating_sub(1 + feature_suffix.len());
    if sanitized.len() > max_stem_len {
        sanitized.truncate(max_stem_len);
    }

    let base_id = format!("local-{sanitized}-{short_hash}");
    let collides_other_feature = existing
        .iter()
        .any(|entry| entry.id == base_id && entry.feature != feature);
    if collides_other_feature {
        format!("{base_id}-{feature_suffix}")
    } else {
        base_id
    }
}

pub(crate) fn stream_copy_and_hash(src: &Path, dst: &Path) -> Result<(String, u64), AppError> {
    let input = File::open(src).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to open source model '{}': {err}",
            src.display()
        ))
    })?;
    let output = File::create(dst).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to create staging model file '{}': {err}",
            dst.display()
        ))
    })?;

    let mut reader = BufReader::with_capacity(COPY_BUFFER_BYTES, input);
    let mut writer = BufWriter::with_capacity(COPY_BUFFER_BYTES, output);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; COPY_BUFFER_BYTES];
    let mut total_bytes: u64 = 0;

    loop {
        let read = reader.read(&mut buf).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed reading source model '{}': {err}",
                src.display()
            ))
        })?;
        if read == 0 {
            break;
        }
        writer.write_all(&buf[..read]).map_err(|err| {
            AppError::ErrOutputNotWritable(format!(
                "Failed writing staged model '{}': {err}",
                dst.display()
            ))
        })?;
        hasher.update(&buf[..read]);
        total_bytes = total_bytes.saturating_add(read as u64);
    }

    writer.flush().map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed flushing staged model '{}': {err}",
            dst.display()
        ))
    })?;

    Ok((encode_hex_lower(&hasher.finalize()), total_bytes))
}

pub(crate) fn replace_file_atomically(
    temp_path: &Path,
    target_path: &Path,
) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        if target_path.exists() {
            fs::remove_file(target_path).map_err(|err| {
                AppError::ErrOutputNotWritable(format!(
                    "Failed to replace existing model file '{}': {err}",
                    target_path.display()
                ))
            })?;
        }
    }

    fs::rename(temp_path, target_path).map_err(|err| {
        AppError::ErrOutputNotWritable(format!(
            "Failed to promote model file '{}' -> '{}': {err}",
            temp_path.display(),
            target_path.display()
        ))
    })
}
