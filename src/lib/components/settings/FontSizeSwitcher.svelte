<script lang="ts">
  import { Type } from "@lucide/svelte";
  import * as Select from "$lib/components/ui/select";
  import * as m from "$lib/paraglide/messages";
  import type { FontSize } from "$lib/types/settings";
  import { isFontSize } from "$lib/utils/appearance";
  import { cn } from "$lib/utils.js";

  interface Props {
    value: FontSize;
    onChange: (value: FontSize) => void;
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
    { value: "sm" as const, label: m.settings_fontsize_sm() },
    { value: "md" as const, label: m.settings_fontsize_md() },
    { value: "lg" as const, label: m.settings_fontsize_lg() },
  ]);

  const selectedLabel = $derived(
    value === "sm"
      ? m.settings_fontsize_sm()
      : value === "lg"
        ? m.settings_fontsize_lg()
        : m.settings_fontsize_md(),
  );

  function handleValueChange(next: string): void {
    if (!disabled && isFontSize(next) && next !== value) {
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
    aria-label={m.settings_fontsize_label()}
    class={cn(
      "h-11 w-full rounded-xl border border-border bg-card px-4 text-sm font-medium text-foreground hover:bg-accent/40",
      className,
    )}
  >
    <span class="flex items-center gap-2.5 truncate">
      <Type class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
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
