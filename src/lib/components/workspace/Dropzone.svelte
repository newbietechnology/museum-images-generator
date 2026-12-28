<script lang="ts">
  import { FolderOpen, ImageUp, TriangleAlert } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import {
    listenFileDrop,
    pickFilesDialog,
    pickFolderDialog,
  } from "$lib/ipc/client";
  import * as m from "$lib/paraglide/messages";
  import {
    SUPPORTED_IMAGE_EXTENSIONS,
    SUPPORTED_IMAGE_FORMAT_LABELS,
    type WorkspaceSelectedFiles,
  } from "$lib/types/workspace";
  import { filterSupportedImagePaths } from "$lib/utils/files";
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
    class: className,
  }: Props = $props();

  let isDragActive = $state(false);
  let skippedCount = $state(0);

  function emitFilteredPaths(rawPaths: readonly string[]): void {
    const filtered = filterSupportedImagePaths(rawPaths, accept);
    const paths = multiple ? filtered.paths : filtered.paths.slice(0, 1);
    const truncatedCount = Math.max(0, filtered.paths.length - paths.length);
    skippedCount = filtered.skippedCount;

    if (paths.length > 0 || filtered.skippedCount > 0) {
      onFilesSelected({
        paths,
        skippedCount: filtered.skippedCount,
        ...(truncatedCount > 0 ? { truncatedCount } : {}),
      });
    }
  }

  async function handlePickFiles(): Promise<void> {
    if (disabled) {
      return;
    }

    const picked = await pickFilesDialog({ multiple, extensions: accept });
    if (picked.length > 0) {
      emitFilteredPaths(picked);
    }
  }

  async function handlePickFolder(): Promise<void> {
    if (disabled || !allowFolder) {
      return;
    }

    const folder = await pickFolderDialog();
    if (!folder) {
      return;
    }

    skippedCount = 0;
    if (onFolderSelected) {
      onFolderSelected(folder);
    } else {
      onFilesSelected({ paths: [folder], skippedCount: 0 });
    }
  }

  function handleHtmlDragOver(event: DragEvent): void {
    if (disabled) {
      return;
    }
    event.preventDefault();
    isDragActive = true;
  }

  function handleHtmlDragLeave(event: DragEvent): void {
    const current = event.currentTarget as HTMLElement | null;
    const related = event.relatedTarget as Node | null;
    if (current && related && current.contains(related)) {
      return;
    }
    isDragActive = false;
  }

  function handleHtmlDrop(event: DragEvent): void {
    if (disabled) {
      return;
    }
    event.preventDefault();
    isDragActive = false;

    const files = event.dataTransfer?.files;
    if (!files || files.length === 0) {
      return;
    }

    const names = Array.from(files, (file) => file.name);
    emitFilteredPaths(names);
  }

  $effect(() => {
    if (disabled) {
      isDragActive = false;
      return;
    }

    let disposed = false;
    let unlisten: (() => void) | null = null;

    void listenFileDrop({
      onEnter: () => {
        if (!disposed) {
          isDragActive = true;
        }
      },
      onLeave: () => {
        if (!disposed) {
          isDragActive = false;
        }
      },
      onDrop: (paths) => {
        if (!disposed) {
          isDragActive = false;
          emitFilteredPaths(paths);
        }
      },
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  $effect(() => {
    if (!enableShortcut || disabled || typeof window === "undefined") {
      return;
    }

    const onKeyDown = (event: KeyboardEvent) => {
      if (
        (event.ctrlKey || event.metaKey) &&
        !event.shiftKey &&
        !event.altKey &&
        event.key.toLowerCase() === "o"
      ) {
        event.preventDefault();
        void handlePickFiles();
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  });
</script>

<div
  role="region"
  aria-label={m.common_dropzone_title()}
  data-drag-active={isDragActive ? "true" : "false"}
  ondragover={handleHtmlDragOver}
  ondragleave={handleHtmlDragLeave}
  ondrop={handleHtmlDrop}
  class={cn(
    "flex w-full max-w-xl flex-col items-center justify-center gap-4 rounded-xl border-2 border-dashed bg-card p-8 text-center transition-colors",
    isDragActive
      ? "border-primary bg-accent/60"
      : "border-border hover:border-ring/60",
    disabled && "pointer-events-none opacity-60",
    className,
  )}
>
  <div
    class="flex size-12 shrink-0 items-center justify-center rounded-full bg-muted text-muted-foreground"
  >
    <ImageUp class="size-5" strokeWidth={1.75} aria-hidden="true" />
  </div>

  <div class="flex flex-col gap-1">
    <p class="text-base font-semibold text-foreground">
      {isDragActive ? m.common_dropzone_drag_hint() : m.common_dropzone_title()}
    </p>
    <p class="text-xs text-muted-foreground">
      {m.common_dropzone_shortcut_hint()}
    </p>
  </div>

  <div class="flex flex-wrap items-center justify-center gap-2.5 pt-0.5">
    <Button
      type="button"
      variant="default"
      {disabled}
      onclick={() => void handlePickFiles()}
    >
      <ImageUp class="size-4" strokeWidth={1.75} aria-hidden="true" />
      {m.common_dropzone_pick_files()}
    </Button>

    {#if allowFolder}
      <Button
        type="button"
        variant="outline"
        {disabled}
        onclick={() => void handlePickFolder()}
      >
        <FolderOpen class="size-4" strokeWidth={1.75} aria-hidden="true" />
        {m.common_dropzone_pick_folder()}
      </Button>
    {/if}
  </div>

  <p class="text-xs text-muted-foreground">
    {m.common_dropzone_formats_hint({ formats: formatsLabel })}
  </p>

  {#if skippedCount > 0}
    <div
      role="status"
      aria-live="polite"
      class="flex items-center gap-2 rounded-lg border border-warning/30 bg-warning-subtle px-3 py-1.5 text-xs font-medium text-warning-subtle-foreground"
    >
      <TriangleAlert class="size-3.5 shrink-0" strokeWidth={1.75} aria-hidden="true" />
      <span>{m.common_dropzone_skipped_warning({ count: skippedCount })}</span>
    </div>
  {/if}
</div>
