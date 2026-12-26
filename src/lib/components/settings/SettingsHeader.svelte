<script lang="ts">
  import { resolve } from "$app/paths";
  import { ArrowLeft, SlidersHorizontal } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";

  interface Props {
    subtitle?: string;
  }

  let { subtitle }: Props = $props();
</script>

<header class="flex flex-wrap items-center justify-between gap-4 border-b border-border pb-5">
  <div class="flex items-center gap-3.5">
    <div
      class="flex size-12 items-center justify-center rounded-xl border border-tool-yellow-border bg-tool-yellow-bg text-tool-green-fg"
      aria-hidden="true"
    >
      <SlidersHorizontal class="size-6" />
    </div>
    <div class="flex flex-col gap-0.5">
      <h1 class="text-2xl font-bold tracking-tight">
        {m.settings_page_title()}
      </h1>
      <p class="text-sm text-muted-foreground">
        {subtitle ?? m.settings_page_subtitle()}
      </p>
    </div>
  </div>

  <Button variant="outline" href={resolve("/")} class="gap-2">
    <ArrowLeft class="size-4" aria-hidden="true" />
    <span>{m.common_nav_back_home()}</span>
  </Button>
</header>
