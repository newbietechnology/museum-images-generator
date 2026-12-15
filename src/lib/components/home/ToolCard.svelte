<script lang="ts">
  import { Card, CardContent } from "$lib/components/ui/card";
  import type { ToolDefinition } from "./tool-catalog";

  let { tool }: { tool: ToolDefinition } = $props();

  const colorStyles = {
    lavender: "border-[#eadbff] bg-[#f5efff] text-[#493271]",
    peach: "border-[#ffddc6] bg-[#fff2e8] text-[#78452e]",
    blue: "border-[#d3e4ff] bg-[#ebf4ff] text-[#30517c]",
    pink: "border-[#f8d7e8] bg-[#fff0f7] text-[#80345e]",
    green: "border-[#d6efdf] bg-[#edf9f0] text-[#326347]",
    yellow: "border-[#f4e5b9] bg-[#fff8e4] text-[#73531b]",
  };
</script>

<Card
  class={`flex flex-col items-center gap-2 rounded-lg border px-5 py-8 cursor-pointer ${colorStyles[tool.color]}`}
  onclick={() => {
    window.location.href = tool.route;
  }}
>
  <CardContent class="flex flex-col items-center gap-5 px-0">
    <div
      class="relative grid place-items-center text-[#8270e8]"
      aria-hidden="true"
    >
      <span
        class="absolute right-1 top-1 size-3 [clip-path:polygon(50%_0,62%_38%,100%_50%,62%_62%,50%_100%,38%_62%,0_50%,38%_38%)] bg-[#ffa982]"
      ></span>
      <img
        src={tool.image}
        alt={tool.title}
        class="w-full h-full object-contain"
      />
    </div>
    <h2 class="m-0 text-[1rem] font-bold leading-snug">{tool.title}</h2>
  </CardContent>
</Card>
