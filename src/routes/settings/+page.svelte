<script lang="ts">
  import { resolve } from "$app/paths";
  import { ArrowLeft, SlidersHorizontal } from "@lucide/svelte";
  import FontSizeSwitcher from "$lib/components/settings/FontSizeSwitcher.svelte";
  import LanguageSwitcher from "$lib/components/settings/LanguageSwitcher.svelte";
  import ThemeSwitcher from "$lib/components/settings/ThemeSwitcher.svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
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
    <header class="flex flex-wrap items-center justify-between gap-4 border-b border-border pb-5">
      <div class="flex items-center gap-3.5">
        <div
          class="flex size-12 items-center justify-center rounded-xl border border-tool-yellow-border bg-tool-yellow-bg text-tool-green-fg"
          aria-hidden="true"
        >
          <SlidersHorizontal class="size-6" />
        </div>
        <div class="flex flex-col gap-0.5">
          <h1 class="text-2xl font-bold tracking-tight">
            {m.settings_page_title()}
          </h1>
          <p class="text-sm text-muted-foreground">
            {m.settings_tab_general()}
          </p>
        </div>
      </div>

      <Button variant="outline" href={resolve("/")} class="gap-2">
        <ArrowLeft class="size-4" aria-hidden="true" />
        <span>{m.common_nav_back_home()}</span>
      </Button>
    </header>

    <section class="flex flex-col gap-5" aria-label={m.settings_tab_general()}>
      <Card.Root>
        <Card.Header>
          <Card.Title>
            <label for="settings-language-select">
              {m.settings_language_label()}
            </label>
          </Card.Title>
        </Card.Header>
        <Card.Content>
          <LanguageSwitcher
            id="settings-language-select"
            value={settingsStore.locale}
            onChange={handleLocaleChange}
          />
        </Card.Content>
      </Card.Root>

      <Card.Root>
        <Card.Header>
          <Card.Title>{m.settings_theme_label()}</Card.Title>
        </Card.Header>
        <Card.Content>
          <ThemeSwitcher
            value={settingsStore.theme}
            onChange={handleThemeChange}
          />
        </Card.Content>
      </Card.Root>

      <Card.Root>
        <Card.Header>
          <Card.Title>
            <label for="settings-fontsize-select">
              {m.settings_fontsize_label()}
            </label>
          </Card.Title>
        </Card.Header>
        <Card.Content>
          <FontSizeSwitcher
            id="settings-fontsize-select"
            value={settingsStore.fontSize}
            onChange={handleFontSizeChange}
          />
        </Card.Content>
      </Card.Root>
    </section>
  </div>
</main>
