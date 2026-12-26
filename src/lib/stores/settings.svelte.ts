import {
  getSettings,
  isTauriRuntime,
  syncWindowTheme,
  updateSettings,
} from "$lib/ipc/client";
import { getTextDirection, setLocale } from "$lib/paraglide/runtime";
import {
  DEFAULT_APP_SETTINGS,
  MAX_CONCURRENT_JOBS,
  MIN_CONCURRENT_JOBS,
  type AppLocale,
  type AppSettings,
  type ExecutionProvider,
  type FontSize,
  type ModelQualityTier,
  type PartialAppSettings,
  type ResolvedTheme,
  type RuntimeChannel,
  type ThemeMode,
} from "$lib/types/settings";
import { isModelQualityTier } from "$lib/utils/models";
import {
  THEME_MEDIA_QUERY,
  detectOsLocale,
  mergeAppSettings,
  parseStoredAppearance,
  resolveTheme,
} from "$lib/utils/appearance";

const BROWSER_APPEARANCE_STORAGE_KEY = "mig:appearance";
const LOCALE_INITIALIZED_STORAGE_KEY = "mig:locale-initialized";
// shortcut: frontend-only localStorage persistence until Rust AppSettings adds model_quality_tier
const MODEL_QUALITY_TIER_STORAGE_KEY = "mig:model-quality-tier";

function readStoredQualityTier(): ModelQualityTier {
  const raw = readStorageItem(MODEL_QUALITY_TIER_STORAGE_KEY);
  return isModelQualityTier(raw) ? raw : "balanced";
}

function readNavigatorLanguages(): readonly string[] {
  if (typeof navigator === "undefined") {
    return [];
  }
  if (navigator.languages.length > 0) {
    return navigator.languages;
  }
  return navigator.language ? [navigator.language] : [];
}

function readSystemPrefersDark(): boolean {
  if (
    typeof window === "undefined" ||
    typeof window.matchMedia !== "function"
  ) {
    return false;
  }
  return window.matchMedia(THEME_MEDIA_QUERY).matches;
}

