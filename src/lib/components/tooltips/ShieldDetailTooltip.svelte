<script lang="ts">
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import type { ShieldDetails } from "#lib/types.ts";
  import { abbreviateNumberSplit, getSkillIcon } from "#lib/utils.ts";

  interface Props {
    shieldDetails: ShieldDetails;
  }

  let { shieldDetails }: Props = $props();
  let shield = $derived(abbreviateNumberSplit(shieldDetails.total));
</script>

{#snippet tooltip()}
  <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
    {#each shieldDetails.buffs as buff}
      {const shield = $derived(abbreviateNumberSplit(buff.value))}
      <div class="flex items-center">
        <img src={getSkillIcon(buff.icon)} alt={buff.icon} class="mr-1 size-5 rounded-sm" />
        {shield[0]}<span class="text-xxs text-neutral-300">{shield[1]}</span>
      </div>
    {/each}
  </div>
{/snippet}

<QuickTooltip {tooltip}>
  <div class="relative z-20">{shield[0]}<span class="text-xxs text-neutral-300">{shield[1]}</span></div>
</QuickTooltip>
