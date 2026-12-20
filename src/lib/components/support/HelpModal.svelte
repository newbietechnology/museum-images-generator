<script lang="ts">
  import { page } from "$app/state";
  import CircleCheckBigIcon from "@lucide/svelte/icons/circle-check-big";
  import ImagePlusIcon from "@lucide/svelte/icons/image-plus";
  import XIcon from "@lucide/svelte/icons/x";
  import * as m from "$lib/paraglide/messages";
  import { Button } from "$lib/components/ui/button/index.js";
  import * as Dialog from "$lib/components/ui/dialog/index.js";
  import {
    isIpcAppError,
    pickFilesDialog,
    submitSupportTicket,
  } from "$lib/ipc";
  import { settingsStore } from "$lib/stores";
  import type { SupportTicketResponse } from "$lib/types/ipc";
  import { getBasename } from "$lib/utils/files";
  import {
    MAX_SUPPORT_DESCRIPTION_LEN,
    MAX_SUPPORT_EMAIL_LEN,
    SUPPORT_IMAGE_EXTENSIONS,
    validateSupportForm,
  } from "$lib/utils/support";

  let { open = $bindable(false) }: { open?: boolean } = $props();

  let email = $state("");
  let description = $state("");
  let imagePath = $state<string | null>(null);
  let includeLog = $state(true);
  let submitting = $state(false);
  let showValidation = $state(false);
  let touchedEmail = $state(false);
  let touchedDescription = $state(false);
  let submitError = $state<string | null>(null);
  let submittedResponse = $state<SupportTicketResponse | null>(null);

  const validation = $derived(validateSupportForm(email, description));
  const showEmailError = $derived(
    (showValidation || touchedEmail) && validation.emailInvalid,
  );
  const showDescriptionError = $derived(
    (showValidation || touchedDescription) && validation.descriptionRequired,
  );
  const attachmentLabel = $derived(imagePath ? getBasename(imagePath) : null);

  function resetForm(): void {
    email = "";
    description = "";
    imagePath = null;
    includeLog = true;
    submitting = false;
    showValidation = false;
    touchedEmail = false;
    touchedDescription = false;
    submitError = null;
    submittedResponse = null;
  }

  function handleOpenChange(nextOpen: boolean): void {
    open = nextOpen;
    if (!nextOpen && !submitting) {
      resetForm();
    }
  }

  async function handlePickScreenshot(): Promise<void> {
    if (submitting) {
      return;
    }

    const selected = await pickFilesDialog({
      multiple: false,
      extensions: SUPPORT_IMAGE_EXTENSIONS,
    });

    if (selected.length > 0) {
      imagePath = selected[0] ?? null;
    }
  }

  function handleClearScreenshot(): void {
    imagePath = null;
  }

  async function handleSubmit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (submitting) {
      return;
    }

    showValidation = true;
    submitError = null;

    if (!validation.isValid) {
      return;
    }

    submitting = true;
    try {
      const response = await submitSupportTicket({
        email: email.trim(),
        description: description.trim(),
        imagePath,
        activeRoute: page.url.pathname || "/",
        includeLog,
        activeLanguage: settingsStore.locale,
        activeTheme: settingsStore.theme,
        activeProfile: settingsStore.settings.execution_provider,
      });
      submittedResponse = response;
    } catch (err) {
      submitError = isIpcAppError(err)
        ? err.message
        : m.errors_support_submit_message();
    } finally {
      submitting = false;
    }
  }
</script>

