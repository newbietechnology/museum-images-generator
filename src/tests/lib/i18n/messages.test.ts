import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import * as m from "$lib/paraglide/messages";
import { baseLocale, locales } from "$lib/paraglide/runtime";

interface InlangSettings {
  baseLocale: string;
  locales: string[];
  "plugin.inlang.messageFormat": {
    pathPattern: string[];
  };
}

type MessageCatalog = Record<string, string>;

const REPO_ROOT = path.resolve(import.meta.dirname, "../../../..");
const NAMESPACES = ["home", "settings", "common", "tools", "errors"] as const;
const KEY_FORMAT = /^[a-z][a-z0-9_]*$/;
const PLACEHOLDER_PATTERN = /\{([a-zA-Z0-9_]+)\}/g;

function readJsonFile<T>(relativePath: string): T {
  const fullPath = path.join(REPO_ROOT, relativePath);
  return JSON.parse(fs.readFileSync(fullPath, "utf8")) as T;
}

function extractPlaceholders(value: string): string[] {
  const params = new Set<string>();
  for (const match of value.matchAll(PLACEHOLDER_PATTERN)) {
    const param = match[1];
    if (param) {
      params.add(param);
    }
  }
  return [...params].sort();
}

describe("Paraglide project configuration", () => {
  it("configures en/id locales and all five message namespaces", () => {
    const settings = readJsonFile<InlangSettings>(
      "project.inlang/settings.json",
    );

    expect(settings.baseLocale).toBe("en");
    expect(settings.locales).toEqual(["en", "id"]);
    expect(settings["plugin.inlang.messageFormat"].pathPattern).toEqual([
      "./languages/{locale}/home.json",
      "./languages/{locale}/settings.json",
      "./languages/{locale}/common.json",
      "./languages/{locale}/tools.json",
      "./languages/{locale}/errors.json",
    ]);
  });
});

describe("Bilingual message catalog parity (en & id)", () => {
  for (const namespace of NAMESPACES) {
    it(`maintains 100% key, naming, and placeholder parity for ${namespace}.json`, () => {
      const enCatalog = readJsonFile<MessageCatalog>(
        `languages/en/${namespace}.json`,
      );
      const idCatalog = readJsonFile<MessageCatalog>(
        `languages/id/${namespace}.json`,
      );

      expect(enCatalog.$schema).toBe(
        "https://inlang.com/schema/inlang-message-format",
      );
      expect(idCatalog.$schema).toBe(
        "https://inlang.com/schema/inlang-message-format",
      );

      const enKeys = Object.keys(enCatalog)
        .filter((key) => key !== "$schema")
        .sort();
      const idKeys = Object.keys(idCatalog)
        .filter((key) => key !== "$schema")
        .sort();

      expect(enKeys.length).toBeGreaterThan(0);
      expect(idKeys).toEqual(enKeys);

      for (const key of enKeys) {
        expect(key).toMatch(KEY_FORMAT);
        expect(key.startsWith(`${namespace}_`)).toBe(true);

        const enValue = enCatalog[key] ?? "";
        const idValue = idCatalog[key] ?? "";
        expect(enValue.trim().length).toBeGreaterThan(0);
        expect(idValue.trim().length).toBeGreaterThan(0);

        expect(extractPlaceholders(idValue)).toEqual(
          extractPlaceholders(enValue),
        );
      }
    });
  }
});

describe("Compiled Paraglide runtime & messages", () => {
  it("exports en as baseLocale and [en, id] as active locales", () => {
    expect(baseLocale).toBe("en");
    expect([...locales]).toEqual(["en", "id"]);
  });

  it("renders static and parameterized messages across all five namespaces in en and id", () => {
    expect(m.home_tool_erase_title({}, { locale: "en" })).toBe("Erase Object");
    expect(m.home_tool_erase_title({}, { locale: "id" })).toBe("Hapus Objek");

    expect(
      m.common_state_model_required_body(
        { model: "BiRefNet-lite", size: "176 MB" },
        { locale: "en" },
      ),
    ).toBe("Download BiRefNet-lite (176 MB) once to run this tool 100% offline.");
    expect(
      m.common_state_model_required_body(
        { model: "BiRefNet-lite", size: "176 MB" },
        { locale: "id" },
      ),
    ).toBe(
      "Unduh BiRefNet-lite (176 MB) sekali untuk menjalankan fitur ini 100% offline.",
    );

    expect(
      m.tools_compress_saved_summary(
        { percent: "91", before: "4.2 MB", after: "380 KB" },
        { locale: "en" },
      ),
    ).toBe("Saved 91% (4.2 MB → 380 KB)");
    expect(
      m.tools_compress_saved_summary(
        { percent: "91", before: "4.2 MB", after: "380 KB" },
        { locale: "id" },
      ),
    ).toBe("Hemat 91% (4.2 MB → 380 KB)");

    expect(
      m.settings_model_status_downloading({ percent: "45" }, { locale: "en" }),
    ).toBe("Downloading (45%)");
    expect(
      m.settings_model_status_downloading({ percent: "45" }, { locale: "id" }),
    ).toBe("Mengunduh (45%)");

    expect(
      m.errors_disk_space_message({ neededMb: "512" }, { locale: "en" }),
    ).toBe("Not enough free disk space. At least 512 MB is required.");
    expect(
      m.errors_disk_space_message({ neededMb: "512" }, { locale: "id" }),
    ).toBe(
      "Ruang penyimpanan tidak mencukupi. Diperlukan minimal 512 MB ruang kosong.",
    );
  });
});
