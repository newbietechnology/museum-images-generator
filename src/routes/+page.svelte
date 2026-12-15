<script lang="ts">
  import HomeDecorations from "$lib/components/home/HomeDecorations.svelte";
  import HomeHero from "$lib/components/home/HomeHero.svelte";
  import HomeToolCatalog from "$lib/components/home/HomeToolCatalog.svelte";
  import Navbar from "$lib/components/Navbar.svelte";
</script>

<svelte:head>
  <title>Museum Image Generator — Editor Gambar Gratis</title>
  <meta
    name="description"
    content="Temukan alat gratis untuk mengedit, mengonversi, dan membuat gambar."
  />
</svelte:head>

<main class="relative flex min-h-screen justify-center overflow-hidden bg-white text-neutral-900">
  <Navbar />
  <HomeDecorations />

  <section
    class="z-10 w-[calc(100%-2.5rem)] max-w-[920px] py-[82px] pb-16"
    aria-labelledby="page-title"
  >
    <HomeHero />
    <HomeToolCatalog />
  </section>
</main>
