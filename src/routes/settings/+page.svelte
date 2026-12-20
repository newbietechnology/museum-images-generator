<script lang="ts">
  import SettingsGeneralTab from "$lib/components/settings/SettingsGeneralTab.svelte";
  import SettingsHeader from "$lib/components/settings/SettingsHeader.svelte";
  import * as m from "$lib/paraglide/messages";
  import { settingsStore } from "$lib/stores";
  import type { AppLocale, FontSize, ThemeMode } from "$lib/types/settings";

  function handleLocaleChange(locale: AppLocale): void {
    void settingsStore.setLocale(locale);
  }

  function handleThemeChange(theme: ThemeMode): void {
    void settingsStore.setTheme(theme);
  }

  function handleFontSizeChange(fontSize: FontSize): void {
    void settingsStore.setFontSize(fontSize);
  }
</script>

<svelte:head>
  <title>{m.settings_page_title()}</title>
</svelte:head>

<main class="min-h-screen bg-background text-foreground">
  <div class="mx-auto flex w-full max-w-4xl flex-col gap-6 px-4 py-6 sm:px-6">
    <SettingsHeader />

    <SettingsGeneralTab
      locale={settingsStore.locale}
      theme={settingsStore.theme}
      fontSize={settingsStore.fontSize}
      onLocaleChange={handleLocaleChange}
      onThemeChange={handleThemeChange}
      onFontSizeChange={handleFontSizeChange}
    />
  </div>
</main>
