<script lang="ts">
  import { cubicOut } from "svelte/easing";
  import { Tween } from "svelte/motion";

  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { EntityState } from "#lib/entity.svelte.js";
  import { settings } from "#lib/stores.svelte.js";
  import type { BuffDetails, Entity } from "#lib/types.ts";

  import MeterRowLabel, { getMeterRowFill } from "./MeterRowLabel.svelte";
  import BuffDetailTooltip from "./tooltips/BuffDetailTooltip.svelte";

  interface Props {
    player: Entity;
    enc: EncounterState;
    playerBuffs: Array<BuffDetails>;
    percentage: number;
  }

  let { player, enc, playerBuffs, percentage }: Props = $props();
  let entityState = new EntityState(player, enc);
  $effect(() => {
    entityState.entity = player;
    entityState.encounter = enc;
  });

  const tweenedValue = new Tween(enc.live ? 0 : percentage, {
    duration: 400,
    easing: cubicOut
  });

  let alpha = $derived(enc.live && !settings.app.meter.showClassColors ? 0 : 0.6);

  $effect(() => {
    tweenedValue.set(percentage ?? 0);
  });
</script>

<MeterRowLabel state={entityState} />
{#if playerBuffs.length > 0}
  {#each playerBuffs as buff (buff.id)}
    <td class="px-1 text-center text-sm text-neutral-200">
      {#if buff.percentage}
        <BuffDetailTooltip buffDetails={buff} />
      {/if}
    </td>
  {/each}
{/if}
<td
  class="absolute left-0 -z-10 h-7 px-2 py-1"
  style={
    getMeterRowFill(entityState, tweenedValue.current) ??
    `background-color: rgb(from ${entityState.color} r g b / ${alpha}); width: ${tweenedValue.current}%`
  }
></td>
