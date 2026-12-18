<script lang="ts">
  import type { StatusEffect } from "#lib/types.ts";

  import BuffTooltip from "./tooltips/BuffTooltip.svelte";

  interface Props {
    buffs: Map<number, StatusEffect>;
    compact: boolean;
  }

  let { buffs, compact }: Props = $props();
  let width = $derived(
    compact ? `${Math.max(3.8, buffs.size * 1.55 + 0.5)}em` : `${Math.max(3.5, buffs.size * 1.5 + 1)}rem`
  );
</script>

<th style="width: {width}">
  <div class="flex justify-center {compact ? 'gap-[.3em]' : 'space-x-1'}">
    {#each [...buffs] as [id, buff] (id)}
      <BuffTooltip {buff} size={compact ? "size-[1.25em]" : "size-5"} />
    {/each}
  </div>
</th>
