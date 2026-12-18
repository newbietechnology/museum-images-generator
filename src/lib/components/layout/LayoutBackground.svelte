<script lang="ts">
    import Navbar from "../Navbar.svelte";
    import LayoutDecorations from "./LayoutDecorations.svelte";
</script>

<main
    class="relative flex min-h-screen justify-center overflow-hidden bg-background text-foreground"
>
    <Navbar />
    <LayoutDecorations />
    <slot />
</main>
