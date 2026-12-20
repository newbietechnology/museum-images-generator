<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { jobsStore, settingsStore } from "$lib/stores";
  import "../app.css";

  let { children }: { children: Snippet } = $props();

  onMount(() => {
    void settingsStore.hydrate();
    const unbindTheme = settingsStore.bindSystemThemeListener();
    const unlistenJobs = jobsStore.subscribe();

    return () => {
      unbindTheme();
      unlistenJobs();
    };
  });
</script>

{#key settingsStore.locale}
  {@render children()}
{/key}
