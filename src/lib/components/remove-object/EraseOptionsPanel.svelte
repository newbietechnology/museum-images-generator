<script lang="ts">
  import RefreshCwIcon from "@lucide/svelte/icons/refresh-cw";
  import TriangleAlertIcon from "@lucide/svelte/icons/triangle-alert";
  import { Button } from "$lib/components/ui/button/index.js";
  import * as Select from "$lib/components/ui/select";
  import * as m from "$lib/paraglide/messages";
  import {
    ERASE_OUTPUT_FORMATS,
    LAMA_MODEL_ID,
    LARGE_MASK_WARNING_RATIO,
    MAX_ERASE_QUALITY,
    MIN_ERASE_QUALITY,
    type EraseOptions,
    type EraseOutputFormat,
  } from "$lib/types/erase";
  import type { ModelInfo } from "$lib/types/ipc";
  import { cn } from "$lib/utils.js";
  import {
    ERASE_OUTPUT_FORMAT_LABELS,
    eraseFormatSupportsLossless,
    eraseFormatSupportsQuality,
  } from "$lib/utils/maskEditor";
  import { isModelInstalled } from "$lib/utils/models";

  interface Props {
    options: EraseOptions;
    models: ModelInfo[];
    resolvedModelId: string;
    passIndex: number;
    maskCoverage: number;
    isLamaInstalled: boolean;
    disabled?: boolean;
    onOptionsChange: (patch: Partial<EraseOptions>) => void;
    onSwitchToLama: () => void;
    onChangeImage: () => void;
  }

  let {
    options,
    models,
    resolvedModelId,
    passIndex,
    maskCoverage,
    isLamaInstalled,
    disabled = false,
    onOptionsChange,
    onSwitchToLama,
    onChangeImage,
  }: Props = $props();

  const selectedModel = $derived(
    models.find((entry) => entry.id === resolvedModelId),
  );
  const isLamaSelected = $derived(
    resolvedModelId.toLowerCase().includes(LAMA_MODEL_ID),
  );
  const showLargeMaskWarning = $derived(
    !isLamaSelected && maskCoverage > LARGE_MASK_WARNING_RATIO,
  );
  const coveragePercent = $derived(Math.round(maskCoverage * 100));
  const showQuality = $derived(
    eraseFormatSupportsQuality(options.output_format),
  );
  const showLossless = $derived(
    eraseFormatSupportsLossless(options.output_format),
  );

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

  function handleFormatChange(format: EraseOutputFormat): void {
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
  <!-- Pass badge & Change Image -->
  <div class="flex items-center justify-between gap-2">
    <span
      data-testid="erase-pass-badge"
      class="rounded-full border border-border bg-muted px-2.5 py-0.5 text-xs font-medium text-foreground tabular-nums"
    >
      {passIndex === 0
        ? m.tools_erase_original_badge()
        : m.tools_erase_pass_badge({ count: passIndex })}
    </span>

    <Button
      type="button"
      variant="outline"
      size="sm"
      {disabled}
      onclick={onChangeImage}
    >
      <RefreshCwIcon class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
      <span>{m.tools_erase_change_image_action()}</span>
    </Button>
  </div>

  <!-- Inpainting Model -->
  <div class="flex flex-col gap-1.5">
    <span class="text-xs font-semibold tracking-wide text-foreground uppercase">
      {m.tools_erase_model_label()}
    </span>

    <Select.Root
      type="single"
      value={resolvedModelId}
      disabled={disabled || models.length === 0}
      onValueChange={handleModelChange}
    >
      <Select.Trigger
        aria-label={m.tools_erase_model_label()}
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
                  {m.tools_erase_model_not_installed()}
                </span>
              {/if}
            </div>
          </Select.Item>
        {/each}
      </Select.Content>
    </Select.Root>
  </div>

  <!-- Tip or Large-Mask Warning (> 50% on MI-GAN) -->
  {#if showLargeMaskWarning}
    <div
      role="status"
      data-testid="erase-large-mask-warning"
      class="flex flex-col gap-2 rounded-lg border border-warning/40 bg-warning-subtle p-3 text-xs text-warning-subtle-foreground"
    >
      <div class="flex items-start gap-2">
        <TriangleAlertIcon
          class="mt-0.5 size-4 shrink-0"
          strokeWidth={1.75}
          aria-hidden="true"
        />
        <span>
          {m.tools_erase_large_mask_warning({ percent: coveragePercent })}
        </span>
      </div>
      {#if isLamaInstalled}
        <Button
          type="button"
          variant="outline"
          size="sm"
          {disabled}
          onclick={onSwitchToLama}
          class="w-full justify-center"
        >
          {m.tools_erase_switch_lama_action()}
        </Button>
      {/if}
    </div>
  {:else}
    <div
      class="flex flex-col gap-1 rounded-lg border border-border bg-muted p-3 text-xs leading-relaxed text-muted-foreground"
    >
      <p>{m.tools_erase_tip_text()}</p>
      <p>{m.tools_erase_large_mask_hint()}</p>
    </div>
  {/if}

  <!-- Output Format -->
  <div class="flex flex-col gap-2">
    <span class="text-xs font-semibold tracking-wide text-foreground uppercase">
      {m.tools_erase_format_label()}
    </span>

    <div
      role="group"
      aria-label={m.tools_erase_format_label()}
      class="grid grid-cols-3 gap-1 rounded-lg bg-muted p-1"
    >
      {#each ERASE_OUTPUT_FORMATS as format (format)}
        {@const active = options.output_format === format}
        <button
          type="button"
          aria-pressed={active}
          {disabled}
          onclick={() => handleFormatChange(format)}
          class={cn(
            "rounded-md px-2 py-1.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-50",
            active
              ? "bg-card font-semibold text-foreground shadow-xs"
              : "text-muted-foreground hover:text-foreground",
          )}
        >
          {ERASE_OUTPUT_FORMAT_LABELS[format]}
        </button>
      {/each}
    </div>

    {#if showLossless}
      <label
        class="flex cursor-pointer items-center justify-between gap-2 rounded-md border border-border bg-card px-3 py-2 text-xs text-foreground"
      >
        <span>{m.tools_erase_lossless_label()}</span>
        <input
          type="checkbox"
          checked={options.lossless}
          {disabled}
          onchange={handleLosslessChange}
          class="size-4 accent-primary"
        />
      </label>
    {/if}

    {#if showQuality && !(showLossless && options.lossless)}
      <div class="flex flex-col gap-1.5">
        <div class="flex items-center justify-between text-xs">
          <label for="erase-quality-slider" class="text-muted-foreground">
            {m.tools_erase_quality_label()}
          </label>
          <span class="font-medium text-foreground tabular-nums">
            {options.quality}%
          </span>
        </div>
        <input
          id="erase-quality-slider"
          type="range"
          min={MIN_ERASE_QUALITY}
          max={MAX_ERASE_QUALITY}
          value={options.quality}
          {disabled}
          oninput={handleQualityInput}
          class="h-1.5 w-full cursor-pointer accent-primary disabled:cursor-not-allowed disabled:opacity-50"
        />
      </div>
    {/if}
  </div>
</div>
