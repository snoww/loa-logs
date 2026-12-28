<script lang="ts">
  import { onMount } from "svelte";

  import Toaster from "#lib/components/Toaster.svelte";
  import { settings } from "#lib/stores.svelte.ts";
  import { setup } from "#lib/utils/setup.ts";

  let { children }: { children?: import("svelte").Snippet } = $props();

  onMount(() => {
    setup();
  });
</script>

<Toaster />
<div
  class="live-meter h-screen min-h-screen overflow-hidden {settings.app.general.transparent
    ? 'bg-neutral-900/25'
    : 'bg-neutral-900/95'}"
>
  {@render children?.()}
</div>

<style lang="postcss">
  :global(.live-meter *, .noscroll) {
    -ms-overflow-style: none;
    scrollbar-width: auto;
  }
  :global(.live-meter *::-webkit-scrollbar, .noscroll::-webkit-scrollbar) {
    display: none;
  }
</style>
