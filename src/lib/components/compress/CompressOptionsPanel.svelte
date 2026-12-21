<script lang="ts">
  import * as Select from "$lib/components/ui/select";
  import * as m from "$lib/paraglide/messages";
  import {
    BALANCED_DEFAULT_QUALITY,
    MAX_COMPRESS_QUALITY,
    MIN_COMPRESS_QUALITY,
    type CompressFormat,
    type CompressOptions,
    type CompressPreset,
  } from "$lib/types/compress";
  import {
    formatSupportsLossless,
    hexToRgb,
    rgbToHex,
  } from "$lib/utils/compress";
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

  const formats: { value: CompressFormat; label: () => string }[] = [
    { value: "auto", label: () => m.tools_compress_format_auto() },
    { value: "jpeg", label: () => "JPEG" },
    { value: "png", label: () => "PNG" },
    { value: "webp", label: () => "WebP" },
    { value: "avif", label: () => "AVIF" },
  ];

  const effectiveQuality = $derived(
    options.quality ?? BALANCED_DEFAULT_QUALITY,
  );
  const isLossless = $derived(Boolean(options.lossless));
  const losslessSupported = $derived(formatSupportsLossless(options.format));
  const selectedFormatLabel = $derived(
    formats.find((entry) => entry.value === options.format)?.label() ??
      m.tools_compress_format_auto(),
  );
  const fillHex = $derived(rgbToHex(options.alpha_fill_color));

  function handleFormatChange(next: string): void {
    if (disabled) {
      return;
    }
    if (
      next === "auto" ||
      next === "jpeg" ||
      next === "png" ||
      next === "webp" ||
      next === "avif"
    ) {
      onOptionsChange({ format: next });
    }
  }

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

  function handleLosslessChange(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onOptionsChange({
      preset: target.checked ? "lossless" : "custom",
      lossless: target.checked,
      quality: target.checked ? MAX_COMPRESS_QUALITY : effectiveQuality,
    });
  }

  function handleStripExifChange(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onOptionsChange({ strip_metadata: target.checked });
  }

  function handleKeepOriginalChange(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onOptionsChange({ keep_original_if_smaller: target.checked });
  }

  function handleFillColorInput(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    const rgb = hexToRgb(target.value);
    if (rgb) {
      onOptionsChange({ alpha_fill_color: rgb });
    }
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
        <button
          type="button"
          {disabled}
          aria-pressed={active}
          onclick={() => onPresetChange(preset.value)}
          class={cn(
            "rounded-md border px-2 py-2 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50",
            active
              ? "border-primary bg-primary text-primary-foreground"
              : "border-border bg-card text-card-foreground hover:bg-accent",
          )}
        >
          {preset.label()}
        </button>
      {/each}
    </div>
  </div>

  <!-- Target format -->
  <div class="flex flex-col gap-1.5">
    <span class="text-xs font-medium text-muted-foreground">
      {m.tools_compress_format_label()}
    </span>
    <Select.Root
      type="single"
      value={options.format}
      {disabled}
      onValueChange={handleFormatChange}
    >
      <Select.Trigger
        aria-label={m.tools_compress_format_label()}
        class="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground"
      >
        <span class="truncate">{selectedFormatLabel}</span>
      </Select.Trigger>
      <Select.Content>
        {#each formats as fmt (fmt.value)}
          <Select.Item value={fmt.value} label={fmt.label()}>
            {fmt.label()}
          </Select.Item>
        {/each}
      </Select.Content>
    </Select.Root>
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
        class="text-xs font-semibold text-foreground tabular-nums"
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
      disabled={disabled || isLossless}
      oninput={handleQualityInput}
      class="h-2 w-full cursor-pointer accent-primary disabled:cursor-not-allowed disabled:opacity-50"
    />
  </div>

  <!-- Lossless toggle -->
  <div class="flex flex-col gap-1">
    <label
      class="flex cursor-pointer items-center justify-between gap-2 text-xs font-medium text-foreground"
    >
      <span>{m.tools_compress_lossless_label()}</span>
      <input
        type="checkbox"
        checked={isLossless}
        disabled={disabled || !losslessSupported}
        onchange={handleLosslessChange}
        class="size-4 accent-primary"
      />
    </label>
    {#if !losslessSupported}
      <p class="text-[11px] text-muted-foreground">
        {m.tools_compress_lossless_unsupported_hint()}
      </p>
    {/if}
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

  <!-- Keep original if smaller toggle -->
  <label
    class="flex cursor-pointer items-center justify-between gap-2 text-xs font-medium text-foreground"
  >
    <span>{m.tools_compress_keep_original_label()}</span>
    <input
      type="checkbox"
      checked={options.keep_original_if_smaller}
      {disabled}
      onchange={handleKeepOriginalChange}
      class="size-4 accent-primary"
    />
  </label>

  <!-- JPEG alpha fill color -->
  {#if options.format === "jpeg"}
    <div class="flex items-center justify-between gap-2">
      <label
        for="compress-alpha-fill"
        class="text-xs font-medium text-muted-foreground"
      >
        {m.tools_convert_fill_color_label()}
      </label>
      <div class="flex items-center gap-2">
        <input
          id="compress-alpha-fill"
          type="color"
          value={fillHex}
          {disabled}
          oninput={handleFillColorInput}
          class="size-7 cursor-pointer rounded border border-border bg-card p-0.5"
        />
        <span class="text-xs font-medium text-foreground uppercase tabular-nums">
          {fillHex}
        </span>
      </div>
    </div>
  {/if}
</div>
