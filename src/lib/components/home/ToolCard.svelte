<script lang="ts">
  import { Card, CardContent } from "$lib/components/ui/card";
  import type { ToolDefinition } from "./tool-catalog";

  let { tool }: { tool: ToolDefinition } = $props();

  const colorStyles: Record<ToolDefinition["color"], string> = {
    lavender:
      "border-tool-lavender-border bg-tool-lavender-bg text-tool-lavender-fg",
    peach: "border-tool-peach-border bg-tool-peach-bg text-tool-peach-fg",
    blue: "border-tool-blue-border bg-tool-blue-bg text-tool-blue-fg",
    pink: "border-tool-pink-border bg-tool-pink-bg text-tool-pink-fg",
    green: "border-tool-green-border bg-tool-green-bg text-tool-green-fg",
    yellow: "border-tool-yellow-border bg-tool-yellow-bg text-tool-yellow-fg",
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
      class="relative grid place-items-center text-tool-icon-accent"
      aria-hidden="true"
    >
      <span
        class="absolute right-1 top-1 size-3 [clip-path:polygon(50%_0,62%_38%,100%_50%,62%_62%,50%_100%,38%_62%,0_50%,38%_38%)] bg-tool-sparkle"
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
