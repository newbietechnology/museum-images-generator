<script lang="ts">
  import InfoIcon from "@lucide/svelte/icons/info";
  import * as m from "$lib/paraglide/messages";
  import { cn } from "$lib/utils.js";

  interface Props {
    class?: string;
  }

  let { class: className }: Props = $props();
</script>

<div
  role="note"
  class={cn(
    "border-border bg-info-subtle text-info-subtle-foreground flex items-start gap-2.5 rounded-lg border px-3 py-2.5 text-xs leading-relaxed",
    className,
  )}
>
  <InfoIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
  <p class="min-w-0 flex-1">{m.tools_thumbnail_disclaimer_hint()}</p>
</div>
