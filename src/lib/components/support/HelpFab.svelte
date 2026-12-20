<script lang="ts">
  import CircleQuestionMarkIcon from "@lucide/svelte/icons/circle-question-mark";
  import * as m from "$lib/paraglide/messages";
  import { Button } from "$lib/components/ui/button/index.js";
  import HelpModal from "./HelpModal.svelte";

  let open = $state(false);
</script>

<Button
  type="button"
  size="icon-lg"
  variant="default"
  class="fixed right-4 bottom-4 z-50 size-12 rounded-full shadow-lg"
  aria-label={m.common_help_fab_aria()}
  title={m.common_help_fab_tooltip()}
  onclick={() => (open = true)}
>
  <CircleQuestionMarkIcon class="size-5" aria-hidden="true" />
</Button>

<HelpModal bind:open />
