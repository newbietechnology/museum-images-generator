<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import HelpFab from "$lib/components/support/HelpFab.svelte";
  import { logFrontendError } from "$lib/ipc";
  import { jobsStore, modelsStore, runtimesStore, settingsStore } from "$lib/stores";
  import { formatUnhandledErrorMessage } from "$lib/utils/support";
  import "../app.css";

  let { children }: { children: Snippet } = $props();

  onMount(() => {
    void settingsStore.hydrate();
    const unbindTheme = settingsStore.bindSystemThemeListener();
    const unlistenJobs = jobsStore.subscribe();
    const unlistenModels = modelsStore.subscribe();
    const unlistenRuntimes = runtimesStore.subscribe();

    const handleWindowError = (event: ErrorEvent) => {
      const message = formatUnhandledErrorMessage(
        event.error ?? event.message,
        "Unhandled window error",
      );
      void logFrontendError({
        level: "ERROR",
        source: "window.error",
        message,
      });
    };

    const handleUnhandledRejection = (event: PromiseRejectionEvent) => {
      const message = formatUnhandledErrorMessage(
        event.reason,
        "Unhandled promise rejection",
      );
      void logFrontendError({
        level: "ERROR",
        source: "window.unhandledrejection",
        message,
      });
    };

    window.addEventListener("error", handleWindowError);
    window.addEventListener("unhandledrejection", handleUnhandledRejection);

    return () => {
      window.removeEventListener("error", handleWindowError);
      window.removeEventListener(
        "unhandledrejection",
        handleUnhandledRejection,
      );
      unbindTheme();
      unlistenJobs();
      unlistenModels();
      unlistenRuntimes();
    };
  });
</script>

{#key settingsStore.locale}
  {@render children()}
  <HelpFab />
{/key}
