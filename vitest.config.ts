import fs from "node:fs";
import path from "node:path";
import { paraglideVitePlugin } from "@inlang/paraglide-js";
import { sveltekit } from "@sveltejs/kit/vite";
import { svelteTesting } from "@testing-library/svelte/vite";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";

function createLucideDirectImportPlugin(): Plugin {
  const iconIndexPath = path.resolve(
    import.meta.dirname,
    "node_modules/@lucide/svelte/dist/icons/index.js",
  );
  const iconMap = new Map<string, string>();

  if (fs.existsSync(iconIndexPath)) {
    const content = fs.readFileSync(iconIndexPath, "utf8");
    const exportPattern =
      /export\s*\{\s*default\s+as\s+(\w+)\s*\}\s*from\s*'\.\/([^']+)\.svelte'/g;
    for (const match of content.matchAll(exportPattern)) {
      const exportName = match[1];
      const fileStem = match[2];
      if (exportName && fileStem) {
        iconMap.set(exportName, `@lucide/svelte/icons/${fileStem}`);
      }
    }
  }

  return {
    name: "vitest-lucide-direct-imports",
    enforce: "pre",
    transform(code, id) {
      if (id.includes("node_modules") || !code.includes("@lucide/svelte")) {
        return null;
      }

      const barrelImportPattern =
        /import\s*\{([^}]+)\}\s*from\s*["']@lucide\/svelte["'];?/g;

      let transformed = false;
      const nextCode = code.replace(
        barrelImportPattern,
        (fullMatch, specifiersBlock: string) => {
          const directImports: string[] = [];
          const remainingSpecifiers: string[] = [];

          for (const rawSpec of specifiersBlock.split(",")) {
            const spec = rawSpec.trim();
            if (!spec) {
              continue;
            }
            if (spec.startsWith("type ")) {
              remainingSpecifiers.push(spec);
              continue;
            }

            const [importedRaw, aliasRaw] = spec
              .split(/\s+as\s+/)
              .map((part) => part.trim());
            const directPath = importedRaw ? iconMap.get(importedRaw) : undefined;
            if (directPath) {
              const localName = aliasRaw || importedRaw;
              directImports.push(`import ${localName} from "${directPath}";`);
            } else {
              remainingSpecifiers.push(spec);
            }
          }

          if (directImports.length === 0) {
            return fullMatch;
          }

          transformed = true;
          if (remainingSpecifiers.length > 0) {
            directImports.push(
              `import { ${remainingSpecifiers.join(", ")} } from "@lucide/svelte";`,
            );
          }
          return directImports.join("\n");
        },
      );

      return transformed ? { code: nextCode, map: null } : null;
    },
  };
}

export default defineConfig({
  plugins: [
    createLucideDirectImportPlugin(),
    sveltekit(),
    paraglideVitePlugin({
      project: "./project.inlang",
      outdir: "./src/lib/paraglide",
      strategy: ["globalVariable", "localStorage", "baseLocale"],
      emitTsDeclarations: true,
    }),
    svelteTesting(),
  ],
  test: {
    environment: "jsdom",
    setupFiles: ["./src/tests/setup.ts"],
    include: ["src/tests/**/*.{test,spec}.{ts,js}"],
    clearMocks: true,
  },
});
