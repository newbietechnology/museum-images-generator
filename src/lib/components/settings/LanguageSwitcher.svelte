<script lang="ts">
  import { Languages } from "@lucide/svelte";
  import * as Select from "$lib/components/ui/select";
  import * as m from "$lib/paraglide/messages";
  import type { AppLocale } from "$lib/types/settings";
  import { isAppLocale } from "$lib/utils/appearance";
  import { cn } from "$lib/utils.js";

  interface Props {
    value: AppLocale;
    onChange: (value: AppLocale) => void;
    disabled?: boolean;
    id?: string;
    class?: string;
  }

  let {
    value,
    onChange,
    disabled = false,
    id,
    class: className,
  }: Props = $props();

  const options = $derived([
    { value: "en" as const, label: m.settings_language_en() },
    { value: "id" as const, label: m.settings_language_id() },
  ]);

  const selectedLabel = $derived(
    value === "id" ? m.settings_language_id() : m.settings_language_en(),
  );

  function handleValueChange(next: string): void {
    if (!disabled && isAppLocale(next) && next !== value) {
      onChange(next);
    }
  }
</script>

<Select.Root
  type="single"
  {value}
  {disabled}
  onValueChange={handleValueChange}
>
  <Select.Trigger
    {id}
    aria-label={m.settings_language_label()}
    class={cn(
      "h-11 w-full rounded-xl border border-border bg-card px-4 text-sm font-medium text-foreground hover:bg-accent/40",
      className,
    )}
  >
    <span class="flex items-center gap-2.5 truncate">
      <Languages class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      <span>{selectedLabel}</span>
    </span>
  </Select.Trigger>
  <Select.Content>
    {#each options as option (option.value)}
      <Select.Item value={option.value} label={option.label}>
        {option.label}
      </Select.Item>
    {/each}
  </Select.Content>
</Select.Root>
