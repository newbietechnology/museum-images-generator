<script lang="ts">
  import TriangleAlertIcon from "@lucide/svelte/icons/triangle-alert";
  import { Button } from "$lib/components/ui/button/index.js";
  import * as Dialog from "$lib/components/ui/dialog/index.js";
  import * as m from "$lib/paraglide/messages";
  import type { UpscaleFactor } from "$lib/types/enhance";
  import { evaluateUpscaleSizeGuard } from "$lib/utils/enhance";

  interface Props {
    open?: boolean;
    sourceWidth: number;
    sourceHeight: number;
    scale: UpscaleFactor;
    onConfirm: () => void;
    onCancel: () => void;
    onSwitchTo2x?: () => void;
  }

  let {
    open = $bindable(false),
    sourceWidth,
    sourceHeight,
    scale,
    onConfirm,
    onCancel,
    onSwitchTo2x,
  }: Props = $props();

  const guard = $derived(
    evaluateUpscaleSizeGuard(sourceWidth, sourceHeight, scale),
  );

  let closingFromAction = false;

  function closeWithAction(action: () => void): void {
    closingFromAction = true;
    open = false;
    action();
    closingFromAction = false;
  }

  function handleOpenChange(nextOpen: boolean): void {
    open = nextOpen;
    if (!nextOpen && !closingFromAction) {
      onCancel();
    }
  }
</script>

<Dialog.Root bind:open onOpenChange={handleOpenChange}>
  <Dialog.Content>
    <Dialog.Header>
      <div class="flex items-start gap-3">
        <div
          class="bg-warning-subtle text-warning-subtle-foreground flex size-9 shrink-0 items-center justify-center rounded-lg"
          aria-hidden="true"
        >
          <TriangleAlertIcon class="size-5" />
        </div>
        <div class="flex flex-col gap-1">
          <Dialog.Title>{m.tools_enhance_size_guard_title()}</Dialog.Title>
          <Dialog.Description>
            {m.tools_enhance_size_guard_body({
              width: guard.outputWidth,
              height: guard.outputHeight,
            })}
          </Dialog.Description>
        </div>
      </div>
    </Dialog.Header>

    <div
      class="border-border bg-muted/60 flex flex-col gap-2 rounded-lg border p-3"
    >
      <div class="grid grid-cols-2 gap-3">
        <div class="flex flex-col gap-0.5">
          <span class="text-muted-foreground text-xs">
            {m.tools_enhance_size_guard_source_label()}
          </span>
          <span class="text-foreground text-sm font-medium tabular-nums">
            {guard.sourceWidth} × {guard.sourceHeight} px
          </span>
        </div>
        <div class="flex flex-col gap-0.5">
          <span class="text-muted-foreground text-xs">
            {m.tools_enhance_size_guard_output_label()}
          </span>
          <span class="text-foreground text-sm font-semibold tabular-nums">
            {guard.outputWidth} × {guard.outputHeight} px
          </span>
        </div>
      </div>
      <p class="text-muted-foreground text-xs tabular-nums">
        {m.tools_enhance_size_guard_tiles_label({
          tiles: guard.estimatedTiles,
        })}
      </p>
    </div>

    <Dialog.Footer class="flex flex-wrap items-center justify-end gap-2">
      <Button
        type="button"
        variant="outline"
        onclick={() => closeWithAction(onCancel)}
      >
        {m.common_action_cancel()}
      </Button>
      {#if guard.canDowngradeTo2x && onSwitchTo2x}
        <Button
          type="button"
          variant="secondary"
          onclick={() => {
            if (onSwitchTo2x) {
              closeWithAction(onSwitchTo2x);
            }
          }}
        >
          {m.tools_enhance_size_guard_switch_2x()}
        </Button>
      {/if}
      <Button
        type="button"
        variant="destructive"
        onclick={() => closeWithAction(onConfirm)}
      >
        {m.tools_enhance_size_guard_continue()}
      </Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
