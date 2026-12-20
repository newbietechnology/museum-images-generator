import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as m from "$lib/paraglide/messages";
import { deLocalizeUrl, getLocale, strategy } from "$lib/paraglide/runtime";
import { createSettingsStore } from "$lib/stores/settings.svelte";
import { DEFAULT_APP_SETTINGS, type AppSettings } from "$lib/types/settings";
import { mockInvoke, mockIsTauri } from "../../tauri-mocks";

const mockWindowSetTheme = vi.fn<
  (theme?: "light" | "dark" | null) => Promise<void>
>(() => Promise.resolve());

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    setTheme: mockWindowSetTheme,
  }),
}));

interface MockMediaQueryController {
  dispatchChange: (matches: boolean) => void;
}

function installMatchMediaMock(initialMatches: boolean): MockMediaQueryController {
  let matches = initialMatches;
  const listeners = new Set<(event: MediaQueryListEvent) => void>();

  const mediaQueryList = {
    get matches() {
      return matches;
    },
    media: "(prefers-color-scheme: dark)",
    onchange: null,
    addEventListener: vi.fn(
      (_event: string, listener: (event: MediaQueryListEvent) => void) => {
        listeners.add(listener);
      },
    ),
    removeEventListener: vi.fn(
      (_event: string, listener: (event: MediaQueryListEvent) => void) => {
        listeners.delete(listener);
      },
    ),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(() => true),
  };

  Object.defineProperty(window, "matchMedia", {
    writable: true,
    configurable: true,
    value: vi.fn(() => mediaQueryList),
  });

  return {
    dispatchChange(nextMatches: boolean) {
      matches = nextMatches;
      const event = {
        matches: nextMatches,
        media: mediaQueryList.media,
      } as MediaQueryListEvent;
      for (const listener of listeners) {
        listener(event);
      }
    },
  };
}

describe("settingsStore (Svelte 5 Runes)", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.classList.remove("dark");
    document.documentElement.removeAttribute("data-font-size");
    document.documentElement.lang = "en";
    mockWindowSetTheme.mockClear();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("hydrates from Tauri get_settings, syncs DOM + Paraglide + window theme, and reacts to system theme changes", async () => {
    const media = installMatchMediaMock(false);
    mockIsTauri.mockReturnValue(true);
    localStorage.setItem("mig:locale-initialized", "1");

    const backendSettings: AppSettings = {
      ...DEFAULT_APP_SETTINGS,
      theme: "system",
      locale: "id",
      font_size: "lg",
    };

    mockInvoke.mockImplementation((cmd) => {
      if (cmd === "get_settings") {
        return Promise.resolve(backendSettings);
      }
      return Promise.resolve(backendSettings);
    });

    const store = createSettingsStore();
    await store.hydrate();
    const cleanup = store.bindSystemThemeListener();

    expect(mockInvoke).toHaveBeenCalledWith("get_settings");
    expect(store.hydrated).toBe(true);
    expect(store.locale).toBe("id");
    expect(store.fontSize).toBe("lg");
    expect(store.resolvedTheme).toBe("light");
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    expect(document.documentElement.dataset.fontSize).toBe("lg");
    expect(document.documentElement.lang).toBe("id");
    expect(getLocale()).toBe("id");
    expect(mockWindowSetTheme).toHaveBeenCalledWith(null);

    media.dispatchChange(true);
    expect(store.resolvedTheme).toBe("dark");
    expect(document.documentElement.classList.contains("dark")).toBe(true);

    cleanup();
  });

  it("detects Indonesian OS locale on first launch and persists it once via update_settings", async () => {
    installMatchMediaMock(false);
    mockIsTauri.mockReturnValue(true);
    vi.spyOn(window.navigator, "languages", "get").mockReturnValue([
      "id-ID",
      "en-US",
    ]);

    const updatedSettings: AppSettings = {
      ...DEFAULT_APP_SETTINGS,
      locale: "id",
    };

    mockInvoke.mockImplementation((cmd) => {
      if (cmd === "get_settings") {
        return Promise.resolve(DEFAULT_APP_SETTINGS);
      }
      if (cmd === "update_settings") {
        return Promise.resolve(updatedSettings);
      }
      return Promise.resolve(undefined);
    });

    const store = createSettingsStore();
    await store.hydrate();

    expect(mockInvoke).toHaveBeenCalledWith("update_settings", {
      patch: { locale: "id" },
    });
    expect(store.locale).toBe("id");
    expect(getLocale()).toBe("id");
    expect(localStorage.getItem("mig:locale-initialized")).toBe("1");
  });

  it("persists theme, locale, and font_size updates and rolls back on IPC failure", async () => {
    installMatchMediaMock(false);
    mockIsTauri.mockReturnValue(true);
    localStorage.setItem("mig:locale-initialized", "1");

    let current: AppSettings = structuredClone(DEFAULT_APP_SETTINGS);
    mockInvoke.mockImplementation((cmd, args) => {
      if (cmd === "get_settings") {
        return Promise.resolve(current);
      }
      if (cmd === "update_settings") {
        const patch = (args as { patch: Partial<AppSettings> }).patch;
        current = { ...current, ...patch };
        return Promise.resolve(current);
      }
      return Promise.resolve(undefined);
    });

    const store = createSettingsStore();
    await store.hydrate();

    expect(await store.setTheme("dark")).toBe(true);
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(mockWindowSetTheme).toHaveBeenCalledWith("dark");

    expect(await store.setFontSize("sm")).toBe(true);
    expect(document.documentElement.dataset.fontSize).toBe("sm");

    expect(await store.setLocale("id")).toBe(true);
    expect(document.documentElement.lang).toBe("id");
    expect(getLocale()).toBe("id");

    // Simulate backend rejection and confirm optimistic state reverts cleanly.
    mockInvoke.mockRejectedValueOnce(new Error("disk read-only"));
    expect(await store.setTheme("light")).toBe(false);
    expect(store.theme).toBe("dark");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(store.error).toBe(m.errors_unknown_message());
  });

  it("persists browser fallback settings outside Tauri without calling invoke", async () => {
    installMatchMediaMock(false);
    mockIsTauri.mockReturnValue(false);

    const store = createSettingsStore();
    await store.hydrate();
    await store.setTheme("dark");
    await store.setLocale("id");
    await store.setFontSize("lg");

    expect(mockInvoke).not.toHaveBeenCalled();

    const reloaded = createSettingsStore();
    await reloaded.hydrate();

    expect(reloaded.theme).toBe("dark");
    expect(reloaded.locale).toBe("id");
    expect(reloaded.fontSize).toBe("lg");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(document.documentElement.dataset.fontSize).toBe("lg");
  });

  it("uses SPA Paraglide strategy without breaking existing route de-localization", async () => {
    installMatchMediaMock(false);
    mockIsTauri.mockReturnValue(false);

    expect(strategy).toEqual(["globalVariable", "localStorage", "baseLocale"]);
    expect(deLocalizeUrl("http://localhost:1420/").pathname).toBe("/");
    expect(deLocalizeUrl("http://localhost:1420/settings").pathname).toBe(
      "/settings",
    );
    expect(deLocalizeUrl("http://localhost:1420/compress").pathname).toBe(
      "/compress",
    );

    const store = createSettingsStore();
    await store.setLocale("id");
    expect(getLocale()).toBe("id");
    expect(deLocalizeUrl("http://localhost:1420/settings").pathname).toBe(
      "/settings",
    );
  });
});
