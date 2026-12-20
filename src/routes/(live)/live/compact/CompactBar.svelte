<script lang="ts">
  import { cubicOut } from "svelte/easing";
  import { Tween } from "svelte/motion";

  let { width }: { width: number } = $props();

  const fill = new Tween(0, { duration: 400, easing: cubicOut });
  $effect(() => {
    fill.target = width;
  });
</script>

<span class="fill absolute inset-y-0 left-0 -z-1" style:width="{fill.current}%"></span>

<style>
  .fill {
    background: rgb(from var(--bar) r g b / var(--bar-opacity));
    border-left: 2px solid var(--bar);
  }
</style>
