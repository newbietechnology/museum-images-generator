<script lang="ts">
  import { resolve } from "$app/paths";
  import { Menu } from "@lucide/svelte";
</script>

<header class="absolute left-4 top-4 z-40">
  <a
    href={resolve("/settings")}
    aria-label="Buka pengaturan"
    title="Pengaturan"
  >
    <Menu size={38} strokeWidth={2} />
  </a>
</header>
