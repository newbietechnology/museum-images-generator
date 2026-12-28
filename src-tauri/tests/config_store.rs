use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::provider::ExecutionProvider;
use museum_image_generator_lib::model::settings::{
    AppSettings, ConflictPolicy, DEFAULT_FILENAME_SUFFIX, DEFAULT_MAX_CONCURRENT_JOBS, FontSize,
    Locale, PartialAppSettings, PartialOutputConfig, PerformanceProfile, ThemeMode,
};
use museum_image_generator_lib::services::config_store::{ConfigStore, SETTINGS_FILENAME};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("mig-config-store-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn settings_path(&self) -> PathBuf {
        self.path.join("nested").join(SETTINGS_FILENAME)
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn load_or_default_returns_defaults_when_file_missing() {
    let dir = TempTestDir::new();
    let settings_path = dir.settings_path();

    let store = ConfigStore::load_or_default(settings_path.clone()).expect("load missing config");
    let settings = store.get().expect("read settings");

    assert_eq!(store.path(), settings_path.as_path());
    assert_eq!(settings.theme, ThemeMode::System);
    assert_eq!(settings.locale, Locale::En);
    assert_eq!(settings.font_size, FontSize::Md);
    assert_eq!(settings.execution_provider, ExecutionProvider::Auto);
    assert_eq!(settings.model_storage_dir, None);
    assert_eq!(settings.output.default_output_dir, None);
    assert_eq!(settings.output.filename_suffix, DEFAULT_FILENAME_SUFFIX);
    assert_eq!(settings.output.conflict_policy, ConflictPolicy::AutoRename);
    assert_eq!(settings.max_concurrent_jobs, DEFAULT_MAX_CONCURRENT_JOBS);
    assert!(!settings_path.exists());
}

#[test]
fn update_persists_atomically_and_reloads_cleanly() {
    let dir = TempTestDir::new();
    let settings_path = dir.settings_path();
    let store = ConfigStore::load_or_default(settings_path.clone()).expect("init store");

    let updated = store
        .update(PartialAppSettings {
            theme: Some(ThemeMode::Dark),
            locale: Some(Locale::Id),
            font_size: Some(FontSize::Lg),
            execution_provider: Some(ExecutionProvider::Cpu),
            model_storage_dir: Some(Some("D:/models/mig".to_string())),
            default_models: None,
            output: Some(PartialOutputConfig {
                default_output_dir: Some(Some("D:/exports".to_string())),
                filename_suffix: Some("_museum".to_string()),
                conflict_policy: Some(ConflictPolicy::Skip),
            }),
            max_concurrent_jobs: Some(4),
            ..Default::default()
        })
        .expect("update settings");

    assert_eq!(updated.theme, ThemeMode::Dark);
    assert_eq!(updated.locale, Locale::Id);
    assert_eq!(updated.font_size, FontSize::Lg);
    assert_eq!(updated.execution_provider, ExecutionProvider::Cpu);
    assert_eq!(updated.model_storage_dir.as_deref(), Some("D:/models/mig"));
    assert_eq!(
        updated.output.default_output_dir.as_deref(),
        Some("D:/exports")
    );
    assert_eq!(updated.output.filename_suffix, "_museum");
    assert_eq!(updated.output.conflict_policy, ConflictPolicy::Skip);
    assert_eq!(updated.max_concurrent_jobs, 4);

    // Ensure no leftover `.tmp` files remain in the config directory.
    let parent = settings_path.parent().expect("settings parent dir");
    let entries: Vec<String> = fs::read_dir(parent)
        .expect("read settings dir")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec![SETTINGS_FILENAME.to_string()]);

    // Reload from disk with a fresh store instance.
    let reloaded = ConfigStore::load_or_default(settings_path)
        .expect("reload settings")
        .get()
        .expect("get reloaded settings");
    assert_eq!(reloaded, updated);
}

