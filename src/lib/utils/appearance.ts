import {
  APP_LOCALES,
  FONT_SIZES,
  THEME_MODES,
  type AppLocale,
  type AppSettings,
  type FontSize,
  type PartialAppSettings,
  type ResolvedTheme,
  type ThemeMode,
} from "$lib/types/settings";

export const THEME_MEDIA_QUERY = "(prefers-color-scheme: dark)";

/**
 * Type guard validating supported theme mode values.
 */
export function isThemeMode(value: unknown): value is ThemeMode {
  return (
    typeof value === "string" &&
    (THEME_MODES as readonly string[]).includes(value)
  );
}

/**
 * Type guard validating supported app locale values.
 */
export function isAppLocale(value: unknown): value is AppLocale {
  return (
    typeof value === "string" &&
    (APP_LOCALES as readonly string[]).includes(value)
  );
}

/**
 * Type guard validating supported font-size scale values.
 */
export function isFontSize(value: unknown): value is FontSize {
  return (
    typeof value === "string" &&
    (FONT_SIZES as readonly string[]).includes(value)
  );
}

/**
 * Resolves `"light" | "dark" | "system"` to a concrete `"light" | "dark"` theme.
 */
export function resolveTheme(
  theme: ThemeMode,
  prefersDark: boolean,
): ResolvedTheme {
  if (theme === "system") {
    return prefersDark ? "dark" : "light";
  }
  return theme;
}

/**
 * Detects initial application locale from an ordered list of BCP-47 language tags.
 * Matches Bahasa Indonesia (`id*`) before defaulting to English (`en`).
 */
export function detectOsLocale(
  languages?: readonly string[],
): AppLocale {
  if (!languages || languages.length === 0) {
    return "en";
  }

  for (const rawTag of languages) {
    const normalized = rawTag.trim().toLowerCase();
    if (!normalized) {
      continue;
    }
    if (normalized === "id" || normalized.startsWith("id-") || normalized.startsWith("id_")) {
      return "id";
    }
    if (normalized === "en" || normalized.startsWith("en-") || normalized.startsWith("en_")) {
      return "en";
    }
  }

  return "en";
}

/**
 * Immutably merges a `PartialAppSettings` patch into an `AppSettings` snapshot.
 */
export function mergeAppSettings(
  current: AppSettings,
  patch: PartialAppSettings,
): AppSettings {
  return {
    ...current,
    theme: patch.theme ?? current.theme,
    locale: patch.locale ?? current.locale,
    font_size: patch.font_size ?? current.font_size,
    execution_provider: patch.execution_provider ?? current.execution_provider,
    model_storage_dir:
      patch.model_storage_dir !== undefined
        ? patch.model_storage_dir
        : current.model_storage_dir,
    default_models:
      patch.default_models !== undefined
        ? { ...patch.default_models }
        : { ...current.default_models },
    active_runtimes:
      patch.active_runtimes !== undefined
        ? { ...patch.active_runtimes }
        : { ...current.active_runtimes },
    runtime_update_channel:
      patch.runtime_update_channel ?? current.runtime_update_channel,
    runtime_auto_update:
      patch.runtime_auto_update ?? current.runtime_auto_update,
    max_concurrent_jobs: patch.max_concurrent_jobs ?? current.max_concurrent_jobs,
    output: {
      ...current.output,
      default_output_dir:
        patch.output?.default_output_dir !== undefined
          ? patch.output.default_output_dir
          : current.output.default_output_dir,
      filename_suffix:
        patch.output?.filename_suffix ?? current.output.filename_suffix,
      conflict_policy:
        patch.output?.conflict_policy ?? current.output.conflict_policy,
    },
  };
}

/**
 * Safely parses cached appearance fields from JSON storage for non-Tauri browser dev fallback.
 */
export function parseStoredAppearance(
  raw: string | null,
): PartialAppSettings | null {
  if (!raw) {
    return null;
  }

  try {
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) {
      return null;
    }

    const record = parsed as Record<string, unknown>;
    const patch: PartialAppSettings = {};

    if (isThemeMode(record.theme)) {
      patch.theme = record.theme;
    }
    if (isAppLocale(record.locale)) {
      patch.locale = record.locale;
    }
    if (isFontSize(record.font_size)) {
      patch.font_size = record.font_size;
    }

    return Object.keys(patch).length > 0 ? patch : null;
  } catch {
    return null;
  }
}
