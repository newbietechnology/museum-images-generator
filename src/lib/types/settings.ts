/**
 * Centralized TypeScript DTOs mirroring `src-tauri/src/model/settings.rs`
 * and `src-tauri/src/model/provider.rs`.
 */

export type ThemeMode = "light" | "dark" | "system";
export type ResolvedTheme = "light" | "dark";
export type AppLocale = "en" | "id";
export type FontSize = "sm" | "md" | "lg";
export type ExecutionProvider = "auto" | "direct_ml" | "cpu";
export type RuntimeChannel = "stable" | "beta";
export type ModelQualityTier = "eco" | "balanced" | "ultra";
export type SettingsTabId = "general" | "hardware" | "runtime" | "model" | "about";
export type ConflictPolicy = "auto_rename" | "overwrite" | "skip";

export const THEME_MODES = ["light", "dark", "system"] as const satisfies readonly ThemeMode[];
export const APP_LOCALES = ["en", "id"] as const satisfies readonly AppLocale[];
export const FONT_SIZES = ["sm", "md", "lg"] as const satisfies readonly FontSize[];
export const EXECUTION_PROVIDERS = ["auto", "direct_ml", "cpu"] as const satisfies readonly ExecutionProvider[];
export const RUNTIME_CHANNELS = ["stable", "beta"] as const satisfies readonly RuntimeChannel[];
export const MODEL_QUALITY_TIERS = ["eco", "balanced", "ultra"] as const satisfies readonly ModelQualityTier[];
export const MIN_CONCURRENT_JOBS = 1;
export const MAX_CONCURRENT_JOBS = 4;

export interface OutputConfig {
  default_output_dir: string | null;
  filename_suffix: string;
  conflict_policy: ConflictPolicy;
}

export interface AppSettings {
  theme: ThemeMode;
  locale: AppLocale;
  font_size: FontSize;
  execution_provider: ExecutionProvider;
  model_storage_dir: string | null;
  default_models: Record<string, string>;
  active_runtimes: Record<string, string>;
  runtime_update_channel: RuntimeChannel;
  runtime_auto_update: boolean;
  output: OutputConfig;
  max_concurrent_jobs: number;
}

export interface PartialOutputConfig {
  default_output_dir?: string | null;
  filename_suffix?: string;
  conflict_policy?: ConflictPolicy;
}

export interface PartialAppSettings {
  theme?: ThemeMode;
  locale?: AppLocale;
  font_size?: FontSize;
  execution_provider?: ExecutionProvider;
  model_storage_dir?: string | null;
  default_models?: Record<string, string>;
  active_runtimes?: Record<string, string>;
  runtime_update_channel?: RuntimeChannel;
  runtime_auto_update?: boolean;
  output?: PartialOutputConfig;
  max_concurrent_jobs?: number;
}

export const DEFAULT_APP_SETTINGS: AppSettings = {
  theme: "system",
  locale: "en",
  font_size: "md",
  execution_provider: "auto",
  model_storage_dir: null,
  default_models: {},
  active_runtimes: {},
  runtime_update_channel: "stable",
  runtime_auto_update: true,
  output: {
    default_output_dir: null,
    filename_suffix: "_processed",
    conflict_policy: "auto_rename",
  },
  max_concurrent_jobs: 2,
};