#[test]
fn partial_json_patch_distinguishes_omitted_vs_explicit_null() {
    let dir = TempTestDir::new();
    let store = ConfigStore::load_or_default(dir.settings_path()).expect("init store");

    store
        .update(PartialAppSettings {
            model_storage_dir: Some(Some("C:/AI/Models".to_string())),
            output: Some(PartialOutputConfig {
                default_output_dir: Some(Some("C:/Exports".to_string())),
                ..PartialOutputConfig::default()
            }),
            ..PartialAppSettings::default()
        })
        .expect("seed optional dirs");

    // Omitting `model_storage_dir` and `default_output_dir` must preserve them.
    let patch_keep: PartialAppSettings =
        serde_json::from_str(r#"{"theme":"light"}"#).expect("parse keep patch");
    let after_keep = store.update(patch_keep).expect("apply keep patch");
    assert_eq!(after_keep.theme, ThemeMode::Light);
    assert_eq!(
        after_keep.model_storage_dir.as_deref(),
        Some("C:/AI/Models")
    );
    assert_eq!(
        after_keep.output.default_output_dir.as_deref(),
        Some("C:/Exports")
    );

    // Explicitly passing `null` must clear the optional directory paths.
    let patch_clear: PartialAppSettings =
        serde_json::from_str(r#"{"model_storage_dir":null,"output":{"default_output_dir":null}}"#)
            .expect("parse clear patch");
    let after_clear = store.update(patch_clear).expect("apply clear patch");
    assert_eq!(after_clear.model_storage_dir, None);
    assert_eq!(after_clear.output.default_output_dir, None);
}

#[test]
fn update_rejects_invalid_concurrent_jobs_and_preserves_state() {
    let dir = TempTestDir::new();
    let store = ConfigStore::load_or_default(dir.settings_path()).expect("init store");

    let initial = store
        .update(PartialAppSettings {
            max_concurrent_jobs: Some(3),
            ..PartialAppSettings::default()
        })
        .expect("set valid concurrency");

    for invalid in [0_u8, 5_u8, 255_u8] {
        let err = store
            .update(PartialAppSettings {
                max_concurrent_jobs: Some(invalid),
                ..PartialAppSettings::default()
            })
            .expect_err("must reject out-of-range concurrency");
        assert!(matches!(err, AppError::ErrValidation(_)));
    }

    assert_eq!(store.get().expect("state unchanged"), initial);
}

#[test]
fn update_rejects_invalid_suffix_and_blank_dirs() {
    let dir = TempTestDir::new();
    let store = ConfigStore::load_or_default(dir.settings_path()).expect("init store");

    let bad_suffix = store.update(PartialAppSettings {
        output: Some(PartialOutputConfig {
            filename_suffix: Some("../escape".to_string()),
            ..PartialOutputConfig::default()
        }),
        ..PartialAppSettings::default()
    });
    assert!(matches!(bad_suffix, Err(AppError::ErrValidation(_))));

    let blank_dir = store.update(PartialAppSettings {
        model_storage_dir: Some(Some("   ".to_string())),
        ..PartialAppSettings::default()
    });
    assert!(matches!(blank_dir, Err(AppError::ErrValidation(_))));
}

#[test]
fn load_or_default_fills_missing_fields_from_partial_json() {
    let dir = TempTestDir::new();
    let path = dir.path().join(SETTINGS_FILENAME);
    fs::write(&path, r#"{"theme":"dark","locale":"id"}"#).expect("write partial json");

    let settings = ConfigStore::load_or_default(path)
        .expect("load partial json")
        .get()
        .expect("read settings");

    assert_eq!(settings.theme, ThemeMode::Dark);
    assert_eq!(settings.locale, Locale::Id);
    assert_eq!(settings.font_size, AppSettings::default().font_size);
    assert_eq!(
        settings.max_concurrent_jobs,
        AppSettings::default().max_concurrent_jobs
    );
}

#[test]
fn load_or_default_rejects_corrupted_json() {
    let dir = TempTestDir::new();
    let path = dir.path().join(SETTINGS_FILENAME);
    fs::write(&path, "{not valid json").expect("write corrupted json");

    let result = ConfigStore::load_or_default(path);
    assert!(matches!(result, Err(AppError::ErrValidation(_))));
}

#[test]
fn runtime_settings_persist_and_validate() {
    use museum_image_generator_lib::model::runtime::RuntimeChannel;
    use std::collections::BTreeMap;

    let dir = TempTestDir::new();
    let path = dir.path().join(SETTINGS_FILENAME);
    let store = ConfigStore::load_or_default(path.clone()).expect("init store");

    let defaults = store.get().expect("defaults");
    assert!(defaults.active_runtimes.is_empty());
    assert_eq!(defaults.runtime_update_channel, RuntimeChannel::Stable);
    assert!(defaults.runtime_auto_update);

    let mut active = BTreeMap::new();
    active.insert("GGUF".to_string(), "llama-cpp-cpu-win-x64".to_string());
    let updated = store
        .update(PartialAppSettings {
            active_runtimes: Some(active),
            runtime_update_channel: Some(RuntimeChannel::Beta),
            runtime_auto_update: Some(false),
            ..Default::default()
        })
        .expect("persist runtime settings");

    assert_eq!(
        updated.active_runtimes.get("gguf").map(String::as_str),
        Some("llama-cpp-cpu-win-x64")
    );
    assert_eq!(updated.runtime_update_channel, RuntimeChannel::Beta);
    assert!(!updated.runtime_auto_update);

    let reloaded = ConfigStore::load_or_default(path)
        .expect("reload")
        .get()
        .expect("get reloaded");
    assert_eq!(reloaded, updated);

    let mut invalid = BTreeMap::new();
    invalid.insert("gguf".to_string(), "   ".to_string());
    let err = store.update(PartialAppSettings {
        active_runtimes: Some(invalid),
        ..Default::default()
    });
    assert!(matches!(err, Err(AppError::ErrValidation(_))));
}

#[test]
fn performance_profile_defaults_persists_and_scales_budgets() {
    let dir = TempTestDir::new();
    let path = dir.path().join(SETTINGS_FILENAME);
    // Legacy settings.json without `performance_profile` must deserialize to `Balanced`.
    fs::write(&path, r#"{"execution_provider":"auto"}"#).expect("write legacy json");

    let store = ConfigStore::load_or_default(path.clone()).expect("load legacy settings");
    assert_eq!(
        store.get().expect("read").performance_profile,
        PerformanceProfile::Balanced
    );

    let eco = store
        .update(PartialAppSettings {
            performance_profile: Some(PerformanceProfile::Eco),
            ..Default::default()
        })
        .expect("switch to eco");
    assert_eq!(eco.performance_profile, PerformanceProfile::Eco);

    let ultra = store
        .update(PartialAppSettings {
            performance_profile: Some(PerformanceProfile::Ultra),
            ..Default::default()
        })
        .expect("switch to ultra");
    assert_eq!(ultra.performance_profile, PerformanceProfile::Ultra);

    let reloaded = ConfigStore::load_or_default(path)
        .expect("reload")
        .get()
        .expect("read reloaded");
    assert_eq!(reloaded.performance_profile, PerformanceProfile::Ultra);

    let eco_b = PerformanceProfile::Eco.budget(8);
    let bal_b = PerformanceProfile::Balanced.budget(8);
    let ultra_b = PerformanceProfile::Ultra.budget(8);
    assert!(eco_b.max_cached_sessions < bal_b.max_cached_sessions);
    assert!(bal_b.max_cached_sessions < ultra_b.max_cached_sessions);
    assert!(eco_b.idle_timeout_secs < bal_b.idle_timeout_secs);
    assert!(bal_b.idle_timeout_secs < ultra_b.idle_timeout_secs);
    assert!(eco_b.max_cpu_threads < bal_b.max_cpu_threads);
    assert!(bal_b.max_cpu_threads < ultra_b.max_cpu_threads);
    assert!(eco_b.upscale_gpu_tile_size < bal_b.upscale_gpu_tile_size);
    assert!(bal_b.upscale_gpu_tile_size < ultra_b.upscale_gpu_tile_size);
    assert_eq!(PerformanceProfile::Eco.effective_concurrent_jobs(4), 1);
    assert_eq!(PerformanceProfile::Balanced.effective_concurrent_jobs(4), 2);
    assert_eq!(PerformanceProfile::Ultra.effective_concurrent_jobs(4), 4);
}
