<script lang="ts">
  import { flip } from "svelte/animate";

  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { EntityState } from "#lib/entity.svelte.js";
  import { settings } from "#lib/stores.svelte.js";
  import type { Entity } from "#lib/types.ts";

  import Back from "./Back.svelte";
  import BossBreakdownRow from "./BossBreakdownRow.svelte";
  import QuickTooltip from "./QuickTooltip.svelte";

  interface Props {
    enc: EncounterState;
    boss: Entity;
    handleRightClick: () => void;
  }

  let { enc, boss, handleRightClick }: Props = $props();
  const compact = $derived(enc.compactMeter);
  let entityState = new EntityState(boss, enc);
  $effect(() => {
    entityState.entity = boss;
    entityState.encounter = enc;
  });
</script>

<table class="relative isolate w-full table-fixed {compact ? 'compact-table min-w-[22.5em]' : ''}">
  <thead class="sticky top-0 z-40 h-6 {enc.live ? 'sticky top-0 backdrop-blur-lg' : ''}">
    <tr class="bg-neutral-900 tracking-tighter">
      <th class="px-2 font-normal {compact ? 'w-full text-left' : 'w-7'}">
        <Back {handleRightClick} />
      </th>
      {#if !compact}
        <th class="w-14 px-2 text-left font-normal"></th>
        <th class="w-full"></th>
      {/if}
      <th class="font-normal {compact ? 'w-[4.4em]' : 'w-12'}">
        <QuickTooltip tooltip="Damage Dealt">DMG</QuickTooltip>
      </th>
      <th class="font-normal {compact ? 'w-[4.4em]' : 'w-12'}">
        <QuickTooltip tooltip="Damage per second">DPS</QuickTooltip>
      </th>
      <th class="font-normal {compact ? 'w-[4em]' : 'w-10'}">
        <QuickTooltip tooltip="Damage Percentage">D%</QuickTooltip>
      </th>
      <th class="font-normal {compact ? 'w-[3.2em]' : 'w-10'}">
        <QuickTooltip tooltip="Total Casts">Casts</QuickTooltip>
      </th>
      <th class="font-normal {compact ? 'w-[3.2em]' : 'w-10'}">
        <QuickTooltip tooltip="Casts per minute">CPM</QuickTooltip>
      </th>
    </tr>
  </thead>
  <tbody oncontextmenu={handleRightClick} class={["relative z-10", !compact && "text-neutral-200"]}>
    {#if boss}
      {#each entityState.skills as skill, i (skill.id)}
        <tr
          class="h-7 px-2 py-1 text-xxs {settings.app.general.underlineHovered ? 'hover:underline' : ''}"
          animate:flip={{ duration: 200 }}
        >
          <BossBreakdownRow {entityState} {skill} width={entityState.skillDamagePercentages[i]} index={i} />
        </tr>
      {/each}
    {/if}
  </tbody>
</table>
