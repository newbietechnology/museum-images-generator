import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  AppSettings,
  PartialAppSettings,
  ThemeMode,
} from "$lib/types/settings";

/**
 * Returns `true` when running inside the Tauri desktop runtime.
 */
export function isTauriRuntime(): boolean {
  return isTauri();
}

/**
 * Loads persisted application settings from `$APPCONFIG/settings.json`.
 */
export async function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("get_settings");
}

/**
 * Applies and atomically persists a partial settings patch on the Rust backend.
 */
export async function updateSettings(
  patch: PartialAppSettings,
): Promise<AppSettings> {
  return invoke<AppSettings>("update_settings", { patch });
}

/**
 * Synchronizes the native Tauri window chrome theme when supported.
 * Passes `null` for `"system"` so the OS preference controls window chrome.
 */
export async function syncWindowTheme(theme: ThemeMode): Promise<void> {
  if (!isTauri()) {
    return;
  }

  try {
    await getCurrentWindow().setTheme(theme === "system" ? null : theme);
  } catch {
    // Non-fatal: window chrome theme sync may be unavailable in some environments.
  }
}
