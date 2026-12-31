import paraglide from "@inlang/paraglide-js/eslint";
import tsParser from "@typescript-eslint/parser";
import ts from "typescript-eslint";

export default [
 {
  ignores: [
   "src/lib/paraglide/**",
   "node_modules/**",
   "src-tauri/target/**",
   "src-tauri/binaries/**",
   "build/**",
   ".svelte-kit/**",
  ],
 },
 {
  files: ["**/*.{js,jsx,mjs,cjs,ts,tsx,mts,cts}"],
  languageOptions: { parser: tsParser, parserOptions: { ecmaFeatures: { jsx: true } } },
  plugins: { "@typescript-eslint": ts.plugin, paraglide },
  rules: { "paraglide/no-dynamic-message-access": ["error",{"messageModuleDirectories":["paraglide"]}] },
 },
];
