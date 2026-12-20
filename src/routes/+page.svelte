<script lang="ts">
  import LayoutBackground from "$lib/components/layout/LayoutBackground.svelte";
  import HomeHero from "$lib/components/home/HomeHero.svelte";
  import HomeToolCatalog from "$lib/components/home/HomeToolCatalog.svelte";
  import * as m from "$lib/paraglide/messages";
</script>

<svelte:head>
  <title>{m.common_head_title()}</title>
  <meta name="description" content={m.common_head_description()} />
</svelte:head>

<LayoutBackground>
  <section
    class="z-10 w-[calc(100%-2.5rem)] max-w-[920px] py-[82px] pb-16"
    aria-labelledby="page-title"
  >
    <HomeHero />
    <HomeToolCatalog />
  </section>
</LayoutBackground>
