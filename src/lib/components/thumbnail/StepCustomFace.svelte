<script lang="ts">
  import ArrowLeftIcon from "@lucide/svelte/icons/arrow-left";
  import ArrowRightIcon from "@lucide/svelte/icons/arrow-right";
  import Trash2Icon from "@lucide/svelte/icons/trash-2";
  import TriangleAlertIcon from "@lucide/svelte/icons/triangle-alert";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import Dropzone from "$lib/components/workspace/Dropzone.svelte";
  import ModelRequiredBanner from "$lib/components/workspace/ModelRequiredBanner.svelte";
  import * as m from "$lib/paraglide/messages";
  import {
    THUMBNAIL_FACE_EXTENSIONS,
    THUMBNAIL_FACE_FORMAT_LABELS,
    type ThumbnailFaceFile,
  } from "$lib/types/thumbnail";
  import type { WorkspaceSelectedFiles } from "$lib/types/workspace";
  import { formatBytes } from "$lib/utils/files";
  import { cn } from "$lib/utils.js";

  interface Props {
    faceFile: ThumbnailFaceFile | null;
    skippedCount: number;
    hasRemoveBgModel: boolean;
    onFilesSelected: (result: WorkspaceSelectedFiles) => void;
    onClearFace: () => void;
    onBack: () => void;
    onContinue: () => void;
    class?: string;
  }

  let {
    faceFile,
    skippedCount,
    hasRemoveBgModel,
    onFilesSelected,
    onClearFace,
    onBack,
    onContinue,
    class: className,
  }: Props = $props();
</script>

<Card.Root class={cn("w-full max-w-2xl", className)}>
  <Card.Header>
    <Card.Title class="text-base font-semibold">
      {m.tools_thumbnail_face_title()}
    </Card.Title>
    <Card.Description>
      {m.tools_thumbnail_face_hint()}
    </Card.Description>
  </Card.Header>

  <Card.Content class="flex flex-col gap-4">
    {#if !hasRemoveBgModel}
      <div class="flex flex-col gap-2">
        <ModelRequiredBanner
          feature="remove_bg"
          requiredModelId="birefnet-lite"
        />
        <p class="text-xs text-muted-foreground">
          {m.tools_thumbnail_face_fallback_note()}
        </p>
      </div>
    {/if}

    {#if faceFile}
      <div
        data-testid="thumbnail-face-preview"
        class="flex flex-col items-center gap-4 rounded-xl border border-border bg-muted/40 p-4 sm:flex-row"
      >
        <div
          class="size-28 shrink-0 overflow-hidden rounded-xl border border-border bg-viewport"
        >
          <img
            src={faceFile.previewSrc}
            alt={faceFile.name}
            class="size-full object-cover"
          />
        </div>

        <div class="flex min-w-0 flex-1 flex-col gap-1 text-center sm:text-left">
          <span class="truncate text-sm font-semibold text-foreground">
            {faceFile.name}
          </span>
          {#if faceFile.width && faceFile.height}
            <span class="text-xs text-muted-foreground tabular-nums">
              {faceFile.width} × {faceFile.height} px
              {#if faceFile.sizeBytes}
                · {formatBytes(faceFile.sizeBytes)}
              {/if}
            </span>
          {/if}
        </div>

        <Button
          type="button"
          variant="outline"
          size="sm"
          onclick={onClearFace}
        >
          <Trash2Icon data-icon="inline-start" aria-hidden="true" />
          <span>{m.tools_thumbnail_face_remove_action()}</span>
        </Button>
      </div>
    {:else}
      <Dropzone
        accept={THUMBNAIL_FACE_EXTENSIONS}
        formatsLabel={THUMBNAIL_FACE_FORMAT_LABELS}
        multiple={false}
        allowFolder={false}
        {onFilesSelected}
      />
    {/if}

    {#if skippedCount > 0}
      <div
        role="status"
        class="flex items-center gap-2 rounded-lg border border-warning/30 bg-warning-subtle px-3 py-2 text-xs text-warning-subtle-foreground"
      >
        <TriangleAlertIcon class="size-4 shrink-0" aria-hidden="true" />
        <span>{m.common_dropzone_skipped_warning({ count: skippedCount })}</span>
      </div>
    {/if}
  </Card.Content>

  <Card.Footer class="flex items-center justify-between gap-2">
    <Button type="button" variant="outline" size="lg" onclick={onBack}>
      <ArrowLeftIcon data-icon="inline-start" aria-hidden="true" />
      <span>{m.tools_thumbnail_back_action()}</span>
    </Button>

    <Button
      type="button"
      variant={faceFile ? "default" : "secondary"}
      size="lg"
      onclick={onContinue}
    >
      <span>
        {faceFile
          ? m.tools_thumbnail_continue_action()
          : m.tools_thumbnail_skip_action()}
      </span>
      <ArrowRightIcon data-icon="inline-end" aria-hidden="true" />
    </Button>
  </Card.Footer>
</Card.Root>
