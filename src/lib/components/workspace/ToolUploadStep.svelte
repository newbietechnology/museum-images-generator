<script lang="ts">
  import type { Snippet } from "svelte";
  import Dropzone from "./Dropzone.svelte";
  import {
    SUPPORTED_IMAGE_EXTENSIONS,
    SUPPORTED_IMAGE_FORMAT_LABELS,
    type WorkspaceSelectedFiles,
  } from "$lib/types/workspace";
  import { cn } from "$lib/utils.js";

  interface Props {
    accept?: readonly string[];
    formatsLabel?: string;
    multiple?: boolean;
    allowFolder?: boolean;
    disabled?: boolean;
    enableShortcut?: boolean;
    onFilesSelected: (result: WorkspaceSelectedFiles) => void;
    onFolderSelected?: (folderPath: string) => void;
    banner?: Snippet;
    class?: string;
  }

  let {
    accept = SUPPORTED_IMAGE_EXTENSIONS,
    formatsLabel = SUPPORTED_IMAGE_FORMAT_LABELS,
    multiple = false,
    allowFolder = false,
    disabled = false,
    enableShortcut = true,
    onFilesSelected,
    onFolderSelected,
    banner,
    class: className,
  }: Props = $props();
</script>

<div class={cn("flex h-full w-full flex-col", className)}>
  {#if banner}
    <div class="shrink-0 px-4 pt-3">
      {@render banner()}
    </div>
  {/if}

  <div class="flex min-h-0 flex-1 items-center justify-center p-6">
    <Dropzone
      {accept}
      {formatsLabel}
      {multiple}
      {allowFolder}
      {disabled}
      {enableShortcut}
      {onFilesSelected}
      {onFolderSelected}
    />
  </div>
</div>