function readStorageItem(key: string): string | null {
  if (typeof localStorage === "undefined") {
    return null;
  }
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorageItem(key: string, value: string): void {
  if (typeof localStorage === "undefined") {
    return;
  }
  try {
    localStorage.setItem(key, value);
  } catch {
    // Ignore storage quota or sandbox restrictions.
  }
}

function applyAppearanceToDom(
  resolvedTheme: ResolvedTheme,
  fontSize: FontSize,
  locale: AppLocale,
): void {
  if (typeof document !== "undefined") {
    const root = document.documentElement;
    root.classList.toggle("dark", resolvedTheme === "dark");
    root.style.colorScheme = resolvedTheme;
    root.dataset.fontSize = fontSize;
    root.lang = locale;
    root.dir = getTextDirection(locale);
  }

  void setLocale(locale, { reload: false });
}

function persistBrowserAppearanceFallback(settings: AppSettings): void {
  writeStorageItem(
    BROWSER_APPEARANCE_STORAGE_KEY,
    JSON.stringify({
      theme: settings.theme,
      locale: settings.locale,
      font_size: settings.font_size,
    }),
  );
}

export function createSettingsStore() {
  let settings = $state<AppSettings>(structuredClone(DEFAULT_APP_SETTINGS));
  let modelQualityTier = $state<ModelQualityTier>(readStoredQualityTier());
  let hydrated = $state(false);
  let loading = $state(false);
  let systemPrefersDark = $state(readSystemPrefersDark());
  let error = $state<string | null>(null);

  const resolvedTheme = $derived<ResolvedTheme>(
    resolveTheme(settings.theme, systemPrefersDark),
  );

  function syncEnvironment(): void {
    applyAppearanceToDom(resolvedTheme, settings.font_size, settings.locale);
    void syncWindowTheme(settings.theme);
  }

  async function hydrate(): Promise<AppSettings> {
    loading = true;
    error = null;
    systemPrefersDark = readSystemPrefersDark();

    try {
      let nextSettings: AppSettings;

      if (isTauriRuntime()) {
        nextSettings = await getSettings();

        const localeInitialized =
          readStorageItem(LOCALE_INITIALIZED_STORAGE_KEY) === "1";
        if (!localeInitialized) {
          const detectedLocale = detectOsLocale(readNavigatorLanguages());
          writeStorageItem(LOCALE_INITIALIZED_STORAGE_KEY, "1");
          if (detectedLocale === "id" && nextSettings.locale === "en") {
            nextSettings = await updateSettings({ locale: detectedLocale });
          }
        }
      } else {
        const stored = parseStoredAppearance(
          readStorageItem(BROWSER_APPEARANCE_STORAGE_KEY),
        );
        const localeInitialized =
          readStorageItem(LOCALE_INITIALIZED_STORAGE_KEY) === "1";

        let initialLocale: AppLocale;
        if (stored?.locale) {
          initialLocale = stored.locale;
        } else if (!localeInitialized) {
          initialLocale = detectOsLocale(readNavigatorLanguages());
          writeStorageItem(LOCALE_INITIALIZED_STORAGE_KEY, "1");
        } else {
          initialLocale = DEFAULT_APP_SETTINGS.locale;
        }

        nextSettings = mergeAppSettings(DEFAULT_APP_SETTINGS, {
          ...stored,
          locale: initialLocale,
        });
      }

      settings = nextSettings;
      hydrated = true;
      syncEnvironment();
      return settings;
    } catch (err) {
      error =
        err instanceof Error ? err.message : "Failed to load application settings";
      hydrated = true;
      syncEnvironment();
      return settings;
    } finally {
      loading = false;
    }
  }

  async function update(patch: PartialAppSettings): Promise<boolean> {
    const previous = mergeAppSettings(settings, {});
    const optimistic = mergeAppSettings(previous, patch);

    error = null;
    settings = optimistic;
    if (patch.locale !== undefined) {
      writeStorageItem(LOCALE_INITIALIZED_STORAGE_KEY, "1");
    }
    syncEnvironment();

    if (!isTauriRuntime()) {
      persistBrowserAppearanceFallback(optimistic);
      return true;
    }

    try {
      const persisted = await updateSettings(patch);
      settings = persisted;
      syncEnvironment();
      return true;
    } catch (err) {
      settings = previous;
      error =
        err instanceof Error ? err.message : "Failed to persist application settings";
      syncEnvironment();
      return false;
    }
  }

  function setTheme(theme: ThemeMode): Promise<boolean> {
    return update({ theme });
  }

  function setUserLocale(locale: AppLocale): Promise<boolean> {
    return update({ locale });
  }

  function setFontSize(fontSize: FontSize): Promise<boolean> {
    return update({ font_size: fontSize });
  }

  function setExecutionProvider(
    executionProvider: ExecutionProvider,
  ): Promise<boolean> {
    return update({ execution_provider: executionProvider });
  }

  function setModelStorageDir(
    modelStorageDir: string | null,
  ): Promise<boolean> {
    return update({ model_storage_dir: modelStorageDir });
  }

  function setMaxConcurrentJobs(maxConcurrentJobs: number): Promise<boolean> {
    const clamped = Math.max(
      MIN_CONCURRENT_JOBS,
      Math.min(MAX_CONCURRENT_JOBS, Math.round(maxConcurrentJobs)),
    );
    return update({ max_concurrent_jobs: clamped });
  }

  function setRuntimeUpdateChannel(channel: RuntimeChannel): Promise<boolean> {
    return update({ runtime_update_channel: channel });
  }

  function setRuntimeAutoUpdate(enabled: boolean): Promise<boolean> {
    return update({ runtime_auto_update: enabled });
  }

  function setModelQualityTier(tier: ModelQualityTier): void {
    modelQualityTier = tier;
    writeStorageItem(MODEL_QUALITY_TIER_STORAGE_KEY, tier);
  }

  function syncFromBackend(next: AppSettings): void {
    settings = next;
    syncEnvironment();
  }

  function bindSystemThemeListener(): () => void {
    if (
      typeof window === "undefined" ||
      typeof window.matchMedia !== "function"
    ) {
      return () => {};
    }

    const mediaQuery = window.matchMedia(THEME_MEDIA_QUERY);
    systemPrefersDark = mediaQuery.matches;
    if (settings.theme === "system") {
      syncEnvironment();
    }

    const handleChange = (event: MediaQueryListEvent) => {
      systemPrefersDark = event.matches;
      if (settings.theme === "system") {
        syncEnvironment();
      }
    };

    mediaQuery.addEventListener("change", handleChange);
    return () => {
      mediaQuery.removeEventListener("change", handleChange);
    };
  }

  function reset(): void {
    settings = structuredClone(DEFAULT_APP_SETTINGS);
    modelQualityTier = readStoredQualityTier();
    hydrated = false;
    loading = false;
    error = null;
    systemPrefersDark = readSystemPrefersDark();
    syncEnvironment();
  }

  return {
    get settings(): AppSettings {
      return settings;
    },
    get hydrated(): boolean {
      return hydrated;
    },
    get loading(): boolean {
      return loading;
    },
    get error(): string | null {
      return error;
    },
    get theme(): ThemeMode {
      return settings.theme;
    },
    get locale(): AppLocale {
      return settings.locale;
    },
    get fontSize(): FontSize {
      return settings.font_size;
    },
    get executionProvider(): ExecutionProvider {
      return settings.execution_provider;
    },
    get maxConcurrentJobs(): number {
      return settings.max_concurrent_jobs;
    },
    get modelStorageDir(): string | null {
      return settings.model_storage_dir;
    },
    get activeRuntimes(): Record<string, string> {
      return settings.active_runtimes;
    },
    get runtimeUpdateChannel(): RuntimeChannel {
      return settings.runtime_update_channel;
    },
    get runtimeAutoUpdate(): boolean {
      return settings.runtime_auto_update;
    },
    get modelQualityTier(): ModelQualityTier {
      return modelQualityTier;
    },
    get resolvedTheme(): ResolvedTheme {
      return resolvedTheme;
    },
    get isDark(): boolean {
      return resolvedTheme === "dark";
    },
    hydrate,
    update,
    setTheme,
    setLocale: setUserLocale,
    setFontSize,
    setExecutionProvider,
    setModelStorageDir,
    setMaxConcurrentJobs,
    setRuntimeUpdateChannel,
    setRuntimeAutoUpdate,
    setModelQualityTier,
    syncFromBackend,
    bindSystemThemeListener,
    syncEnvironment,
    reset,
  };
}

export const settingsStore = createSettingsStore();
