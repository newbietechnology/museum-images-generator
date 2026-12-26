<script lang="ts">
  import {
    AlertTriangle,
    Check,
    Cpu,
    MemoryStick,
    RotateCcw,
  } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";
  import type { HardwareInfo } from "$lib/types/ipc";
  import {
    EXECUTION_PROVIDERS,
    MODEL_QUALITY_TIERS,
    type ExecutionProvider,
    type ModelQualityTier,
  } from "$lib/types/settings";
  import { cn } from "$lib/utils.js";
  import { formatGpuVendor, formatMemoryMb } from "$lib/utils/runtimes";

  interface Props {
    hardwareInfo: HardwareInfo | null;
    loading?: boolean;
    error?: string | null;
    executionProvider: ExecutionProvider;
    modelQualityTier: ModelQualityTier;
    onExecutionProviderChange: (provider: ExecutionProvider) => void;
    onModelQualityTierChange: (tier: ModelQualityTier) => void;
    onResetHardwareDefaults: () => void;
  }

  let {
    hardwareInfo,
    loading = false,
    error = null,
    executionProvider,
    modelQualityTier,
    onExecutionProviderChange,
    onModelQualityTierChange,
    onResetHardwareDefaults,
  }: Props = $props();

  const simdBadges = $derived.by(() => {
    if (!hardwareInfo) {
      return [];
    }
    const items: string[] = [];
    if (hardwareInfo.cpu.arch) {
      items.push(hardwareInfo.cpu.arch);
    }
    for (const flag of hardwareInfo.cpu.simdFeatures) {
      if (!items.includes(flag)) {
        items.push(flag);
      }
    }
    return items;
  });

  const ramDisplay = $derived(
    formatMemoryMb(hardwareInfo?.ramMb ?? hardwareInfo?.totalMemoryMb),
  );
  const vramDisplay = $derived(formatMemoryMb(hardwareInfo?.vramMb));

  function providerLabel(provider: ExecutionProvider): string {
    switch (provider) {
      case "auto":
        return m.settings_model_ep_auto();
      case "direct_ml":
        return m.settings_model_ep_directml();
      case "cpu":
        return m.settings_model_ep_cpu();
    }
  }

  function tierLabel(tier: ModelQualityTier): string {
    switch (tier) {
      case "eco":
        return m.settings_model_tier_eco();
      case "balanced":
        return m.settings_model_tier_balanced();
      case "ultra":
        return m.settings_model_tier_ultra();
    }
  }

  function tierDescription(tier: ModelQualityTier): string {
    switch (tier) {
      case "eco":
        return m.settings_model_tier_eco_description();
      case "balanced":
        return m.settings_model_tier_balanced_description();
      case "ultra":
        return m.settings_model_tier_ultra_description();
    }
  }
</script>

