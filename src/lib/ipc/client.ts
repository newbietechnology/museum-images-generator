import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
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
 * Clears cached temporary files under `$APPCACHE` and returns the total bytes freed.
 */
export async function clearCache(): Promise<number> {
  return invoke<number>("clear_cache");
}

function normalizeRevealTarget(rawPath: string): string {
  const trimmed = rawPath.trim();
  if (trimmed.length === 0) {
    throw new Error("Path to reveal must not be empty");
  }
  if (trimmed.includes("\0")) {
    throw new Error("Path to reveal contains an invalid null byte");
  }
  return trimmed;
}

/**
 * Reveals one or more saved output paths in the native OS file manager (Windows Explorer)
 * via `tauri-plugin-opener` (`opener:allow-reveal-item-in-dir`).
 */
export async function revealInExplorer(path: string | string[]): Promise<void> {
  const normalized = Array.isArray(path)
    ? path.map(normalizeRevealTarget)
    : normalizeRevealTarget(path);

  if (Array.isArray(normalized) && normalized.length === 0) {
    throw new Error("At least one path is required to reveal in Explorer");
  }

  if (!isTauri()) {
    return;
  }

  await revealItemInDir(normalized);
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
