<script lang="ts">
  import { TriangleAlert } from "@lucide/svelte";
  import * as Select from "$lib/components/ui/select";
  import * as m from "$lib/paraglide/messages";
  import {
    ALLOWED_ICO_SIZES,
    CONVERT_FORMATS,
    MAX_CONVERT_QUALITY,
    MIN_CONVERT_QUALITY,
    type ConvertOptions,
  } from "$lib/types/convert";
  import {
    CONVERT_FORMAT_LABELS,
    convertFormatSupportsAlpha,
    convertFormatSupportsLossless,
    convertFormatSupportsQuality,
    convertFormatSupportsStripMetadata,
    hexToRgb,
    isConvertFormat,
    normalizeIcoSizes,
    rgbToHex,
  } from "$lib/utils/convert";
  import { cn } from "$lib/utils.js";

  interface Props {
    options: ConvertOptions;
    disabled?: boolean;
    onOptionsChange: (patch: Partial<ConvertOptions>) => void;
    onToggleIcoSize: (size: number) => void;
  }

  let {
    options,
    disabled = false,
    onOptionsChange,
    onToggleIcoSize,
  }: Props = $props();

  const selectedFormatLabel = $derived(CONVERT_FORMAT_LABELS[options.format]);
  const qualitySupported = $derived(
    convertFormatSupportsQuality(options.format),
  );
  const losslessSupported = $derived(
    convertFormatSupportsLossless(options.format),
  );
  const stripMetadataSupported = $derived(
    convertFormatSupportsStripMetadata(options.format),
  );
  const alphaSupported = $derived(convertFormatSupportsAlpha(options.format));
  const isIcoTarget = $derived(options.format === "ico");
  const isWebpLossless = $derived(
    options.format === "webp" && options.lossless,
  );
  const activeIcoSizes = $derived(normalizeIcoSizes(options.ico_sizes));
  const fillHex = $derived(rgbToHex(options.alpha_fill_color));

  function handleFormatChange(next: string): void {
    if (disabled || !isConvertFormat(next)) {
      return;
    }
    onOptionsChange({ format: next });
  }

  function handleQualityInput(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    const parsed = Number.parseInt(target.value, 10);
    if (Number.isFinite(parsed)) {
      onOptionsChange({ quality: parsed });
    }
  }

  function handleLosslessChange(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onOptionsChange({ lossless: target.checked });
  }

  function handleStripMetadataChange(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onOptionsChange({ strip_metadata: target.checked });
  }

  function handleFillColorInput(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    const rgb = hexToRgb(target.value);
    if (rgb) {
      onOptionsChange({ alpha_fill_color: rgb });
    }
  }

  function handleKeepTreeChange(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onOptionsChange({ keep_folder_tree: target.checked });
  }
</script>

