<script lang="ts">
  import FontSizeSwitcher from "$lib/components/settings/FontSizeSwitcher.svelte";
  import LanguageSwitcher from "$lib/components/settings/LanguageSwitcher.svelte";
  import ThemeSwitcher from "$lib/components/settings/ThemeSwitcher.svelte";
  import * as Card from "$lib/components/ui/card";
  import * as m from "$lib/paraglide/messages";
  import type { AppLocale, FontSize, ThemeMode } from "$lib/types/settings";

  interface Props {
    locale: AppLocale;
    theme: ThemeMode;
    fontSize: FontSize;
    onLocaleChange: (locale: AppLocale) => void;
    onThemeChange: (theme: ThemeMode) => void;
    onFontSizeChange: (fontSize: FontSize) => void;
  }

  let {
    locale,
    theme,
    fontSize,
    onLocaleChange,
    onThemeChange,
    onFontSizeChange,
  }: Props = $props();
</script>

<section class="flex flex-col gap-5" aria-label={m.settings_tab_general()}>
  <Card.Root>
    <Card.Header>
      <Card.Title>
        <label for="settings-language-select">
          {m.settings_language_label()}
        </label>
      </Card.Title>
      <Card.Description>
        {m.settings_general_language_description()}
      </Card.Description>
    </Card.Header>
    <Card.Content>
      <LanguageSwitcher
        id="settings-language-select"
        value={locale}
        onChange={onLocaleChange}
      />
    </Card.Content>
  </Card.Root>

  <Card.Root>
    <Card.Header>
      <Card.Title>{m.settings_theme_label()}</Card.Title>
      <Card.Description>
        {m.settings_general_theme_description()}
      </Card.Description>
    </Card.Header>
    <Card.Content>
      <ThemeSwitcher value={theme} onChange={onThemeChange} />
    </Card.Content>
  </Card.Root>

  <Card.Root>
    <Card.Header>
      <Card.Title>
        <label for="settings-fontsize-select">
          {m.settings_fontsize_label()}
        </label>
      </Card.Title>
      <Card.Description>
        {m.settings_general_fontsize_description()}
      </Card.Description>
    </Card.Header>
    <Card.Content>
      <FontSizeSwitcher
        id="settings-fontsize-select"
        value={fontSize}
        onChange={onFontSizeChange}
      />
    </Card.Content>
  </Card.Root>
</section>