<section class="flex flex-col gap-6" aria-label={m.settings_tab_hardware()}>
  {#if error}
    <div
      role="alert"
      class="flex items-start gap-2 rounded-xl border border-destructive/30 bg-destructive-subtle px-4 py-3 text-sm font-medium text-destructive-subtle-foreground"
    >
      <AlertTriangle class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
      <span>{error}</span>
    </div>
  {/if}

  <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
    <div
      class="flex flex-col gap-3.5 rounded-xl border border-border bg-card px-5 py-4.5"
    >
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <Cpu class="size-4 text-muted-foreground" aria-hidden="true" />
          <h2 class="text-[15px] leading-5.5 font-semibold text-foreground">
            {m.settings_hardware_cpu_title()}
          </h2>
        </div>

        {#if hardwareInfo}
          {#if hardwareInfo.cpu.compatible}
            <span
              class="inline-flex items-center gap-1.5 rounded-full bg-success-subtle px-2.5 py-0.75 text-xs font-semibold text-success-subtle-foreground"
            >
              <Check class="size-3.25" aria-hidden="true" />
              <span>{m.settings_hardware_compatible_badge()}</span>
            </span>
          {:else}
            <span
              class="inline-flex items-center gap-1.5 rounded-full bg-destructive-subtle px-2.5 py-0.75 text-xs font-semibold text-destructive-subtle-foreground"
            >
              <AlertTriangle class="size-3.25" aria-hidden="true" />
              <span>{m.settings_hardware_incompatible_badge()}</span>
            </span>
          {/if}
        {/if}
      </div>

      {#if loading && !hardwareInfo}
        <p class="text-[13px] text-muted-foreground">
          {m.settings_hardware_loading()}
        </p>
      {:else if hardwareInfo}
        <div class="flex flex-col gap-2.5">
          <div class="flex items-center justify-between gap-3">
            <span class="text-[13px] font-medium text-muted-foreground">
              {m.settings_hardware_cpu_name_label()}
            </span>
            <span
              class="truncate text-right text-[13px] font-medium text-foreground"
              title={hardwareInfo.cpu.name}
            >
              {hardwareInfo.cpu.name}
            </span>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="text-[13px] font-medium text-muted-foreground">
              {m.settings_hardware_cpu_arch_label()}
            </span>
            <div class="flex flex-wrap items-center justify-end gap-1.5">
              {#each simdBadges as badge (badge)}
                <span
                  class="rounded-sm border border-border bg-muted px-2 py-0.5 text-[11px] font-semibold text-foreground"
                >
                  {badge}
                </span>
              {/each}
              {#if hardwareInfo.cpu.logicalCores > 0}
                <span class="text-xs text-muted-foreground">
                  {m.settings_hardware_cores_label({
                    cores: String(hardwareInfo.cpu.logicalCores),
                  })}
                </span>
              {/if}
            </div>
          </div>

          {#if !hardwareInfo.cpu.compatible}
            <p
              class="rounded-lg border border-warning/30 bg-warning-subtle px-3 py-2 text-xs text-warning-subtle-foreground"
            >
              {m.settings_hardware_incompatible_hint()}
            </p>
          {/if}
        </div>
      {:else}
        <p class="text-[13px] text-muted-foreground">
          {m.settings_hardware_unavailable()}
        </p>
      {/if}
    </div>

    <div
      class="flex flex-col gap-3.5 rounded-xl border border-border bg-card px-5 py-4.5"
    >
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2">
          <MemoryStick
            class="size-4 text-muted-foreground"
            aria-hidden="true"
          />
          <h2 class="text-[15px] leading-5.5 font-semibold text-foreground">
            {m.settings_hardware_memory_title()}
          </h2>
        </div>
        <span class="text-xs font-medium text-muted-foreground">
          {m.settings_hardware_memory_subtitle()}
        </span>
      </div>

      <div class="flex flex-col gap-2.5">
        <div class="flex items-center justify-between gap-3">
          <span class="text-[13px] font-medium text-muted-foreground">
            {m.settings_hardware_ram_label()}
          </span>
          <span class="text-sm font-semibold text-foreground">
            {ramDisplay}
          </span>
        </div>

        <div class="flex items-center justify-between gap-3">
          <span class="text-[13px] font-medium text-muted-foreground">
            {m.settings_hardware_vram_label()}
          </span>
          <span class="text-sm font-semibold text-foreground">
            {vramDisplay}
          </span>
        </div>
      </div>
    </div>
  </div>

  <div class="flex flex-col gap-2.5">
    <div class="flex items-center justify-between gap-3">
      <h2 class="text-base font-semibold text-foreground">
        {m.settings_hardware_gpus_title()}
      </h2>
      <Button
        type="button"
        variant="outline"
        size="sm"
        onclick={onResetHardwareDefaults}
        class="gap-1.5 text-xs text-muted-foreground hover:text-foreground"
      >
        <RotateCcw class="size-3.25" aria-hidden="true" />
        <span>{m.settings_hardware_reset_action()}</span>
      </Button>
    </div>

    <div
      class="flex flex-col gap-3.5 rounded-xl border border-border bg-card px-5 py-4.5"
    >
      {#if hardwareInfo && hardwareInfo.gpus.length > 0}
        <p class="text-[13px] font-medium text-foreground">
          {m.settings_hardware_gpu_count_summary({
            count: String(hardwareInfo.gpus.length),
          })}
        </p>

        <div class="flex flex-col gap-2.5">
          {#each hardwareInfo.gpus as gpu, index (`${gpu.name}-${index}`)}
            <div
              class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-muted px-4 py-3.5"
            >
              <div class="flex min-w-0 flex-col gap-0.5">
                <span class="truncate text-sm font-semibold text-foreground">
                  {gpu.name}
                </span>
                <span class="text-xs text-muted-foreground">
                  {m.settings_hardware_gpu_vram_detail({
                    vram: formatMemoryMb(gpu.vramMb),
                  })}
                  · {formatGpuVendor(gpu.vendor)}
                </span>
              </div>

              <span
                class={cn(
                  "rounded-full px-2.5 py-0.5 text-xs font-semibold",
                  gpu.hardwareAccelerated
                    ? "bg-success-subtle text-success-subtle-foreground"
                    : "bg-background text-muted-foreground border border-border",
                )}
              >
                {gpu.hardwareAccelerated
                  ? m.settings_hardware_gpu_accelerated_badge()
                  : m.settings_hardware_gpu_software_badge()}
              </span>
            </div>
          {/each}
        </div>
      {:else if hardwareInfo}
        <p class="text-[13px] text-muted-foreground">
          {m.settings_hardware_gpu_none()}
        </p>
      {:else}
        <p class="text-[13px] text-muted-foreground">
          {loading
            ? m.settings_hardware_loading()
            : m.settings_hardware_unavailable()}
        </p>
      {/if}

      <div
        class="flex flex-wrap items-center justify-between gap-3 border-t border-border pt-3.5"
      >
        <div class="flex flex-col gap-0.5">
          <div class="flex flex-wrap items-center gap-2">
            <span class="text-[13px] font-medium text-foreground">
              {m.settings_model_ep_label()}
            </span>
            <span class="text-xs text-muted-foreground">
              {m.settings_hardware_ep_fallback_hint()}
            </span>
          </div>
          <p class="text-xs text-muted-foreground">
            {m.settings_model_ep_description()}
          </p>
        </div>

        <div
          role="radiogroup"
          aria-label={m.settings_model_ep_label()}
          class="flex flex-wrap items-center gap-1.5"
        >
          {#each EXECUTION_PROVIDERS as provider (provider)}
            {@const selected = executionProvider === provider}
            <button
              type="button"
              role="radio"
              aria-checked={selected}
              onclick={() => {
                if (!selected) {
                  onExecutionProviderChange(provider);
                }
              }}
              class={cn(
                "cursor-pointer rounded-md border px-3 py-1.25 text-xs transition-colors outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50",
                selected
                  ? "border-info bg-info-subtle font-semibold text-info-subtle-foreground"
                  : "border-border bg-background font-medium text-muted-foreground hover:border-foreground/30 hover:text-foreground",
              )}
            >
              {providerLabel(provider)}
            </button>
          {/each}
        </div>
      </div>
    </div>
  </div>

  <div class="flex flex-col gap-2.5">
    <h2 class="text-base font-semibold text-foreground">
      {m.settings_hardware_performance_title()}
    </h2>

    <div
      class="flex flex-col gap-3.5 rounded-xl border border-border bg-card px-5 py-4.5"
    >
      <div class="flex flex-col gap-0.5">
        <span class="text-sm font-semibold text-foreground">
          {m.settings_model_tier_label()}
        </span>
        <span class="text-xs text-muted-foreground">
          {m.settings_model_tier_description()}
        </span>
      </div>

      <div
        role="radiogroup"
        aria-label={m.settings_model_tier_label()}
        class="flex flex-col gap-2.5"
      >
        {#each MODEL_QUALITY_TIERS as tier (tier)}
          {@const selected = modelQualityTier === tier}
          <button
            type="button"
            role="radio"
            aria-checked={selected}
            onclick={() => {
              if (!selected) {
                onModelQualityTierChange(tier);
              }
            }}
            class={cn(
              "flex w-full cursor-pointer items-start gap-3 rounded-lg border px-3.5 py-3 text-left transition-colors outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50",
              selected
                ? "border-info bg-info-subtle"
                : "border-border bg-background hover:border-foreground/30",
            )}
          >
            <span
              class={cn(
                "mt-0.5 flex size-4.5 shrink-0 items-center justify-center rounded-full border-2",
                selected
                  ? "border-info bg-info"
                  : "border-border bg-background",
              )}
              aria-hidden="true"
            >
              {#if selected}
                <span class="size-1.5 rounded-full bg-background"></span>
              {/if}
            </span>

            <span class="flex flex-1 flex-col gap-0.5">
              <span class="flex flex-wrap items-center gap-2">
                <span
                  class={cn(
                    "text-sm text-foreground",
                    selected ? "font-semibold" : "font-medium",
                  )}
                >
                  {tierLabel(tier)}
                </span>
                {#if tier === "balanced"}
                  <span
                    class="rounded-full bg-info px-2 py-px text-[11px] font-semibold text-primary-foreground"
                  >
                    {m.settings_hardware_ep_recommended_badge()}
                  </span>
                {/if}
              </span>
              <span
                class={cn(
                  "text-xs",
                  selected
                    ? "text-info-subtle-foreground"
                    : "text-muted-foreground",
                )}
              >
                {tierDescription(tier)}
              </span>
            </span>
          </button>
        {/each}
      </div>
    </div>
  </div>
</section>

