<script lang="ts">
  import { Cpu, ShieldCheck, Sparkles } from "@lucide/svelte";
  import * as Card from "$lib/components/ui/card";
  import * as m from "$lib/paraglide/messages";

  interface Props {
    appVersion?: string;
  }

  let { appVersion = "0.1.0" }: Props = $props();

  const thirdPartyLicenses = [
    { name: "Tauri 2", license: "MIT / Apache-2.0" },
    { name: "Svelte 5 & SvelteKit", license: "MIT" },
    { name: "ONNX Runtime (ort)", license: "MIT / Apache-2.0" },
    { name: "BiRefNet-lite", license: "MIT" },
    { name: "Real-ESRGAN General x4v3", license: "BSD-3-Clause" },
    { name: "OpenCV YuNet Face Detection", license: "MIT" },
    { name: "SmolVLM-500M-Instruct", license: "Apache-2.0" },
  ] as const;
</script>

<section class="flex flex-col gap-5" aria-label={m.settings_tab_about()}>
  <Card.Root>
    <Card.Header class="flex flex-row flex-wrap items-start justify-between gap-4">
      <div class="flex items-start gap-3.5">
        <div
          class="flex size-12 shrink-0 items-center justify-center rounded-xl border border-tool-yellow-border bg-tool-yellow-bg text-tool-green-fg"
          aria-hidden="true"
        >
          <Sparkles class="size-6" />
        </div>
        <div class="flex flex-col gap-1">
          <div class="flex flex-wrap items-center gap-2">
            <Card.Title>{m.settings_about_app_name()}</Card.Title>
            <span
              class="inline-flex items-center rounded-full border border-border bg-muted px-2.5 py-0.5 text-xs font-semibold text-muted-foreground"
            >
              {m.settings_about_version_label()}: v{appVersion}
            </span>
          </div>
          <Card.Description>
            {m.settings_about_description()}
          </Card.Description>
        </div>
      </div>
    </Card.Header>

    <Card.Content class="flex flex-col gap-3">
      <div class="flex flex-wrap items-center gap-2 rounded-lg border border-border bg-muted/50 px-3.5 py-2.5 text-xs">
        <Cpu class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        <span class="font-semibold text-foreground">
          {m.settings_about_engine_label()}:
        </span>
        <span class="text-muted-foreground">
          {m.settings_about_engine_value()}
        </span>
      </div>

      <div class="flex items-start gap-2 rounded-lg border border-success/30 bg-success-subtle px-3.5 py-2.5 text-xs font-medium text-success-subtle-foreground">
        <ShieldCheck class="mt-0.5 size-4 shrink-0" aria-hidden="true" />
        <span>{m.settings_about_privacy_note()}</span>
      </div>
    </Card.Content>
  </Card.Root>

  <Card.Root>
    <Card.Header>
      <Card.Title>{m.settings_about_licenses_title()}</Card.Title>
      <Card.Description>
        {m.settings_about_licenses_description()}
      </Card.Description>
    </Card.Header>
    <Card.Content>
      <ul class="flex flex-col divide-y divide-border rounded-xl border border-border">
        {#each thirdPartyLicenses as item (item.name)}
          <li class="flex flex-wrap items-center justify-between gap-2 px-4 py-3 text-sm">
            <span class="font-medium text-foreground">{item.name}</span>
            <span class="rounded-full bg-muted px-2.5 py-0.5 text-xs font-medium text-muted-foreground">
              {item.license}
            </span>
          </li>
        {/each}
      </ul>
    </Card.Content>
  </Card.Root>
</section>
