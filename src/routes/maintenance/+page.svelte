<script lang="ts">
  import { resolve } from "$app/paths";
  import { ArrowLeft } from "@lucide/svelte";
  import LayoutBackground from "$lib/components/layout/LayoutBackground.svelte";
  import { Button } from "$lib/components/ui/button";
  import * as m from "$lib/paraglide/messages";
</script>

<LayoutBackground>
  <section
    class="relative z-10 flex w-full max-w-2xl flex-col items-center justify-center gap-4 px-6 py-12 text-center"
  >
    <img
      src="/img/maintenance/illustration.png"
      alt=""
      aria-hidden="true"
      class="h-auto w-full max-w-xs select-none object-contain sm:max-w-sm"
    />

    <h1
      class="bg-linear-to-r from-foreground via-slate-600 to-indigo-700 bg-clip-text text-2xl font-bold tracking-tight text-transparent dark:from-foreground dark:via-indigo-200 dark:to-indigo-400 sm:text-3xl"
    >
      {m.common_maintenance_title()}
    </h1>

    <p class="max-w-lg text-sm leading-relaxed text-muted-foreground sm:text-base">
      {m.common_maintenance_body()}
    </p>

    <div class="pt-2">
      <Button
        href={resolve("/")}
        variant="default"
        class="h-11 rounded-[10px] bg-info px-7 text-info-foreground hover:bg-info/90"
      >
        <ArrowLeft class="size-4" strokeWidth={1.75} aria-hidden="true" />
        <span>{m.common_maintenance_back_action()}</span>
      </Button>
    </div>
  </section>
</LayoutBackground>
