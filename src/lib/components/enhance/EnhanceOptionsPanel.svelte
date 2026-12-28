<script lang="ts">
  import * as Select from "$lib/components/ui/select";
  import * as m from "$lib/paraglide/messages";
  import {
    MAX_UPSCALE_QUALITY,
    MIN_UPSCALE_QUALITY,
    UPSCALE_OUTPUT_FORMATS,
    type UpscaleFactor,
    type UpscaleOptions,
    type UpscaleOutputFormat,
    type UpscaleSizeGuardEvaluation,
  } from "$lib/types/enhance";
  import type { ModelInfo } from "$lib/types/ipc";
  import {
    UPSCALE_OUTPUT_FORMAT_LABELS,
    UPSCALE_SCALE_STEPS,
    formatUpscaleScaleLabel,
    upscaleFormatSupportsLossless,
    upscaleFormatSupportsQuality,
  } from "$lib/utils/enhance";
  import { isModelInstalled } from "$lib/utils/models";
  import { cn } from "$lib/utils.js";

  interface Props {
    options: UpscaleOptions;
    models: ModelInfo[];
    resolvedModelId: string;
    sizeGuard: UpscaleSizeGuardEvaluation;
    maxOutputDimension: number;
    isOutputCapExceeded: boolean;
    disabled?: boolean;
    onOptionsChange: (patch: Partial<UpscaleOptions>) => void;
  }

  let {
    options,
    models,
    resolvedModelId,
    sizeGuard,
    maxOutputDimension,
    isOutputCapExceeded,
    disabled = false,
    onOptionsChange,
  }: Props = $props();

  const scaleStepIndex = $derived(
    Math.max(0, UPSCALE_SCALE_STEPS.indexOf(options.scale)),
  );

  const selectedModel = $derived(
    models.find((entry) => entry.id === resolvedModelId),
  );

  const showQuality = $derived(
    upscaleFormatSupportsQuality(options.output_format),
  );

  const showLossless = $derived(
    upscaleFormatSupportsLossless(options.output_format),
  );

  const hasDimensions = $derived(
    sizeGuard.sourceWidth > 0 && sizeGuard.sourceHeight > 0,
  );

  function handleScaleSliderInput(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    const index = Number.parseInt(target.value, 10);
    const nextScale = UPSCALE_SCALE_STEPS[index];
    if (nextScale !== undefined) {
      onOptionsChange({ scale: nextScale });
    }
  }

  function handleScaleStepClick(scale: UpscaleFactor): void {
    if (disabled) {
      return;
    }
    onOptionsChange({ scale });
  }

  function handleModelChange(next: string): void {
    if (disabled || !next) {
      return;
    }
    const target = models.find((entry) => entry.id === next);
    if (!target || !isModelInstalled(target)) {
      return;
    }
    onOptionsChange({ model_id: next });
  }

  function handleFormatChange(format: UpscaleOutputFormat): void {
    if (disabled) {
      return;
    }
    onOptionsChange({ output_format: format });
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
</script>

<div class="flex flex-col gap-4">
  <!-- Scale Factor (2x / 4x / 6x / 8x / 10x) -->
  <div class="flex flex-col gap-2">
    <div class="flex items-center justify-between gap-2">
      <label
        for="enhance-scale-slider"
        class="text-xs font-semibold tracking-wide text-foreground uppercase"
      >
        {m.tools_enhance_scale_label()}
      </label>
      <div class="flex items-center gap-1.5">
        <span class="text-[11px] text-muted-foreground">
          {m.tools_enhance_scale_range_hint()}
        </span>
        <span
          data-testid="enhance-scale-badge"
          class="rounded-sm bg-muted px-2 py-0.5 text-xs font-semibold text-foreground tabular-nums"
        >
          {formatUpscaleScaleLabel(options.scale)}
        </span>
      </div>
    </div>

    <input
      id="enhance-scale-slider"
      type="range"
      min={0}
      max={UPSCALE_SCALE_STEPS.length - 1}
      step={1}
      value={scaleStepIndex}
      {disabled}
      aria-label={m.tools_enhance_scale_label()}
      aria-valuetext={formatUpscaleScaleLabel(options.scale)}
      oninput={handleScaleSliderInput}
      class="h-2 w-full cursor-pointer accent-primary disabled:cursor-not-allowed disabled:opacity-50"
    />

    <div
      role="group"
      aria-label={m.tools_enhance_scale_label()}
      class="grid grid-cols-5 gap-1"
    >
      {#each UPSCALE_SCALE_STEPS as step (step)}
        {@const active = options.scale === step}
        <button
          type="button"
          {disabled}
          aria-pressed={active}
          onclick={() => handleScaleStepClick(step)}
          class={cn(
            "rounded-md border px-1.5 py-1 text-center text-xs font-medium tabular-nums transition-colors",
            active
              ? "border-primary bg-primary text-primary-foreground"
              : "border-border bg-card text-muted-foreground hover:bg-accent hover:text-foreground",
            disabled && "cursor-not-allowed opacity-50",
          )}
        >
          {formatUpscaleScaleLabel(step)}
        </button>
      {/each}
    </div>
  </div>

  <!-- Upscale Model Picker -->
  <div class="flex flex-col gap-1.5">
    <span class="text-xs font-semibold tracking-wide text-foreground uppercase">
      {m.tools_enhance_model_label()}
    </span>
    <Select.Root
      type="single"
      value={resolvedModelId}
      disabled={disabled || models.length === 0}
      onValueChange={handleModelChange}
    >
      <Select.Trigger
        aria-label={m.tools_enhance_model_label()}
        class="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground"
      >
        <span class="truncate">
          {selectedModel ? selectedModel.name : resolvedModelId}
        </span>
      </Select.Trigger>
      <Select.Content>
        {#each models as model (model.id)}
          {@const installed = isModelInstalled(model)}
          <Select.Item
            value={model.id}
            label={model.name}
            disabled={!installed}
          >
            <div class="flex w-full items-center justify-between gap-2">
              <span class="truncate">{model.name}</span>
              {#if !installed}
                <span class="text-[11px] text-muted-foreground">
                  {m.tools_enhance_model_not_installed()}
                </span>
              {/if}
            </div>
          </Select.Item>
        {/each}
      </Select.Content>
    </Select.Root>
  </div>

  <!-- Output Format -->
  <div class="flex flex-col gap-2">
    <span class="text-xs font-semibold tracking-wide text-foreground uppercase">
      {m.tools_enhance_output_format_label()}
    </span>
    <div
      role="radiogroup"
      aria-label={m.tools_enhance_output_format_label()}
      class="grid grid-cols-3 gap-1.5 rounded-lg border border-border bg-muted/40 p-1"
    >
      {#each UPSCALE_OUTPUT_FORMATS as format (format)}
        {@const active = options.output_format === format}
        <button
          type="button"
          role="radio"
          aria-checked={active}
          {disabled}
          onclick={() => handleFormatChange(format)}
          class={cn(
            "rounded-md px-2 py-1.5 text-xs font-medium transition-colors",
            active
              ? "bg-card text-foreground shadow-xs"
              : "text-muted-foreground hover:text-foreground",
            disabled && "cursor-not-allowed opacity-50",
          )}
        >
          {UPSCALE_OUTPUT_FORMAT_LABELS[format]}
        </button>
      {/each}
    </div>

    {#if showLossless}
      <label class="flex cursor-pointer items-center gap-2 text-xs text-foreground">
        <input
          type="checkbox"
          checked={options.lossless}
          {disabled}
          onchange={handleLosslessChange}
          class="size-3.5 rounded border-input accent-primary"
        />
        <span>{m.tools_enhance_lossless_label()}</span>
      </label>
    {/if}

    {#if showQuality}
      <div class="flex flex-col gap-1">
        <div class="flex items-center justify-between text-xs">
          <label for="enhance-quality-slider" class="text-muted-foreground">
            {m.tools_enhance_quality_label()}
          </label>
          <span class="font-medium text-foreground tabular-nums">
            {options.quality}%
          </span>
        </div>
        <input
          id="enhance-quality-slider"
          type="range"
          min={MIN_UPSCALE_QUALITY}
          max={MAX_UPSCALE_QUALITY}
          step={1}
          value={options.quality}
          disabled={disabled || options.lossless}
          oninput={handleQualityInput}
          class="h-2 w-full cursor-pointer accent-primary disabled:cursor-not-allowed disabled:opacity-50"
        />
      </div>
    {/if}
  </div>

  <!-- Live Resolution & Tile Estimate Card -->
  {#if hasDimensions}
    <div
      data-testid="enhance-resolution-card"
      class={cn(
        "flex flex-col gap-1.5 rounded-lg border p-3",
        isOutputCapExceeded
          ? "border-destructive/40 bg-destructive-subtle text-destructive-subtle-foreground"
          : "border-border bg-muted/60 text-foreground",
      )}
    >
      <span
        class={cn(
          "text-[11px] font-medium",
          isOutputCapExceeded
            ? "text-destructive-subtle-foreground"
            : "text-muted-foreground",
        )}
      >
        {m.tools_enhance_resolution_label()}
      </span>
      <span class="text-xs font-semibold tabular-nums">
        {m.tools_enhance_resolution_arrow({
          srcWidth: sizeGuard.sourceWidth,
          srcHeight: sizeGuard.sourceHeight,
          outWidth: sizeGuard.outputWidth,
          outHeight: sizeGuard.outputHeight,
        })}
      </span>
      <span
        class={cn(
          "text-[11px] tabular-nums",
          isOutputCapExceeded
            ? "text-destructive-subtle-foreground"
            : "text-muted-foreground",
        )}
      >
        {m.tools_enhance_tiles_detail({ tiles: sizeGuard.estimatedTiles })}
      </span>

      {#if isOutputCapExceeded}
        <p
          role="alert"
          data-testid="enhance-output-cap-alert"
          class="mt-1 text-[11px] font-medium"
        >
          {m.tools_enhance_output_cap_error({
            width: sizeGuard.outputWidth,
            height: sizeGuard.outputHeight,
            max: maxOutputDimension,
            format: UPSCALE_OUTPUT_FORMAT_LABELS[options.output_format],
          })}
        </p>
      {/if}
    </div>
  {/if}
</div>
