<script lang="ts">
  import { Image as ImageIcon, X } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Select from "$lib/components/ui/select";
  import * as m from "$lib/paraglide/messages";
  import type { ModelInfo } from "$lib/types/ipc";
  import {
    MAX_EDGE_FEATHER_PX,
    REMOVE_BG_SOLID_PRESETS,
    type RemoveBgBackgroundModeKind,
    type RemoveBgOptions,
  } from "$lib/types/removeBg";
  import { getBasename } from "$lib/utils/files";
  import { isModelInstalled } from "$lib/utils/models";
  import {
    DEFAULT_ALPHA_FILL_COLOR,
    rgbToHex,
  } from "$lib/utils/removeBg";
  import { cn } from "$lib/utils.js";

  interface Props {
    options: RemoveBgOptions;
    models: ModelInfo[];
    resolvedModelId: string;
    isBatchMode?: boolean;
    disabled?: boolean;
    onOptionsChange: (patch: Partial<RemoveBgOptions>) => void;
    onBackgroundModeChange: (mode: RemoveBgBackgroundModeKind) => void;
    onSolidColorChange: (hex: string) => void;
    onPickCustomImage: () => void | Promise<void>;
  }

  let {
    options,
    models,
    resolvedModelId,
    isBatchMode = false,
    disabled = false,
    onOptionsChange,
    onBackgroundModeChange,
    onSolidColorChange,
    onPickCustomImage,
  }: Props = $props();

  const isSolidColorMode = $derived(options.background.mode === "solid_color");
  const isCustomImageMode = $derived(options.background.mode === "custom_image");

  const solidColorHex = $derived(
    options.background.mode === "solid_color"
      ? rgbToHex(options.background.color)
      : rgbToHex(DEFAULT_ALPHA_FILL_COLOR),
  );

  const customImagePath = $derived(
    options.background.mode === "custom_image" ? options.background.path : "",
  );

  const selectedModel = $derived(
    models.find((entry) => entry.id === resolvedModelId),
  );

  const backgroundModes = $derived<
    Array<{ id: RemoveBgBackgroundModeKind; label: string }>
  >([
    { id: "transparent", label: m.tools_remove_bg_mode_transparent() },
    { id: "solid_color", label: m.tools_remove_bg_mode_solid() },
    { id: "custom_image", label: m.tools_remove_bg_mode_image() },
  ]);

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

  function handleFeatherInput(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    const parsed = Number.parseInt(target.value, 10);
    if (Number.isFinite(parsed)) {
      onOptionsChange({ edge_feather_px: parsed });
    }
  }

  function handleDecontaminateChange(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onOptionsChange({ edge_decontaminate: target.checked });
  }

  function handlePreserveFolderChange(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onOptionsChange({ preserve_folder_structure: target.checked });
  }

  function handleColorInput(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onSolidColorChange(target.value);
  }
</script>

