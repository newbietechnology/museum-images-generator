<script lang="ts">
  import type { Snippet } from "svelte";
  import JobProgress from "$lib/components/workspace/JobProgress.svelte";
  import type { JobProgressEvent } from "$lib/types/ipc";
  import { cn } from "$lib/utils.js";

  interface Props {
    job: JobProgressEvent;
    onCancel?: () => void | Promise<void>;
    cancelling?: boolean;
    tileCurrent?: number;
    tileTotal?: number;
    elapsedSeconds?: number;
    enableEscShortcut?: boolean;
    children?: Snippet;
    class?: string;
  }

  let {
    job,
    onCancel,
    cancelling = false,
    tileCurrent,
    tileTotal,
    elapsedSeconds,
    enableEscShortcut = true,
    children,
    class: className,
  }: Props = $props();
</script>

<div
  class={cn(
    "relative flex h-full w-full flex-col items-center justify-center bg-viewport p-6",
    className,
  )}
>
  {#if children}
    <div class="pointer-events-none absolute inset-0 overflow-hidden opacity-35">
      {@render children()}
    </div>
  {/if}

  <div class="relative z-10 flex w-full justify-center">
    <JobProgress
      {job}
      {onCancel}
      {cancelling}
      {tileCurrent}
      {tileTotal}
      {elapsedSeconds}
      {enableEscShortcut}
    />
  </div>
</div>
