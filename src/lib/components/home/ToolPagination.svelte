<script lang="ts">
  import { ArrowLeft, ArrowRight } from "@lucide/svelte";
  import * as Pagination from "$lib/components/ui/pagination";

  let {
    page = $bindable(1),
    totalItems,
    itemsPerPage,
  }: {
    page?: number;
    totalItems: number;
    itemsPerPage: number;
  } = $props();

  let pageCount = $derived(Math.ceil(totalItems / itemsPerPage));
</script>

{#if pageCount > 1}
  <Pagination.Root
    bind:page
    count={totalItems}
    perPage={itemsPerPage}
    class="mt-8 w-fit rounded-xl border border-slate-200 bg-white p-2 shadow-[0_5px_12px_rgba(34,61,94,0.1)]"
    aria-label="pagination"
  >
    {#snippet children({
      pages,
      currentPage,
    }: {
      pages: (
        | { key: string; type: "ellipsis" }
        | { key: string; type: "page"; value: number }
      )[];
      currentPage: number;
    })}
      <Pagination.Content class="gap-2">
        <Pagination.Item>
          <Pagination.Previous class="size-8 p-0 text-blue-600">
            <ArrowLeft size={16} />
          </Pagination.Previous>
        </Pagination.Item>
        {#each pages as pageItem (pageItem.key)}
          {#if pageItem.type === "ellipsis"}
            <Pagination.Item>
              <Pagination.Ellipsis class="size-7" />
            </Pagination.Item>
          {:else}
            <Pagination.Item>
              <Pagination.Link
                page={pageItem}
                isActive={currentPage === pageItem.value}
                class="rounded-full text-xs text-neutral-600 data-[active=true]:bg-blue-600 data-[active=true]:text-white"
              >
                {pageItem.value}
              </Pagination.Link>
            </Pagination.Item>
          {/if}
        {/each}
        <Pagination.Item>
          <Pagination.Next class="size-8 p-0 text-blue-600">
            <ArrowRight size={16} />
          </Pagination.Next>
        </Pagination.Item>
      </Pagination.Content>
    {/snippet}
  </Pagination.Root>
{/if}
