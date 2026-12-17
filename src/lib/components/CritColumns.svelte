<script module lang="ts">
  import type { EntityState } from "#lib/entity.svelte.js";
  import type { SkillState } from "#lib/skill.svelte.js";
  import { abbreviateNumber, customRound } from "#lib/utils.ts";

  import QuickTooltip from "./QuickTooltip.svelte";
  import { percentValue } from "./Snippets.svelte";

  type CritState = EntityState | SkillState;

  export { critTooltip };

  export const multiCritColumns = [
    {
      setting: "multiCritRate",
      headerText: "MC%",
      headerTooltip: "Multicrit % (hits that crit twice or more)",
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
      headerTooltip: "Effective Crit % (crits per hit, counting a double crit as two and a triple as three)",
      value: effectiveCritRate
    }
  ] as const;
</script>

{#snippet multiCritRate(state: CritState)}
  {#if state.critStats}
    <QuickTooltip tooltip={critTooltip} tooltipProps={state.critStats}>
      {@render metric(state.critStats.multiCritRate)}
    </QuickTooltip>
  {:else}
    -
  {/if}
{/snippet}

{#snippet multiCritDmg(state: CritState)}
  {@render metric(state.critStats?.multiCritDmg)}
{/snippet}

{#snippet effectiveCritRate(state: CritState)}
  {@render metric(state.critStats?.effectiveCritRate)}
{/snippet}

{#snippet metric(value: number | undefined)}
  {#if value !== undefined}
    {@render percentValue(customRound(value * 100))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet critTooltip(stats: NonNullable<CritState["critStats"]>)}
  <span class="grid grid-cols-[repeat(5,auto)] gap-x-3 gap-y-0.5 py-1 text-right text-xs font-normal tabular-nums">
    <span class="text-left">Crit Tier</span>
    <span>Hits</span>
    <span>Hit %</span>
    <span>DMG</span>
    <span>DMG %</span>
    {#each stats.tiers.filter((row, index) => index < 2 || row.hits > 0) as tier (tier.name)}
      <span class="text-left">{tier.name}</span>
      <span>{tier.hits.toLocaleString()}</span>
      <span>{customRound((tier.hits / stats.hits) * 100)}%</span>
      <span>{abbreviateNumber(tier.damage)}</span>
      <span>{stats.damage > 0 ? customRound((tier.damage / stats.damage) * 100) : 0}%</span>
    {/each}
  </span>
{/snippet}
