import { invoke, isTauri } from "@tauri-apps/api/core";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import type {
  AppSettings,
  PartialAppSettings,
  ThemeMode,
} from "$lib/types/settings";
import { SUPPORTED_IMAGE_EXTENSIONS } from "$lib/types/workspace";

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

export interface PickFilesDialogOptions {
  multiple?: boolean;
  extensions?: readonly string[];
  defaultPath?: string;
}

/**
 * Opens the native OS file picker via `@tauri-apps/plugin-dialog` and returns
 * selected file paths (empty array when cancelled or outside Tauri runtime).
 */
export async function pickFilesDialog(
  options: PickFilesDialogOptions = {},
): Promise<string[]> {
  if (!isTauri()) {
    return [];
  }

  const extensions =
    options.extensions && options.extensions.length > 0
      ? [...options.extensions]
      : [...SUPPORTED_IMAGE_EXTENSIONS];

  const selected = await openDialog({
    directory: false,
    multiple: options.multiple ?? false,
    defaultPath: options.defaultPath,
    filters: [{ name: "Images", extensions }],
  });

  if (selected === null) {
    return [];
  }
  return Array.isArray(selected) ? selected : [selected];
}

/**
 * Opens the native OS folder picker via `@tauri-apps/plugin-dialog` and returns
 * the selected directory path (`null` when cancelled or outside Tauri runtime).
 */
export async function pickFolderDialog(
  defaultPath?: string,
): Promise<string | null> {
  if (!isTauri()) {
    return null;
  }

  const selected = await openDialog({
    directory: true,
    multiple: false,
    defaultPath,
  });

  if (typeof selected === "string" && selected.trim().length > 0) {
    return selected;
  }
  return null;
}

export interface FileDropHandlers {
  onEnter?: () => void;
  onLeave?: () => void;
  onDrop: (paths: string[]) => void;
}

/**
 * Subscribes to native Tauri webview drag-and-drop events.
 * Returns a no-op cleanup function outside the Tauri desktop runtime.
 */
export async function listenFileDrop(
  handlers: FileDropHandlers,
): Promise<UnlistenFn> {
  if (!isTauri()) {
    return () => {};
  }

  try {
    return await getCurrentWebview().onDragDropEvent((event) => {
      const payload = event.payload;
      if (payload.type === "enter" || payload.type === "over") {
        handlers.onEnter?.();
      } else if (payload.type === "leave") {
        handlers.onLeave?.();
      } else if (payload.type === "drop") {
        handlers.onDrop(payload.paths);
      }
    });
  } catch {
    return () => {};
  }
}
