<script lang="ts">
  import * as m from "$lib/paraglide/messages";
</script>

<header class="mx-auto mb-6 text-center">
  <h1
    id="page-title"
    class="font-serif text-[clamp(2rem,4vw,2.65rem)] font-bold leading-[1.08] tracking-[-0.045em]"
  >
    {m.home_hero_title_prefix()}
    <span
      class="bg-gradient-to-r from-neutral-600 via-indigo-800 to-blue-600 bg-clip-text text-transparent dark:via-indigo-500 dark:to-blue-400"
    >
      {m.home_hero_title_highlight()}
    </span>
  </h1>
  <p
    class="mt-5 font-serif text-base leading-relaxed  sm:text-xl"
  >
    {m.home_hero_subtitle()}
  </p>
</header>
