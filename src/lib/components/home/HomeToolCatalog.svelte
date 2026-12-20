<script lang="ts">
  import ToolCard from "$lib/components/home/ToolCard.svelte";
  import ToolCategoryTabs from "$lib/components/home/ToolCategoryTabs.svelte";
  import ToolPagination from "$lib/components/home/ToolPagination.svelte";
  import {
    getCategories,
    getToolDefinitions,
  } from "$lib/components/home/tool-catalog";

  const itemsPerPage = 6;
  const categories = getCategories();
  const toolDefinitions = getToolDefinitions();
  const allCategory = categories[0];

  let activeCategory = $state<string>(allCategory);
  let currentPage = $state(1);
  let filteredTools = $derived(
    activeCategory === allCategory
      ? toolDefinitions
      : toolDefinitions.filter((tool) => tool.category === activeCategory),
  );
  let visibleTools = $derived(
    filteredTools.slice(
      (currentPage - 1) * itemsPerPage,
      currentPage * itemsPerPage,
    ),
  );

  function selectCategory(category: string) {
    activeCategory = category;
    currentPage = 1;
  }
</script>

<div>
  <ToolCategoryTabs {categories} {activeCategory} onSelect={selectCategory} />

  <section
    class="mx-auto grid w-full max-w-[850px] grid-cols-2 gap-5 sm:grid-cols-3 sm:gap-6 max-[380px]:grid-cols-1"
    aria-label="Daftar alat gambar"
  >
    {#each visibleTools as tool (tool.title)}
      <ToolCard {tool} />
    {/each}
  </section>

  <ToolPagination
    bind:page={currentPage}
    totalItems={filteredTools.length}
    {itemsPerPage}
  />
</div>
