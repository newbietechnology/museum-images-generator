<script lang="ts">
  import * as m from "$lib/paraglide/messages";
  import {
    BALANCED_DEFAULT_QUALITY,
    MAX_COMPRESS_QUALITY,
    MIN_COMPRESS_QUALITY,
    type CompressOptions,
    type CompressPreset,
  } from "$lib/types/compress";
  import { cn } from "$lib/utils.js";

  interface Props {
    options: CompressOptions;
    disabled?: boolean;
    onPresetChange: (preset: CompressPreset) => void;
    onOptionsChange: (patch: Partial<CompressOptions>) => void;
  }

  let {
    options,
    disabled = false,
    onPresetChange,
    onOptionsChange,
  }: Props = $props();

  const presets: { value: CompressPreset; label: () => string }[] = [
    { value: "balanced", label: () => m.tools_compress_preset_balanced() },
    { value: "max_compression", label: () => m.tools_compress_preset_max() },
    { value: "lossless", label: () => m.tools_compress_preset_lossless() },
  ];

  const effectiveQuality = $derived(
    options.quality ?? BALANCED_DEFAULT_QUALITY,
  );
  const isLossless = $derived(
    options.preset === "lossless" || Boolean(options.lossless),
  );
  const isQualityDisabled = $derived(disabled || isLossless);

  function handleQualityInput(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    const parsed = Number.parseInt(target.value, 10);
    if (Number.isFinite(parsed)) {
      onOptionsChange({
        preset: "custom",
        quality: parsed,
        lossless: false,
      });
    }
  }

  function handleStripExifChange(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onOptionsChange({ strip_metadata: target.checked });
  }
</script>

<div class="flex flex-col gap-4">
  <!-- Preset selector -->
  <div class="flex flex-col gap-2">
    <span class="text-xs font-semibold tracking-wide text-foreground uppercase">
      {m.tools_compress_preset_label()}
    </span>
    <div
      role="group"
      aria-label={m.tools_compress_preset_label()}
      class="grid grid-cols-3 gap-1.5"
    >
      {#each presets as preset (preset.value)}
        {@const active = options.preset === preset.value}
        {@const label = preset.label()}
        <button
          type="button"
          {disabled}
          aria-pressed={active}
          title={label}
          onclick={() => onPresetChange(preset.value)}
          class={cn(
            "min-w-0 truncate rounded-md border px-2 py-2 text-xs font-medium whitespace-nowrap transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50",
            active
              ? "border-primary bg-primary text-primary-foreground"
              : "border-border bg-card text-card-foreground hover:bg-accent",
          )}
        >
          {label}
        </button>
      {/each}
    </div>
  </div>

  <!-- Quality slider -->
  <div class="flex flex-col gap-2">
    <div class="flex items-center justify-between gap-2">
      <label
        for="compress-quality-slider"
        class="text-xs font-medium text-muted-foreground"
      >
        {m.tools_compress_quality_label()}
      </label>
      <span
        data-testid="compress-quality-value"
        class={cn(
          "text-xs font-semibold tabular-nums",
          isQualityDisabled ? "text-muted-foreground" : "text-foreground",
        )}
      >
        {effectiveQuality}%
      </span>
    </div>
    <input
      id="compress-quality-slider"
      type="range"
      min={MIN_COMPRESS_QUALITY}
      max={MAX_COMPRESS_QUALITY}
      step={1}
      value={effectiveQuality}
      disabled={isQualityDisabled}
      oninput={handleQualityInput}
      class="h-2 w-full cursor-pointer accent-primary disabled:cursor-not-allowed disabled:opacity-50"
    />
  </div>

  <!-- Strip EXIF toggle -->
  <label
    class="flex cursor-pointer items-center justify-between gap-2 text-xs font-medium text-foreground"
  >
    <span>{m.tools_compress_strip_exif_label()}</span>
    <input
      type="checkbox"
      checked={options.strip_metadata}
      {disabled}
      onchange={handleStripExifChange}
      class="size-4 accent-primary"
    />
  </label>
</div>
