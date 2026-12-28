<script lang="ts">
  import { cubicOut } from "svelte/easing";
  import { Tween } from "svelte/motion";

  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { EntityState } from "#lib/entity.svelte.js";
  import { settings } from "#lib/stores.svelte.js";
  import type { Entity } from "#lib/types.ts";

  import MeterRowLabel, { getMeterRowFill } from "./MeterRowLabel.svelte";
  import ClassTooltip from "./tooltips/ClassTooltip.svelte";

  interface Props {
    enc: EncounterState;
    player: Entity;
    width: number;
  }

  let { enc, player, width }: Props = $props();
  let entityState = new EntityState(player, enc);
  $effect(() => {
    entityState.entity = player;
    entityState.encounter = enc;
  });

  const tweenedValue = new Tween(enc.live ? 0 : width, {
    duration: 400,
    easing: cubicOut
  });

  $effect(() => {
    tweenedValue.set(width ?? 0);
  });

  let alpha = $derived(enc.live && !settings.app.meter.showClassColors ? 0 : 0.6);
</script>

{#if enc.compactMeter}
  <MeterRowLabel state={entityState} />
{:else}
  <td class="pl-1">
    <ClassTooltip entity={player} />
  </td>
  <td colspan="2">
    <div class="flex truncate">
      <QuickTooltip tooltip={entityState.name}>
        {entityState.name}
      </QuickTooltip>
    </div>
  </td>
{/if}
<td class={enc.compactMeter ? "text-center font-semibold text-meter-text" : "pr-2 pl-1 text-right"}>
  <QuickTooltip tooltip={player.damageStats.damageTaken.toLocaleString()}>
    {entityState.damageTakenString[0]}<span class="text-xxs text-gray-300">{entityState.damageTakenString[1]}</span>
  </QuickTooltip>
</td>
<td
  class="absolute left-0 -z-10 h-7 px-2 py-1"
  style={
    getMeterRowFill(entityState, tweenedValue.current) ??
    `background-color: rgb(from ${entityState.color} r g b / ${alpha}); width: ${tweenedValue.current}%`
  }
></td>
