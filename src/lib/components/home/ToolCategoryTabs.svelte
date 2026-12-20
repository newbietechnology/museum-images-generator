<script lang="ts">
  import { Button } from "$lib/components/ui/button";

  let {
    categories,
    activeCategory,
    onSelect,
  }: {
    categories: readonly string[];
    activeCategory: string;
    onSelect: (category: string) => void;
  } = $props();
</script>

<nav
  class="mb-7 flex flex-wrap justify-center gap-2 sm:gap-x-7"
  aria-label="Image Categories"
>
  {#each categories as category (category)}
    <Button
      variant={activeCategory === category ? "default" : "outline"}
      class="min-h-8 rounded-full px-4 font-semibold"
      aria-pressed={activeCategory === category}
      onclick={() => onSelect(category)}
    >
      {category}
    </Button>
  {/each}
</nav>
