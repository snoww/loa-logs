<script lang="ts">
  import { cubicOut } from "svelte/easing";
  import { Tween } from "svelte/motion";

  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { EntityState } from "#lib/entity.svelte.js";
  import { settings } from "#lib/stores.svelte.js";
  import type { Entity } from "#lib/types.ts";
  import { rgbLinearShadeAdjust } from "#lib/utils.ts";

  import { getMeterRowFill } from "./MeterRowLabel.svelte";
  import QuickTooltip from "./QuickTooltip.svelte";
  import { damageValue } from "./Snippets.svelte";
  import ArkPassiveTooltip from "./tooltips/ArkPassiveTooltip.svelte";

  interface Props {
    enc: EncounterState;
    boss: Entity;
    width: number;
    index: number;
  }

  let { enc, boss, width, index }: Props = $props();
  let entityState = new EntityState(boss, enc);
  $effect(() => {
    entityState.entity = boss;
    entityState.encounter = enc;
  });

  const tweenedValue = new Tween(enc.live ? 0 : width, {
    duration: 400,
    easing: cubicOut
  });

  $effect(() => {
    tweenedValue.set(width ?? 0);
  });

  let color = "#164e63";
</script>

<td colspan={enc.compactMeter ? 1 : 2} class="px-2">
  <div class="flex truncate {enc.compactMeter ? 'px-[.45em]' : ''}">
    {#if enc.compactMeter}
      <QuickTooltip tooltip={boss.name} class="truncate">{boss.name}</QuickTooltip>
    {:else}
      <ArkPassiveTooltip state={entityState} />
    {/if}
  </div>
</td>
<td class="px-1 text-center">
  <QuickTooltip tooltip={entityState.damageDealt.toLocaleString()}>
    {@render damageValue(entityState.damageDealtString)}
  </QuickTooltip>
</td>
<td class="px-1 text-center" class:font-semibold={enc.compactMeter} class:text-meter-text={enc.compactMeter}>
  <QuickTooltip tooltip={entityState.dps.toLocaleString()}>
    {@render damageValue(entityState.dpsString)}
  </QuickTooltip>
</td>
<td
  class="absolute left-0 -z-10 h-7 px-2 py-1"
  style={getMeterRowFill(entityState, tweenedValue.current) ??
    `background-color: ${
      index % 2 === 1 && settings.app.general.splitLines
        ? rgbLinearShadeAdjust(color, -0.2, 0.6)
        : `rgb(from ${color} r g b / 0.6)`
    }; width: ${tweenedValue.current}%`}
></td>
