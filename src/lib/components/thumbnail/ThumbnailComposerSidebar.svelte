<script lang="ts">
  import AlignCenterIcon from "@lucide/svelte/icons/align-center";
  import AlignLeftIcon from "@lucide/svelte/icons/align-left";
  import AlignRightIcon from "@lucide/svelte/icons/align-right";
  import FlipHorizontal2Icon from "@lucide/svelte/icons/flip-horizontal-2";
  import ImagePlusIcon from "@lucide/svelte/icons/image-plus";
  import LoaderCircleIcon from "@lucide/svelte/icons/loader-circle";
  import ScissorsIcon from "@lucide/svelte/icons/scissors";
  import SparklesIcon from "@lucide/svelte/icons/sparkles";
  import TriangleAlertIcon from "@lucide/svelte/icons/triangle-alert";
  import XIcon from "@lucide/svelte/icons/x";
  import ThumbnailTemplatePicker from "$lib/components/thumbnail/ThumbnailTemplatePicker.svelte";
  import { Button } from "$lib/components/ui/button";
  import * as Select from "$lib/components/ui/select";
  import { Separator } from "$lib/components/ui/separator";
  import { extractIpcErrorDetail } from "$lib/ipc/client";
  import * as m from "$lib/paraglide/messages";
  import type {
    AiEditNoticeKind,
    ComposerOperationKind,
  } from "$lib/hooks/useThumbnailComposer.svelte";
  import type { IpcError } from "$lib/types/ipc";
  import type {
    ExportSizeEvaluation,
    ThumbnailAspectRatio,
    ThumbnailColorAdjustments,
    ThumbnailComposerSnapshot,
    ThumbnailDisplayFont,
    ThumbnailExportFormat,
    ThumbnailFaceLayerState,
    ThumbnailHeadlineLayer,
    ThumbnailTemplateId,
    ThumbnailTextAlign,
    YtColorGrade,
  } from "$lib/types/thumbnail";
  import { cn } from "$lib/utils.js";
  import { formatBytes } from "$lib/utils/files";
  import {
    THUMBNAIL_COLOR_GRADE_VALUES,
    THUMBNAIL_DISPLAY_FONTS,
    THUMBNAIL_HEADLINE_COLORS,
  } from "$lib/utils/thumbnailComposer";

  interface Props {
    snapshot: ThumbnailComposerSnapshot;
    aiPrompt: string;
    hasVlmModel: boolean;
    hasGenerativeModel: boolean;
    hasInpaintModel: boolean;
    hasRemoveBgModel: boolean;
    maskCoverage: number;
    activeOperation: ComposerOperationKind | null;
    isBusy: boolean;
    cancelling: boolean;
    operationError: IpcError | null;
    aiEditNotice: AiEditNoticeKind | null;
    exportFormat: ThumbnailExportFormat;
    exportSizeEval: ExportSizeEvaluation;
    isExporting: boolean;
    onAiPromptChange: (value: string) => void;
    onRunAiEdit: () => void;
    onDeleteObject: () => void;
    onCancelOperation: () => void;
    onAspectRatioChange: (ratio: ThumbnailAspectRatio) => void;
    onTemplateChange: (id: ThumbnailTemplateId) => void;
    onHeadlineChange: (patch: Partial<ThumbnailHeadlineLayer>) => void;
    onFaceLayerChange: (patch: Partial<ThumbnailFaceLayerState>) => void;
    onToggleSubject: (visible: boolean) => void;
    onRunRemoveBg: () => void;
    onReplaceFace: () => void;
    onColorGradeChange: (grade: YtColorGrade) => void;
    onColorAdjustmentsChange: (patch: Partial<ThumbnailColorAdjustments>) => void;
    onExportFormatChange: (format: ThumbnailExportFormat) => void;
    onOptimizeAsJpeg: () => void;
    onOpenModelSettings: () => void;
  }

  let {
    snapshot,
    aiPrompt,
    hasVlmModel,
    hasGenerativeModel,
    hasInpaintModel,
    hasRemoveBgModel,
    maskCoverage,
    activeOperation,
    isBusy,
    cancelling,
    operationError,
    aiEditNotice,
    exportFormat,
    exportSizeEval,
    isExporting,
    onAiPromptChange,
    onRunAiEdit,
    onDeleteObject,
    onCancelOperation,
    onAspectRatioChange,
    onTemplateChange,
    onHeadlineChange,
    onFaceLayerChange,
    onToggleSubject,
    onRunRemoveBg,
    onReplaceFace,
    onColorGradeChange,
    onColorAdjustmentsChange,
    onExportFormatChange,
    onOptimizeAsJpeg,
    onOpenModelSettings,
  }: Props = $props();

  const hasSelectionMask = $derived(
    Number.isFinite(maskCoverage) && maskCoverage > 0,
  );

  const canEnterAiPrompt = $derived(hasVlmModel || hasGenerativeModel);

  const canRunAiEdit = $derived(
    (hasVlmModel || hasGenerativeModel) &&
      !isBusy &&
      aiPrompt.trim().length > 0,
  );

  const vlmMissingHint = $derived(
    !hasVlmModel && !hasGenerativeModel
      ? m.tools_thumbnail_model_missing_hint({ model: "SmolVLM / Qwen3-VL" })
      : null,
  );

  const busyLabel = $derived.by(() => {
    if (activeOperation === "ai_edit") {
      return m.tools_thumbnail_edit_ai_running();
    }
    if (activeOperation === "inpaint") {
      return m.tools_thumbnail_edit_inpaint_running();
    }
    if (activeOperation === "remove_bg") {
      return m.tools_thumbnail_edit_remove_bg_running();
    }
    return null;
  });

  function getGradeLabel(grade: YtColorGrade): string {
    switch (grade) {
      case "vibrant":
        return m.tools_thumbnail_grade_vibrant();
      case "cinematic_warm":
        return m.tools_thumbnail_grade_cinematic_warm();
      case "high_contrast":
        return m.tools_thumbnail_grade_high_contrast();
      case "cool_tech":
        return m.tools_thumbnail_grade_cool_tech();
    }
  }

  function handleFontChange(value: string): void {
    if (THUMBNAIL_DISPLAY_FONTS.includes(value as ThumbnailDisplayFont)) {
      onHeadlineChange({ fontFamily: value as ThumbnailDisplayFont });
    }
  }

  function handleAlign(align: ThumbnailTextAlign): void {
    onHeadlineChange({ align });
  }