<Dialog.Root bind:open onOpenChange={handleOpenChange}>
  <Dialog.Content class="max-h-[90vh] overflow-y-auto">
    <Dialog.Header>
      <Dialog.Title>{m.common_help_modal_title()}</Dialog.Title>
      <Dialog.Description>
        {m.common_help_modal_description()}
      </Dialog.Description>
    </Dialog.Header>

    {#if submittedResponse}
      <div
        class="bg-muted/50 border-border flex flex-col items-center gap-3 rounded-lg border p-5 text-center"
        role="status"
      >
        <CircleCheckBigIcon class="text-primary size-10" aria-hidden="true" />
        <div class="flex flex-col gap-1">
          <h3 class="text-foreground text-base font-semibold">
            {m.common_help_success_title()}
          </h3>
          <p class="text-muted-foreground text-sm">
            {m.common_help_success_body({
              ticketId: submittedResponse.ticketId,
            })}
          </p>
          {#if submittedResponse.mode === "mock"}
            <p class="text-muted-foreground text-xs">
              {m.common_help_success_mock_note()}
            </p>
          {/if}
        </div>
      </div>

      <Dialog.Footer>
        <Button type="button" onclick={() => handleOpenChange(false)}>
          {m.common_action_close()}
        </Button>
      </Dialog.Footer>
    {:else}
      <form class="flex flex-col gap-4" onsubmit={handleSubmit} novalidate>
        <div class="flex flex-col gap-1.5">
          <label
            for="help-modal-email"
            class="text-foreground text-sm font-medium"
          >
            {m.common_help_email_label()}
          </label>
          <input
            id="help-modal-email"
            type="email"
            autocomplete="email"
            maxlength={MAX_SUPPORT_EMAIL_LEN}
            bind:value={email}
            onblur={() => (touchedEmail = true)}
            placeholder={m.common_help_email_placeholder()}
            aria-invalid={showEmailError}
            aria-describedby={showEmailError
              ? "help-modal-email-error"
              : undefined}
            disabled={submitting}
            class="border-input bg-background text-foreground placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-ring/50 aria-invalid:border-destructive flex h-9 w-full rounded-md border px-3 py-1 text-sm shadow-xs transition-colors outline-none focus-visible:ring-[3px] disabled:cursor-not-allowed disabled:opacity-50"
          />
          {#if showEmailError}
            <p
              id="help-modal-email-error"
              class="text-destructive text-xs"
              role="alert"
            >
              {m.common_help_email_invalid()}
            </p>
          {/if}
        </div>

        <div class="flex flex-col gap-1.5">
          <label
            for="help-modal-description"
            class="text-foreground text-sm font-medium"
          >
            {m.common_help_description_label()}
          </label>
          <textarea
            id="help-modal-description"
            rows={4}
            maxlength={MAX_SUPPORT_DESCRIPTION_LEN}
            bind:value={description}
            onblur={() => (touchedDescription = true)}
            placeholder={m.common_help_description_placeholder()}
            aria-invalid={showDescriptionError}
            aria-describedby={showDescriptionError
              ? "help-modal-description-error"
              : undefined}
            disabled={submitting}
            class="border-input bg-background text-foreground placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-ring/50 aria-invalid:border-destructive flex min-h-24 w-full resize-y rounded-md border px-3 py-2 text-sm shadow-xs transition-colors outline-none focus-visible:ring-[3px] disabled:cursor-not-allowed disabled:opacity-50"
          ></textarea>
          {#if showDescriptionError}
            <p
              id="help-modal-description-error"
              class="text-destructive text-xs"
              role="alert"
            >
              {m.common_help_description_required()}
            </p>
          {/if}
        </div>

        <div class="flex flex-col gap-1.5">
          <span class="text-foreground text-sm font-medium">
            {m.common_help_screenshot_label()}
          </span>
          <div class="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={submitting}
              onclick={handlePickScreenshot}
            >
              <ImagePlusIcon class="size-4" aria-hidden="true" />
              {m.common_help_screenshot_pick()}
            </Button>

            {#if attachmentLabel}
              <div
                class="bg-secondary text-secondary-foreground flex max-w-full items-center gap-1.5 rounded-md px-2.5 py-1 text-xs"
              >
                <span class="truncate">{attachmentLabel}</span>
                <button
                  type="button"
                  onclick={handleClearScreenshot}
                  disabled={submitting}
                  aria-label={m.common_help_screenshot_clear_aria()}
                  class="text-muted-foreground hover:text-foreground inline-flex size-4 shrink-0 items-center justify-center rounded-xs transition-colors"
                >
                  <XIcon class="size-3.5" aria-hidden="true" />
                </button>
              </div>
            {/if}
          </div>
        </div>

        <div
          class="bg-muted/40 border-border flex flex-col gap-1.5 rounded-lg border p-3"
        >
          <label
            for="help-modal-include-log"
            class="text-foreground flex cursor-pointer items-center gap-2 text-sm font-medium"
          >
            <input
              id="help-modal-include-log"
              type="checkbox"
              bind:checked={includeLog}
              disabled={submitting}
              class="accent-primary size-4 rounded border"
            />
            <span>{m.common_help_include_log_label()}</span>
          </label>
          <p class="text-muted-foreground text-xs leading-relaxed">
            {m.common_help_privacy_note()}
          </p>
        </div>

        {#if submitError}
          <div
            class="bg-destructive/10 border-destructive/30 text-destructive flex flex-col gap-0.5 rounded-lg border p-3 text-xs"
            role="alert"
          >
            <span class="font-semibold">{m.common_help_error_title()}</span>
            <span>{submitError}</span>
          </div>
        {/if}

        <Dialog.Footer>
          <Button
            type="button"
            variant="outline"
            disabled={submitting}
            onclick={() => handleOpenChange(false)}
          >
            {m.common_action_cancel()}
          </Button>
          <Button type="submit" disabled={submitting}>
            {submitting
              ? m.common_help_submitting_status()
              : m.common_help_submit_action()}
          </Button>
        </Dialog.Footer>
      </form>
    {/if}
  </Dialog.Content>
</Dialog.Root>