<div class="flex flex-col gap-4">
  <!-- Segmentation model picker -->
  <div class="flex flex-col gap-1.5">
    <span class="text-xs font-semibold tracking-wide text-foreground uppercase">
      {m.tools_remove_bg_model_label()}
    </span>
    <Select.Root
      type="single"
      value={resolvedModelId}
      disabled={disabled || models.length === 0}
      onValueChange={handleModelChange}
    >
      <Select.Trigger
        aria-label={m.tools_remove_bg_model_label()}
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
                  {m.tools_remove_bg_model_not_installed()}
                </span>
              {/if}
            </div>
          </Select.Item>
        {/each}
      </Select.Content>
    </Select.Root>
  </div>

  <!-- Output background mode picker -->
  <div class="flex flex-col gap-2">
    <span class="text-xs font-semibold tracking-wide text-foreground uppercase">
      {m.tools_remove_bg_output_label()}
    </span>

    <div
      role="radiogroup"
      aria-label={m.tools_remove_bg_output_label()}
      class="grid grid-cols-3 gap-1.5 rounded-lg border border-border bg-muted/40 p-1"
    >
      {#each backgroundModes as item (item.id)}
        {@const active = options.background.mode === item.id}
        <button
          type="button"
          role="radio"
          aria-checked={active}
          {disabled}
          onclick={() => onBackgroundModeChange(item.id)}
          class={cn(
            "rounded-md px-2 py-1.5 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50",
            active
              ? "bg-card text-foreground shadow-xs"
              : "text-muted-foreground hover:text-foreground",
          )}
        >
          {item.label}
        </button>
      {/each}
    </div>

    {#if isSolidColorMode}
      <div
        data-testid="remove-bg-solid-color-controls"
        class="flex flex-col gap-2 rounded-md border border-border bg-muted/20 p-2.5"
      >
        <div class="flex items-center justify-between gap-2">
          <label
            for="remove-bg-solid-color-input"
            class="text-xs font-medium text-muted-foreground"
          >
            {m.tools_remove_bg_solid_color_label()}
          </label>
          <div class="flex items-center gap-2">
            <input
              id="remove-bg-solid-color-input"
              type="color"
              value={solidColorHex}
              {disabled}
              oninput={handleColorInput}
              class="h-6 w-8 cursor-pointer rounded border border-input bg-transparent p-0.5 disabled:cursor-not-allowed disabled:opacity-50"
            />
            <span class="font-mono text-xs text-foreground">
              {solidColorHex}
            </span>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-1.5">
          {#each REMOVE_BG_SOLID_PRESETS as preset (preset)}
            {@const isSelected = solidColorHex.toUpperCase() === preset}
            <button
              type="button"
              {disabled}
              aria-label={preset}
              aria-pressed={isSelected}
              onclick={() => onSolidColorChange(preset)}
              style:background-color={preset}
              class={cn(
                "size-6 rounded-full border transition-transform hover:scale-105 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring",
                isSelected
                  ? "border-primary ring-2 ring-primary/40"
                  : "border-border",
              )}
            ></button>
          {/each}
        </div>
      </div>
    {:else if isCustomImageMode}
      <div
        data-testid="remove-bg-custom-image-controls"
        class="flex flex-col gap-2 rounded-md border border-border bg-muted/20 p-2.5"
      >
        {#if customImagePath}
          <div class="flex items-center justify-between gap-2 text-xs">
            <div class="flex min-w-0 items-center gap-1.5">
              <ImageIcon
                class="size-3.5 shrink-0 text-muted-foreground"
                strokeWidth={1.75}
                aria-hidden="true"
              />
              <span class="truncate font-medium text-foreground">
                {getBasename(customImagePath)}
              </span>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              {disabled}
              aria-label={m.common_action_close()}
              onclick={() =>
                onOptionsChange({
                  background: { mode: "custom_image", path: "" },
                })}
              class="size-6"
            >
              <X class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
            </Button>
          </div>
        {/if}

        <Button
          type="button"
          variant="outline"
          size="sm"
          {disabled}
          onclick={() => void onPickCustomImage()}
          class="w-full justify-center gap-1.5"
        >
          <ImageIcon class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
          <span>
            {customImagePath
              ? m.tools_remove_bg_change_bg_image()
              : m.tools_remove_bg_pick_bg_image()}
          </span>
        </Button>

        {#if !customImagePath}
          <p class="text-[11px] text-muted-foreground">
            {m.tools_remove_bg_custom_image_hint()}
          </p>
        {/if}
      </div>
    {/if}
  </div>

  <!-- Edge refinement (FR-RB-04) -->
  <div class="flex flex-col gap-3 border-t border-border pt-3">
    <div class="flex flex-col gap-2">
      <div class="flex items-center justify-between gap-2">
        <label
          for="remove-bg-feather-slider"
          class="text-xs font-medium text-muted-foreground"
        >
          {m.tools_remove_bg_edge_feather_label()}
        </label>
        <span
          data-testid="remove-bg-feather-value"
          class="text-xs font-semibold text-foreground tabular-nums"
        >
          {options.edge_feather_px} px
        </span>
      </div>
      <input
        id="remove-bg-feather-slider"
        type="range"
        min={0}
        max={MAX_EDGE_FEATHER_PX}
        step={1}
        value={options.edge_feather_px}
        {disabled}
        oninput={handleFeatherInput}
        class="h-2 w-full cursor-pointer accent-primary disabled:cursor-not-allowed disabled:opacity-50"
      />
    </div>

    <label
      class="flex cursor-pointer items-center justify-between gap-2 text-xs font-medium text-foreground"
    >
      <span>{m.tools_remove_bg_decontaminate_label()}</span>
      <input
        type="checkbox"
        checked={options.edge_decontaminate}
        {disabled}
        onchange={handleDecontaminateChange}
        class="size-4 accent-primary"
      />
    </label>

    {#if isBatchMode}
      <label
        class="flex cursor-pointer items-center justify-between gap-2 text-xs font-medium text-foreground"
      >
        <span>{m.tools_remove_bg_preserve_folder_label()}</span>
        <input
          type="checkbox"
          checked={options.preserve_folder_structure}
          {disabled}
          onchange={handlePreserveFolderChange}
          class="size-4 accent-primary"
        />
      </label>
    {/if}
  </div>
</div>