</script>

<div class="flex h-full min-h-0 flex-col bg-sidebar text-sidebar-foreground">
  <div class="border-b border-border px-4 py-3">
    <h2 class="text-sm font-semibold text-foreground">
      {m.tools_thumbnail_editor_title()}
    </h2>
  </div>

  <div class="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-4 py-4">
    <!-- 1. Aspect Ratio & Templates (Paper top section) -->
    <ThumbnailTemplatePicker
      aspectRatio={snapshot.aspectRatio}
      selectedTemplateId={snapshot.templateId}
      disabled={isBusy}
      {onAspectRatioChange}
      {onTemplateChange}
    />

    <Separator />

    <!-- 2. Edit With AI -->
    <section class="flex flex-col gap-2.5">
      <label
        for="thumbnail-ai-edit-prompt"
        class="text-xs font-semibold text-foreground"
      >
        {m.tools_thumbnail_edit_ai_label()}
      </label>

      <textarea
        id="thumbnail-ai-edit-prompt"
        rows="3"
        value={aiPrompt}
        disabled={isBusy || !canEnterAiPrompt}
        placeholder={m.tools_thumbnail_edit_ai_placeholder()}
        aria-describedby={vlmMissingHint ? "thumbnail-ai-edit-missing-hint" : undefined}
        oninput={(e) => onAiPromptChange(e.currentTarget.value)}
        class="w-full resize-none rounded-lg border border-input bg-background px-3 py-2 text-xs text-foreground placeholder:text-muted-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-50"
      ></textarea>

      {#if hasSelectionMask}
        <div
          data-testid="thumbnail-ai-selection-hint"
          class="flex flex-wrap items-center gap-x-2 gap-y-1 rounded-lg border border-border bg-muted/50 px-2.5 py-1.5 text-[11px] text-muted-foreground"
        >
          <span>
            {hasGenerativeModel
              ? m.tools_thumbnail_edit_ai_selection_ready_hint()
              : m.tools_thumbnail_edit_ai_selection_requires_generative_hint()}
          </span>
          {#if !hasGenerativeModel}
            <Button
              type="button"
              variant="link"
              size="sm"
              class="h-auto p-0 text-[11px]"
              onclick={onOpenModelSettings}
            >
              {m.common_state_model_settings_action()}
            </Button>
          {/if}
        </div>
      {/if}

      {#if activeOperation}
        <div class="flex items-center gap-2">
          <div
            role="status"
            class="flex min-w-0 flex-1 items-center gap-2 rounded-lg border border-border bg-muted/60 px-3 py-2 text-xs text-foreground"
          >
            <LoaderCircleIcon class="size-3.5 shrink-0 animate-spin" aria-hidden="true" />
            <span class="truncate">{busyLabel}</span>
          </div>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={cancelling}
            onclick={onCancelOperation}
          >
            <XIcon data-icon="inline-start" aria-hidden="true" />
            <span>{m.common_action_cancel()}</span>
          </Button>
        </div>
      {:else}
        <Button
          type="button"
          variant="default"
          size="default"
          disabled={!canRunAiEdit}
          aria-describedby={vlmMissingHint ? "thumbnail-ai-edit-missing-hint" : undefined}
          onclick={onRunAiEdit}
          class="w-full"
        >
          <SparklesIcon data-icon="inline-start" aria-hidden="true" />
          <span>{m.tools_thumbnail_edit_ai_action()}</span>
        </Button>
      {/if}

      {#if vlmMissingHint}
        <div class="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
          <span id="thumbnail-ai-edit-missing-hint">{vlmMissingHint}</span>
          <Button
            type="button"
            variant="link"
            size="sm"
            class="h-auto p-0 text-xs"
            onclick={onOpenModelSettings}
          >
            {m.common_state_model_settings_action()}
          </Button>
        </div>
      {/if}

      {#if aiEditNotice === "generative_unavailable"}
        <div
          role="status"
          data-testid="thumbnail-composer-ai-notice"
          class="flex flex-col gap-2 rounded-lg border border-warning/30 bg-warning-subtle px-3 py-2 text-xs text-warning-subtle-foreground"
        >
          <p>{m.tools_thumbnail_edit_ai_generative_fallback_notice()}</p>
          <div class="flex flex-wrap items-center gap-1.5">
            {#if hasInpaintModel && hasSelectionMask}
              <Button
                type="button"
                variant="secondary"
                size="xs"
                disabled={isBusy}
                onclick={onDeleteObject}
              >
                {m.tools_thumbnail_delete_object_action()}
              </Button>
            {/if}
            {#if hasRemoveBgModel}
              <Button
                type="button"
                variant="secondary"
                size="xs"
                disabled={isBusy}
                onclick={onRunRemoveBg}
              >
                {m.tools_thumbnail_remove_bg_action()}
              </Button>
            {/if}
            <Button
              type="button"
              variant="link"
              size="sm"
              class="h-auto p-0 text-xs"
              onclick={onOpenModelSettings}
            >
              {m.common_state_model_settings_action()}
            </Button>
          </div>
        </div>
      {/if}

      {#if operationError}
        {@const errorDetail = extractIpcErrorDetail(operationError.details)}
        <div
          role="alert"
          data-testid="thumbnail-composer-op-error"
          class="rounded-lg border border-destructive/30 bg-destructive-subtle px-3 py-2 text-xs text-destructive-subtle-foreground"
        >
          <p class="font-semibold">{operationError.message}</p>
          <p class="opacity-90">{operationError.recovery}</p>
          {#if errorDetail}
            <p
              data-testid="thumbnail-composer-op-error-detail"
              class="mt-1 break-words font-mono text-[11px] opacity-80"
            >
              {errorDetail}
            </p>
          {/if}
        </div>
      {/if}
    </section>

    <Separator />

    <!-- 3. Headline Layer -->
    <section class="flex flex-col gap-3">
      <label
        for="thumbnail-headline-input"
        class="text-xs font-semibold text-foreground"
      >
        {m.tools_thumbnail_layer_headline_title()}
      </label>

      <input
        id="thumbnail-headline-input"
        type="text"
        value={snapshot.headline.text}
        disabled={isBusy}
        placeholder={m.tools_thumbnail_layer_headline_placeholder()}
        oninput={(e) => onHeadlineChange({ text: e.currentTarget.value })}
        class="h-9 w-full rounded-lg border border-input bg-background px-3 text-xs text-foreground placeholder:text-muted-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none disabled:opacity-50"
      />

      <div class="grid grid-cols-2 gap-2">
        <div class="flex flex-col gap-1">
          <span class="text-[11px] font-medium text-muted-foreground">
            {m.tools_thumbnail_layer_font_label()}
          </span>
          <Select.Root
            type="single"
            value={snapshot.headline.fontFamily}
            onValueChange={handleFontChange}
            disabled={isBusy}
          >
            <Select.Trigger
              aria-label={m.tools_thumbnail_layer_font_label()}
              class="h-8 w-full text-xs"
            >
              {snapshot.headline.fontFamily}
            </Select.Trigger>
            <Select.Content>
              <Select.Group>
                {#each THUMBNAIL_DISPLAY_FONTS as font (font)}
                  <Select.Item value={font} label={font}>{font}</Select.Item>
                {/each}
              </Select.Group>
            </Select.Content>
          </Select.Root>
        </div>

        <div class="flex flex-col gap-1">
          <span class="text-[11px] font-medium text-muted-foreground">
            {m.tools_thumbnail_layer_align_label()}
          </span>
          <div
            role="group"
            aria-label={m.tools_thumbnail_layer_align_label()}
            class="grid h-8 grid-cols-3 gap-1 rounded-lg bg-muted p-0.5"
          >
            <button
              type="button"
              aria-label="Left"
              aria-pressed={snapshot.headline.align === "left"}
              disabled={isBusy}
              onclick={() => handleAlign("left")}
              class={cn(
                "flex items-center justify-center rounded-md transition-colors",
                snapshot.headline.align === "left"
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              <AlignLeftIcon class="size-3.5" aria-hidden="true" />
            </button>
            <button
              type="button"
              aria-label="Center"
              aria-pressed={snapshot.headline.align === "center"}
              disabled={isBusy}
              onclick={() => handleAlign("center")}
              class={cn(
                "flex items-center justify-center rounded-md transition-colors",
                snapshot.headline.align === "center"
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              <AlignCenterIcon class="size-3.5" aria-hidden="true" />
            </button>
            <button
              type="button"
              aria-label="Right"
              aria-pressed={snapshot.headline.align === "right"}
              disabled={isBusy}
              onclick={() => handleAlign("right")}
              class={cn(
                "flex items-center justify-center rounded-md transition-colors",
                snapshot.headline.align === "right"
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              <AlignRightIcon class="size-3.5" aria-hidden="true" />
            </button>
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-1">
        <div class="flex items-center justify-between text-[11px]">
          <span class="text-muted-foreground">
            {m.tools_thumbnail_layer_size_label()}
          </span>
          <span class="font-medium text-foreground tabular-nums">
            {snapshot.headline.fontSize} px
          </span>
        </div>
        <input
          type="range"
          min="36"
          max="132"
          value={snapshot.headline.fontSize}
          disabled={isBusy}
          aria-label={m.tools_thumbnail_layer_size_label()}
          oninput={(e) =>
            onHeadlineChange({ fontSize: Number(e.currentTarget.value) })}
          class="accent-primary h-1.5 w-full cursor-pointer disabled:opacity-50"
        />
      </div>

      <div class="flex flex-col gap-1.5">
        <span class="text-[11px] font-medium text-muted-foreground">
          {m.tools_thumbnail_layer_color_label()}
        </span>
        <div class="flex flex-wrap items-center gap-1.5">
          {#each THUMBNAIL_HEADLINE_COLORS as hex (hex)}
            <button
              type="button"
              aria-label={hex}
              aria-pressed={snapshot.headline.fill === hex}
              disabled={isBusy}
              onclick={() => onHeadlineChange({ fill: hex })}
              class={cn(
                "size-6 rounded-full border transition-transform outline-none focus-visible:ring-2 focus-visible:ring-ring",
                snapshot.headline.fill === hex
                  ? "scale-110 border-primary ring-2 ring-primary/40"
                  : "border-border",
              )}
              style={`background-color:${hex};`}
            ></button>
          {/each}
        </div>
      </div>

      <div class="flex flex-col gap-1">
        <div class="flex items-center justify-between text-[11px]">
          <span class="text-muted-foreground">
            {m.tools_thumbnail_layer_outline_label()}
          </span>
          <span class="font-medium text-foreground tabular-nums">
            {snapshot.headline.strokeWidth} px
          </span>
        </div>
        <input
          type="range"
          min="0"
          max="14"
          value={snapshot.headline.strokeWidth}
          disabled={isBusy}
          aria-label={m.tools_thumbnail_layer_outline_label()}
          oninput={(e) =>
            onHeadlineChange({ strokeWidth: Number(e.currentTarget.value) })}
          class="accent-primary h-1.5 w-full cursor-pointer disabled:opacity-50"
        />
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant={snapshot.headline.uppercase ? "secondary" : "outline"}
          size="xs"
          aria-pressed={snapshot.headline.uppercase}
          disabled={isBusy}
          onclick={() =>
            onHeadlineChange({ uppercase: !snapshot.headline.uppercase })}
        >
          {m.tools_thumbnail_layer_uppercase_label()}
        </Button>

        <Button
          type="button"
          variant={snapshot.headline.pillBg ? "secondary" : "outline"}
          size="xs"
          aria-pressed={Boolean(snapshot.headline.pillBg)}
          disabled={isBusy}
          onclick={() =>
            onHeadlineChange({
              pillBg: snapshot.headline.pillBg
                ? null
                : snapshot.blueprint.accent_hex || "#FACC15",
            })}
        >
          {m.tools_thumbnail_layer_pill_label()}
        </Button>
      </div>

      {#if snapshot.subjectSrc}
        <label class="flex cursor-pointer items-center gap-2 text-xs text-foreground">
          <input
            type="checkbox"
            checked={snapshot.headline.behindSubject}
            disabled={isBusy || !snapshot.subjectVisible}
            onchange={(e) =>
              onHeadlineChange({ behindSubject: e.currentTarget.checked })}
            class="accent-primary size-3.5 rounded"
          />
          <span>{m.tools_thumbnail_layer_behind_subject_label()}</span>
        </label>
      {/if}
    </section>

    <Separator />

    <!-- 4. Subject Cutout & Harmonized Face Layer -->
    <section
      class="flex flex-col gap-3"
      aria-label={m.tools_thumbnail_layer_subject_face_title()}
    >
      <h3 class="text-xs font-semibold text-foreground">
        {m.tools_thumbnail_layer_subject_face_title()}
      </h3>

      <div class="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={isBusy || !hasRemoveBgModel}
          onclick={onRunRemoveBg}
          class="flex-1"
        >
          <ScissorsIcon data-icon="inline-start" aria-hidden="true" />
          <span>{m.tools_thumbnail_cutout_action()}</span>
        </Button>

        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={isBusy}
          onclick={onReplaceFace}
          class="flex-1"
        >
          <ImagePlusIcon data-icon="inline-start" aria-hidden="true" />
          <span>{m.tools_thumbnail_layer_face_replace_action()}</span>
        </Button>
      </div>

      {#if snapshot.subjectSrc}
        <label class="flex cursor-pointer items-center gap-2 text-xs text-foreground">
          <input
            type="checkbox"
            checked={snapshot.subjectVisible}
            disabled={isBusy}
            onchange={(e) => onToggleSubject(e.currentTarget.checked)}
            class="accent-primary size-3.5 rounded"
          />
          <span>{m.tools_thumbnail_layer_subject_toggle()}</span>
        </label>
      {/if}

      {#if snapshot.faceLayer}
        {@const face = snapshot.faceLayer}
        <div class="flex flex-col gap-2.5 rounded-lg border border-border bg-card p-3">
          <div class="flex items-center justify-between gap-2">
            <label class="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
              <input
                type="checkbox"
                checked={face.visible}
                disabled={isBusy}
                onchange={(e) =>
                  onFaceLayerChange({ visible: e.currentTarget.checked })}
                class="accent-primary size-3.5 rounded"
              />
              <span>{m.tools_thumbnail_layer_face_toggle()}</span>
            </label>

            <Button
              type="button"
              variant={face.flipX ? "secondary" : "ghost"}
              size="xs"
              aria-pressed={face.flipX}
              disabled={isBusy || !face.visible}
              onclick={() => onFaceLayerChange({ flipX: !face.flipX })}
            >
              <FlipHorizontal2Icon data-icon="inline-start" aria-hidden="true" />
              <span>{m.tools_thumbnail_layer_face_flip_action()}</span>
            </Button>
          </div>

          <div class="flex flex-col gap-1">
            <div class="flex items-center justify-between text-[11px]">
              <span class="text-muted-foreground">
                {m.tools_thumbnail_layer_face_scale_label()}
              </span>
              <span class="font-medium text-foreground tabular-nums">
                {Math.round(face.scale * 100)}%
              </span>
            </div>
            <input
              type="range"
              min="50"
              max="180"
              value={Math.round(face.scale * 100)}
              disabled={isBusy || !face.visible}
              aria-label={m.tools_thumbnail_layer_face_scale_label()}
              oninput={(e) =>
                onFaceLayerChange({ scale: Number(e.currentTarget.value) / 100 })}
              class="accent-primary h-1.5 w-full cursor-pointer disabled:opacity-50"
            />
          </div>

          <div class="flex flex-col gap-1">
            <div class="flex items-center justify-between text-[11px]">
              <span class="text-muted-foreground">
                {m.tools_thumbnail_layer_face_rim_label()}
              </span>
              <span class="font-medium text-foreground tabular-nums">
                {Math.round(face.rimLightStrength * 100)}%
              </span>
            </div>
            <input
              type="range"
              min="0"
              max="100"
              value={Math.round(face.rimLightStrength * 100)}
              disabled={isBusy || !face.visible}
              aria-label={m.tools_thumbnail_layer_face_rim_label()}
              oninput={(e) =>
                onFaceLayerChange({
                  rimLightStrength: Number(e.currentTarget.value) / 100,
                })}
              class="accent-primary h-1.5 w-full cursor-pointer disabled:opacity-50"
            />
          </div>
        </div>
      {/if}
    </section>

    <Separator />

    <!-- 5. Color Grade & Contrast -->
    <section
      class="flex flex-col gap-3"
      aria-label={m.tools_thumbnail_layer_color_title()}
    >
      <h3 class="text-xs font-semibold text-foreground">
        {m.tools_thumbnail_layer_color_title()}
      </h3>

      <div class="grid grid-cols-2 gap-1.5">
        {#each THUMBNAIL_COLOR_GRADE_VALUES as grade (grade)}
          <button
            type="button"
            aria-pressed={snapshot.colorAdjustments.grade === grade}
            disabled={isBusy}
            onclick={() => onColorGradeChange(grade)}
            class={cn(
              "rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50",
              snapshot.colorAdjustments.grade === grade
                ? "border-primary bg-primary/10 text-foreground"
                : "border-border bg-card text-muted-foreground hover:text-foreground",
            )}
          >
            {getGradeLabel(grade)}
          </button>
        {/each}
      </div>

      <div class="flex flex-col gap-1">
        <div class="flex items-center justify-between text-[11px]">
          <span class="text-muted-foreground">
            {m.tools_thumbnail_brightness_label()}
          </span>
          <span class="font-medium text-foreground tabular-nums">
            {Math.round(snapshot.colorAdjustments.brightness * 100)}%
          </span>
        </div>
        <input
          type="range"
          min="-40"
          max="40"
          value={Math.round(snapshot.colorAdjustments.brightness * 100)}
          disabled={isBusy}
          aria-label={m.tools_thumbnail_brightness_label()}
          oninput={(e) =>
            onColorAdjustmentsChange({
              brightness: Number(e.currentTarget.value) / 100,
            })}
          class="accent-primary h-1.5 w-full cursor-pointer disabled:opacity-50"
        />
      </div>

      <div class="flex flex-col gap-1">
        <div class="flex items-center justify-between text-[11px]">
          <span class="text-muted-foreground">
            {m.tools_thumbnail_contrast_label()}
          </span>
          <span class="font-medium text-foreground tabular-nums">
            {snapshot.colorAdjustments.contrast}
          </span>
        </div>
        <input
          type="range"
          min="-40"
          max="60"
          value={snapshot.colorAdjustments.contrast}
          disabled={isBusy}
          aria-label={m.tools_thumbnail_contrast_label()}
          oninput={(e) =>
            onColorAdjustmentsChange({
              contrast: Number(e.currentTarget.value),
            })}
          class="accent-primary h-1.5 w-full cursor-pointer disabled:opacity-50"
        />
      </div>
    </section>

    <Separator />

    <!-- 6. Export Format & < 2 MB Cap Guard -->
    <section
      class="flex flex-col gap-2.5"
      aria-label={m.tools_thumbnail_export_title()}
    >
      <div class="flex items-center justify-between gap-2">
        <h3 class="text-xs font-semibold text-foreground">
          {m.tools_thumbnail_export_title()}
        </h3>
        {#if exportSizeEval.bytes > 0}
          <span
            data-testid="thumbnail-export-size-badge"
            class={cn(
              "text-[11px] font-medium tabular-nums",
              exportSizeEval.status === "over_limit"
                ? "text-destructive"
                : exportSizeEval.status === "near_limit"
                  ? "text-warning"
                  : "text-muted-foreground",
            )}
          >
            {m.tools_thumbnail_export_size_label({
              size: formatBytes(exportSizeEval.bytes),
            })}
          </span>
        {/if}
      </div>

      <div
        role="group"
        aria-label={m.tools_thumbnail_export_title()}
        class="grid grid-cols-2 gap-1.5"
      >
        <button
          type="button"
          aria-pressed={exportFormat === "jpg"}
          disabled={isBusy || isExporting}
          onclick={() => onExportFormatChange("jpg")}
          class={cn(
            "rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50",
            exportFormat === "jpg"
              ? "border-primary bg-primary/10 text-foreground"
              : "border-border bg-card text-muted-foreground hover:text-foreground",
          )}
        >
          {m.tools_thumbnail_export_format_jpeg()}
        </button>

        <button
          type="button"
          aria-pressed={exportFormat === "png"}
          disabled={isBusy || isExporting}
          onclick={() => onExportFormatChange("png")}
          class={cn(
            "rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50",
            exportFormat === "png"
              ? "border-primary bg-primary/10 text-foreground"
              : "border-border bg-card text-muted-foreground hover:text-foreground",
          )}
        >
          {m.tools_thumbnail_export_format_png()}
        </button>
      </div>

      {#if exportSizeEval.requiresJpegOptimization && exportFormat === "png"}
        <div
          role="alert"
          data-testid="thumbnail-export-over-limit-alert"
          class="flex flex-col gap-2 rounded-lg border border-destructive/30 bg-destructive-subtle p-3 text-xs text-destructive-subtle-foreground"
        >
          <div class="flex items-start gap-2">
            <TriangleAlertIcon class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
            <span>{m.tools_thumbnail_export_over_limit_hint()}</span>
          </div>
          <Button
            type="button"
            variant="default"
            size="sm"
            disabled={isExporting}
            onclick={onOptimizeAsJpeg}
          >
            {m.tools_thumbnail_export_optimize_jpeg_action()}
          </Button>
        </div>
      {/if}
    </section>
  </div>
</div>
