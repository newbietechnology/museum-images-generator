<script lang="ts">
  import type { Snippet } from "svelte";
  import { FolderOpen, X } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Select from "$lib/components/ui/select";
  import { Separator } from "$lib/components/ui/separator";
  import { pickFolderDialog } from "$lib/ipc/client";
  import * as m from "$lib/paraglide/messages";
  import type { OutputConfig } from "$lib/types/settings";
  import { getBasename } from "$lib/utils/files";
  import { cn } from "$lib/utils.js";

  interface Props {
    outputConfig: OutputConfig;
    onOutputConfigChange: (next: OutputConfig) => void;
    disabled?: boolean;
    showOutputSettings?: boolean;
    processLabel?: string;
    onProcess?: () => void;
    children?: Snippet;
    footer?: Snippet;
    class?: string;
  }

  let {
    outputConfig,
    onOutputConfigChange,
    disabled = false,
    showOutputSettings = true,
    processLabel,
    onProcess,
    children,
    footer,
    class: className,
  }: Props = $props();

  const resolvedProcessLabel = $derived(
    processLabel ?? m.common_action_process(),
  );

  const folderDisplayLabel = $derived(
    outputConfig.default_output_dir
      ? getBasename(outputConfig.default_output_dir) ||
          outputConfig.default_output_dir
      : m.common_output_folder_same(),
  );

  const conflictLabel = $derived(
    outputConfig.conflict_policy === "overwrite"
      ? m.common_output_conflict_overwrite()
      : m.common_output_conflict_rename(),
  );

  async function handleChooseFolder(): Promise<void> {
    if (disabled) {
      return;
    }
    const chosen = await pickFolderDialog(
      outputConfig.default_output_dir ?? undefined,
    );
    if (chosen) {
      onOutputConfigChange({
        ...outputConfig,
        default_output_dir: chosen,
      });
    }
  }

  function handleResetFolder(): void {
    if (disabled) {
      return;
    }
    onOutputConfigChange({
      ...outputConfig,
      default_output_dir: null,
    });
  }

  function handleSuffixInput(event: Event): void {
    const target = event.currentTarget as HTMLInputElement;
    onOutputConfigChange({
      ...outputConfig,
      filename_suffix: target.value,
    });
  }

  function handleConflictChange(next: string): void {
    if (disabled) {
      return;
    }
    if (next === "auto_rename" || next === "overwrite") {
      onOutputConfigChange({
        ...outputConfig,
        conflict_policy: next,
      });
    }
  }
</script>

<div
  class={cn(
    "flex h-full w-full min-h-0 flex-col bg-sidebar text-sidebar-foreground",
    className,
  )}
>
  <div class="flex flex-1 flex-col gap-5 overflow-y-auto p-4">
    {#if children}
      <div class="flex flex-col gap-4">
        {@render children()}
      </div>
    {/if}

    {#if children && showOutputSettings}
      <Separator />
    {/if}

    {#if showOutputSettings}
      <section
        aria-label={m.common_output_section_title()}
        class="flex flex-col gap-3.5"
      >
        <h2 class="text-xs font-semibold tracking-wide text-foreground uppercase">
          {m.common_output_section_title()}
        </h2>

        <div class="flex flex-col gap-1.5">
          <span class="text-xs font-medium text-muted-foreground">
            {m.common_output_folder_label()}
          </span>
          <div class="flex items-center gap-1.5">
            <Button
              type="button"
              variant="outline"
              size="sm"
              {disabled}
              title={outputConfig.default_output_dir ??
                m.common_output_folder_same()}
              onclick={() => void handleChooseFolder()}
              class="min-w-0 flex-1 justify-start gap-2 bg-card font-normal"
            >
              <FolderOpen
                class="size-3.5 shrink-0 text-muted-foreground"
                strokeWidth={1.75}
                aria-hidden="true"
              />
              <span class="truncate">{folderDisplayLabel}</span>
            </Button>

            {#if outputConfig.default_output_dir}
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                {disabled}
                aria-label={m.common_action_reset()}
                title={m.common_output_folder_same()}
                onclick={handleResetFolder}
              >
                <X class="size-3.5" strokeWidth={1.75} aria-hidden="true" />
              </Button>
            {/if}
          </div>
        </div>

        <div class="flex flex-col gap-1.5">
          <label
            for="workspace-output-suffix"
            class="text-xs font-medium text-muted-foreground"
          >
            {m.common_output_suffix_label()}
          </label>
          <input
            id="workspace-output-suffix"
            type="text"
            value={outputConfig.filename_suffix}
            {disabled}
            oninput={handleSuffixInput}
            class="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground outline-none transition-colors focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/40 disabled:cursor-not-allowed disabled:opacity-50"
          />
        </div>

        <div class="flex flex-col gap-1.5">
          <span class="text-xs font-medium text-muted-foreground">
            {m.common_output_conflict_label()}
          </span>
          <Select.Root
            type="single"
            value={outputConfig.conflict_policy === "overwrite"
              ? "overwrite"
              : "auto_rename"}
            {disabled}
            onValueChange={handleConflictChange}
          >
            <Select.Trigger
              aria-label={m.common_output_conflict_label()}
              class="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground"
            >
              <span class="truncate">{conflictLabel}</span>
            </Select.Trigger>
            <Select.Content>
              <Select.Item
                value="auto_rename"
                label={m.common_output_conflict_rename()}
              >
                {m.common_output_conflict_rename()}
              </Select.Item>
              <Select.Item
                value="overwrite"
                label={m.common_output_conflict_overwrite()}
              >
                {m.common_output_conflict_overwrite()}
              </Select.Item>
            </Select.Content>
          </Select.Root>
        </div>
      </section>
    {/if}
  </div>

  <div class="flex shrink-0 flex-col gap-2 border-t border-border p-4">
    {#if footer}
      {@render footer()}
    {:else}
      <Button
        type="button"
        variant="default"
        class="w-full"
        {disabled}
        onclick={onProcess}
      >
        {resolvedProcessLabel}
      </Button>
    {/if}
  </div>
</div>
