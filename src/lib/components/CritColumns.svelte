<script module lang="ts">
  import type { EntityState } from "#lib/entity.svelte.js";
  import type { SkillState } from "#lib/skill.svelte.js";
  import { abbreviateNumber, customRound } from "#lib/utils.ts";
  import { hyperAwakeningIds } from "#lib/utils/buffs.ts";

  import { percentValue } from "./Snippets.svelte";

  type CritState = EntityState | SkillState;

  export { critTooltip };

  export const multiCritColumns = [
    {
      setting: "multiCritRate",
      headerText: "MC%",
      headerTooltip: "Multicrit %",
      value: multiCritRate
    },
    {
      setting: "multiCritDmg",
      headerText: "MCDMG",
      headerTooltip: "% Damage that Multicrit",
      value: multiCritDmg
    },
    {
      setting: "effectiveCritRate",
      headerText: "eCRIT",
      headerTooltip: "Effective Crit % (each crit tier counts separately)",
      value: effectiveCritRate
    }
  ] as const;
</script>

{#snippet multiCritRate(state: CritState)}
  {@render metric(state, state.critStats?.multiCritRate)}
{/snippet}

{#snippet multiCritDmg(state: CritState)}
  {@render metric(state, state.critStats?.multiCritDmg)}
{/snippet}

{#snippet effectiveCritRate(state: CritState)}
  {@render metric(state, state.critStats?.effectiveCritRate)}
{/snippet}

{#snippet metric(state: CritState, value: number | undefined)}
  {#if value !== undefined}
    {@render percentValue(customRound(value * 100))}
  {:else if "skill" in state && (!state.skill.hits || state.skill.special || state.skill.isHyperAwakening || hyperAwakeningIds.has(state.skill.id))}
    -
  {:else}
    N/A
  {/if}
{/snippet}

{#snippet critTooltip(state: CritState)}
  {@const stats = state.critStats}
  {#if stats}
    <span class="grid grid-cols-[repeat(5,auto)] gap-x-3 gap-y-0.5 py-1 text-right text-xs font-normal tabular-nums">
      <span class="text-left">Crit Tier</span>
      <span>Hits</span>
      <span>Hit %</span>
      <span>DMG</span>
      <span>DMG %</span>
      {#each stats.tiers as tier (tier.name)}
        <span class="text-left">{tier.name}</span>
        <span>{tier.hits.toLocaleString()}</span>
        <span>{customRound((tier.hits / stats.hits) * 100)}%</span>
        <span>{abbreviateNumber(tier.damage)}</span>
        <span>{stats.damage > 0 ? customRound((tier.damage / stats.damage) * 100) : 0}%</span>
      {/each}
    </span>
  {:else}
    Multi-crit data unavailable
  {/if}
{/snippet}