<div class="flex flex-col gap-4">
  <!-- Target format selector -->
  <div class="flex flex-col gap-1.5">
    <span class="text-xs font-semibold tracking-wide text-foreground uppercase">
      {m.tools_convert_format_label()}
    </span>
    <Select.Root
      type="single"
      value={options.format}
      {disabled}
      onValueChange={handleFormatChange}
    >
      <Select.Trigger
        aria-label={m.tools_convert_format_label()}
        class="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground"
      >
        <span class="truncate">{selectedFormatLabel}</span>
      </Select.Trigger>
      <Select.Content>
        {#each CONVERT_FORMATS as fmt (fmt)}
          <Select.Item value={fmt} label={CONVERT_FORMAT_LABELS[fmt]}>
            {CONVERT_FORMAT_LABELS[fmt]}
          </Select.Item>
        {/each}
      </Select.Content>
    </Select.Root>
  </div>

  <!-- Lossy quality slider (JPEG / WebP / AVIF) -->
  {#if qualitySupported}
    <div class="flex flex-col gap-2">
      <div class="flex items-center justify-between gap-2">
        <label
          for="convert-quality-slider"
          class="text-xs font-medium text-muted-foreground"
        >
          {m.tools_convert_quality_label()}
        </label>
        <span
          data-testid="convert-quality-value"
          class="text-xs font-semibold text-foreground tabular-nums"
        >
          {options.quality}%
        </span>
      </div>
      <input
        id="convert-quality-slider"
        type="range"
        min={MIN_CONVERT_QUALITY}
        max={MAX_CONVERT_QUALITY}
        step={1}
        value={options.quality}
        disabled={disabled || isWebpLossless}
        oninput={handleQualityInput}
        class="h-2 w-full cursor-pointer accent-primary disabled:cursor-not-allowed disabled:opacity-50"
      />
    </div>
  {/if}

  <!-- WebP lossless toggle -->
  {#if losslessSupported}
    <label
      class="flex cursor-pointer items-center justify-between gap-2 text-xs font-medium text-foreground"
    >
      <span>{m.tools_convert_lossless_label()}</span>
      <input
        type="checkbox"
        checked={options.lossless}
        {disabled}
        onchange={handleLosslessChange}
        class="size-4 accent-primary"
      />
    </label>
  {/if}

  <!-- EXIF metadata strip toggle (JPEG / PNG) -->
  {#if stripMetadataSupported}
    <label
      class="flex cursor-pointer items-center justify-between gap-2 text-xs font-medium text-foreground"
    >
      <span>{m.tools_convert_strip_exif_label()}</span>
      <input
        type="checkbox"
        checked={options.strip_metadata}
        {disabled}
        onchange={handleStripMetadataChange}
        class="size-4 accent-primary"
      />
    </label>
  {/if}

  <!-- Non-alpha target warning + fill color picker (JPEG / BMP) -->
  {#if !alphaSupported}
    <div class="flex flex-col gap-2.5">
      <div
        role="note"
        data-testid="convert-alpha-warning"
        class="flex items-start gap-2 rounded-lg border border-warning/30 bg-warning-subtle px-3 py-2 text-[11px] leading-snug text-warning-subtle-foreground"
      >
        <TriangleAlert
          class="mt-0.5 size-3.5 shrink-0"
          strokeWidth={1.75}
          aria-hidden="true"
        />
        <span>
          {m.tools_convert_alpha_warning({ format: selectedFormatLabel })}
        </span>
      </div>

      <div class="flex items-center justify-between gap-2">
        <label
          for="convert-alpha-fill"
          class="text-xs font-medium text-muted-foreground"
        >
          {m.tools_convert_fill_color_label()}
        </label>
        <div class="flex items-center gap-2">
          <input
            id="convert-alpha-fill"
            type="color"
            value={fillHex}
            {disabled}
            oninput={handleFillColorInput}
            class="size-7 cursor-pointer rounded border border-border bg-card p-0.5"
          />
          <span
            data-testid="convert-alpha-fill-hex"
            class="text-xs font-medium text-foreground uppercase tabular-nums"
          >
            {fillHex}
          </span>
        </div>
      </div>
    </div>
  {/if}

  <!-- Multi-resolution .ico size checkboxes -->
  {#if isIcoTarget}
    <div class="flex flex-col gap-2">
      <span class="text-xs font-medium text-muted-foreground">
        {m.tools_convert_ico_sizes_label()}
      </span>
      <div
        role="group"
        aria-label={m.tools_convert_ico_sizes_label()}
        data-testid="convert-ico-sizes-group"
        class="grid grid-cols-3 gap-1.5"
      >
        {#each ALLOWED_ICO_SIZES as size (size)}
          {@const isChecked = activeIcoSizes.includes(size)}
          {@const isLastSelected = isChecked && activeIcoSizes.length <= 1}
          <label
            class={cn(
              "flex items-center justify-center gap-1.5 rounded-md border px-2 py-1.5 text-xs font-medium transition-colors tabular-nums",
              isChecked
                ? "border-primary bg-primary/10 text-foreground"
                : "border-border bg-card text-muted-foreground hover:bg-accent",
              (disabled || isLastSelected) && "cursor-not-allowed opacity-70",
              !disabled && !isLastSelected && "cursor-pointer",
            )}
          >
            <input
              type="checkbox"
              checked={isChecked}
              disabled={disabled || isLastSelected}
              onchange={() => onToggleIcoSize(size)}
              class="size-3.5 accent-primary"
            />
            <span>{size}×{size}</span>
          </label>
        {/each}
      </div>
      <p class="text-[11px] text-muted-foreground">
        {m.tools_convert_ico_sizes_hint({ sizes: "16–256 px" })}
      </p>
    </div>
  {/if}

  <!-- Keep folder structure toggle -->
  <div class="flex flex-col gap-1">
    <label
      class="flex cursor-pointer items-center justify-between gap-2 text-xs font-medium text-foreground"
    >
      <span>{m.tools_convert_keep_tree_label()}</span>
      <input
        type="checkbox"
        checked={options.keep_folder_tree}
        {disabled}
        onchange={handleKeepTreeChange}
        class="size-4 accent-primary"
      />
    </label>
    <p class="text-[11px] text-muted-foreground">
      {m.tools_convert_keep_tree_hint()}
    </p>
  </div>
</div>
