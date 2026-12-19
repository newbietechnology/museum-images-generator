import { describe, expect, it } from "vitest";
import { DEFAULT_APP_SETTINGS } from "$lib/types/settings";
import {
  detectOsLocale,
  isAppLocale,
  isFontSize,
  isThemeMode,
  mergeAppSettings,
  parseStoredAppearance,
  resolveTheme,
} from "$lib/utils/appearance";

describe("appearance utilities", () => {
  it("resolves explicit and system theme modes accurately", () => {
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
  });

  it("detects Indonesian OS locale (id*) and defaults otherwise to en", () => {
    expect(detectOsLocale(["id-ID", "en-US"])).toBe("id");
    expect(detectOsLocale(["ID"])).toBe("id");
    expect(detectOsLocale(["fr-FR", "id_ID"])).toBe("id");
    expect(detectOsLocale(["en-US", "id-ID"])).toBe("en");
    expect(detectOsLocale(["ja-JP"])).toBe("en");
    expect(detectOsLocale([])).toBe("en");
    expect(detectOsLocale(undefined)).toBe("en");
  });

  it("validates theme, locale, and font-size type guards", () => {
    expect(isThemeMode("light")).toBe(true);
    expect(isThemeMode("dark")).toBe(true);
    expect(isThemeMode("system")).toBe(true);
    expect(isThemeMode("auto")).toBe(false);

    expect(isAppLocale("en")).toBe(true);
    expect(isAppLocale("id")).toBe(true);
    expect(isAppLocale("es")).toBe(false);

    expect(isFontSize("sm")).toBe(true);
    expect(isFontSize("md")).toBe(true);
    expect(isFontSize("lg")).toBe(true);
    expect(isFontSize("xl")).toBe(false);
  });

  it("merges partial settings without mutating the source snapshot", () => {
    const next = mergeAppSettings(DEFAULT_APP_SETTINGS, {
      theme: "dark",
      locale: "id",
      font_size: "lg",
      output: { filename_suffix: "_compressed" },
    });

    expect(next.theme).toBe("dark");
    expect(next.locale).toBe("id");
    expect(next.font_size).toBe("lg");
    expect(next.output.filename_suffix).toBe("_compressed");
    expect(next.output.conflict_policy).toBe("auto_rename");
    expect(DEFAULT_APP_SETTINGS.theme).toBe("system");
    expect(DEFAULT_APP_SETTINGS.output.filename_suffix).toBe("_processed");
  });

  it("parses valid cached browser appearance JSON and ignores invalid entries", () => {
    expect(
      parseStoredAppearance(
        JSON.stringify({ theme: "dark", locale: "id", font_size: "sm" }),
      ),
    ).toEqual({
      theme: "dark",
      locale: "id",
      font_size: "sm",
    });

    expect(
      parseStoredAppearance(
        JSON.stringify({ theme: "invalid", locale: "id", font_size: "huge" }),
      ),
    ).toEqual({ locale: "id" });

    expect(parseStoredAppearance("not-json")).toBeNull();
    expect(parseStoredAppearance(null)).toBeNull();
  });
});
