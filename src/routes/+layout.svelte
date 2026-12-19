<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { settingsStore } from "$lib/stores";
  import "../app.css";

  let { children }: { children: Snippet } = $props();

  onMount(() => {
    void settingsStore.hydrate();
    return settingsStore.bindSystemThemeListener();
  });
</script>

{#key settingsStore.locale}
  {@render children()}
{/key}
