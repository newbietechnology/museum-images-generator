<script lang="ts">
  import { Monitor, Moon, Sun } from "@lucide/svelte";
  import * as m from "$lib/paraglide/messages";
  import type { ThemeMode } from "$lib/types/settings";
  import { cn } from "$lib/utils.js";

  interface Props {
    value: ThemeMode;
    onChange: (value: ThemeMode) => void;
    variant?: "cards" | "compact";
    disabled?: boolean;
    class?: string;
  }

  let {
    value,
    onChange,
    variant = "cards",
    disabled = false,
    class: className,
  }: Props = $props();

  const options = $derived([
    { value: "light" as const, label: m.settings_theme_light(), icon: Sun },
    { value: "dark" as const, label: m.settings_theme_dark(), icon: Moon },
    { value: "system" as const, label: m.settings_theme_system(), icon: Monitor },
  ]);

  function handleSelect(next: ThemeMode): void {
    if (disabled || next === value) {
      return;
    }
    onChange(next);
  }
</script>

<div
  role="radiogroup"
  aria-label={m.settings_theme_label()}
  class={cn(
    variant === "cards"
      ? "grid w-full grid-cols-1 gap-4 sm:grid-cols-3"
      : "inline-flex items-center gap-1 rounded-xl border border-border bg-muted/60 p-1",
    className,
  )}
>
  {#each options as option (option.value)}
    {@const selected = value === option.value}
    {@const Icon = option.icon}
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      {disabled}
      onclick={() => handleSelect(option.value)}
      class={cn(
        "cursor-pointer transition-colors outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:pointer-events-none disabled:opacity-50",
        variant === "cards"
          ? cn(
              "flex min-h-28 flex-col items-center justify-center gap-3 rounded-xl border px-4 py-5 text-center text-sm font-medium",
              selected
                ? "border-primary bg-accent text-foreground shadow-xs ring-1 ring-primary/20"
                : "border-border bg-card text-muted-foreground hover:border-foreground/30 hover:bg-accent/50 hover:text-foreground",
            )
          : cn(
              "inline-flex items-center justify-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium",
              selected
                ? "bg-background text-foreground shadow-xs"
                : "text-muted-foreground hover:text-foreground",
            ),
      )}
    >
      <Icon
        class={cn(variant === "cards" ? "size-7" : "size-3.5")}
        aria-hidden="true"
      />
      <span>{option.label}</span>
    </button>
  {/each}
</div>
