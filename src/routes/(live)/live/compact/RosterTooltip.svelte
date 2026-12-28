<script module lang="ts">
  // Brand uses a class-specific status icon. The other three buffs share icons across supports.
  const brandIcons: Record<number, string> = {
    105: "buff_67.png",
    113: "buff_67.png",
    204: "buff_60.png",
    602: "buff_498.png"
  };

  export function getBuffIcons(classId: number) {
    return ["buff_837.png", brandIcons[classId], "buff_838.png", "buff_839.png"];
  }

  export const buffNames = ["Attack power", "Brand", "Identity", "T skill"];

  function rate(value: number | null) {
    if (value == null) return "-";
    return value > 0 && value < 0.005 ? "<0.01%" : value.toFixed(2) + "%";
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";

  import { type CompactColumn, compactColumns, type SharedColumnId } from "#lib/compactColumns.ts";
  import { skillInterruptsTooltip } from "#lib/components/DamageMeterColumns.svelte";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { renderArkGridIndex } from "#lib/components/tooltips/ArkPassiveTooltip.svelte";
  import { playerName } from "#lib/components/tooltips/ClassTooltip.svelte";
  import { supportBuffPerformance } from "#lib/constants/support.ts";
  import { getSkillIcon, normalizeIlvl } from "#lib/utils.ts";
  import { getArkGridOrderNames } from "#lib/utils/arkGrid.ts";

  import type { Row } from "./metrics.ts";

  interface Props {
    row: Row;
    metric: "player" | Exclude<CompactColumn, SharedColumnId> | number;
    class?: string;
    children: Snippet;
  }

  let { row, metric, class: triggerClass, children }: Props = $props();
  const state = $derived(row.state);
  const entity = $derived(state.entity);
  const enc = $derived(state.encounter);
  const buffPerformance = $derived.by(() => {
    const local = entity.name === enc.localPlayer && enc.encounter?.localSupportBuffs;
    if (local) return supportBuffPerformance(local.ap, local.brand, local.identity) * 100;

    // Party coverage is already in percent, unlike the local Personal Best ratios.
    const [ap, brand, identity] = row.buffs;
    if (ap == null || brand == null || identity == null) return null;
    return supportBuffPerformance(ap, brand, identity);
  });
  const hasTooltip = $derived.by(() => {
    if (typeof metric === "number") return row.buffs[metric] != null;
    if (metric === "player" || metric === "dps") return true;
    return row[metric] != null && metric !== "counters";
  });
</script>

{#snippet player()}
  {const passive = $derived(entity.arkPassiveData)}
  {const grid = $derived(passive?.arkGridOrder)}
  <div class={["player grid gap-1", grid && row.isPlayer && !row.isSupport && "split"]}>
    <div class="col-span-full flex items-baseline justify-between gap-3">
      {@render playerName(state)}
      {#if entity.combatPower}
        <span>{normalizeIlvl(entity.combatPower)} <span class="text-meter-muted">CP</span></span>
      {/if}
    </div>
    {#if row.isSupport}
      <div class="flex justify-between gap-3">
        <span class="text-meter-muted">Buff performance</span>
        <span>{buffPerformance == null ? "-" : `${buffPerformance.toFixed(1)}%`}</span>
      </div>
    {:else if row.isPlayer}
      {const columns = $derived(compactColumns(enc.curSettings.positionalDmgPercent))}
      <div class="col-span-full grid grid-cols-4 gap-3 text-center">
        {#each ["AP", "Brand", "Identity", "T skill"] as label, i (label)}
          <span><span class="block text-meter-muted">{label}</span>{rate(row.buffs[i])}</span>
        {/each}
      </div>
      <div class="positions flex justify-between gap-2">
        <span><span class="text-meter-muted">{columns.fa.label}</span> {rate(row.fa)}</span>
        <span><span class="text-meter-muted">{columns.ba.label}</span> {rate(row.ba)}</span>
      </div>
    {/if}
    {#if grid}
      {const names = $derived(getArkGridOrderNames(passive?.enlightenment))}
      <div class="cores grid grid-cols-[auto_1fr] gap-x-3 border-t border-white/10 pt-1">
        <span class="text-meter-muted">Ark Grid</span>
        <div class="grid grid-cols-[auto_1fr] items-center gap-x-1">
          {#each [grid.sun, grid.moon, grid.star] as index, i (i)}
            {@render renderArkGridIndex(index, true)}
            <span>{index ? (names?.[i][index - 1] ?? "") : ""}</span>
          {/each}
        </div>
      </div>
    {/if}
  </div>
{/snippet}

{#snippet tooltip()}
  {#if metric === "player"}
    {@render player()}
  {:else if typeof metric === "number"}
    {const icon = $derived(getBuffIcons(entity.classId)[metric])}
    <div class="flex items-center gap-1">
      {#if icon}<img src={getSkillIcon(icon)} alt="" class="size-[1.3em]" />{/if}
      <span class="text-meter-accent">{buffNames[metric]}</span>
      <span class="ml-1">{rate(row.buffs[metric])}</span>
    </div>
  {:else if metric === "fa" || metric === "ba"}
    <div class="grid grid-cols-[auto_1fr] gap-x-3 text-right">
      <span class="text-left text-meter-muted">{compactColumns(true)[metric].label}</span>
      {rate(metric === "fa" ? state.fadRate : state.badRate)}
      <span class="text-left text-meter-muted">{compactColumns(false)[metric].label}</span>
      {rate(metric === "fa" ? state.faRate : state.baRate)}
    </div>
  {:else if metric === "interrupts"}
    {@render skillInterruptsTooltip(state)}
  {:else if metric === "stagger"}
    <span class="text-meter-muted">Stagger</span> {row.stagger?.toLocaleString()}
  {:else if metric === "crit"}
    <span class="text-meter-muted">Crit</span> {rate(row.crit)}
  {:else if metric === "ndps" || metric === "rdps"}
    {const label = $derived(metric === "ndps" ? "nDPS" : "rDPS")}
    <div><span class="text-meter-muted">{label}</span> {state[metric].toLocaleString()}</div>
    <div><span class="text-meter-muted">Self DMG</span> {state.baseDamage.toLocaleString()}</div>
    {#if metric === "rdps"}
      <div><span class="text-meter-muted">Outgoing</span> {entity.damageStats.rdpsDamageGiven.toLocaleString()}</div>
    {/if}
  {:else if metric === "dps"}
    <div><span class="text-meter-muted">DPS</span> {(enc.duration > 0 ? state.dps : 0).toLocaleString()}</div>
    <div><span class="text-meter-muted">DMG</span> {state.damageDealt.toLocaleString()}</div>
  {:else if metric === "damage" || metric === "share"}
    <div><span class="text-meter-muted">DMG</span> {row.damage.toLocaleString()}</div>
    <div><span class="text-meter-muted">Raid share</span> {rate(row.share)}</div>
  {:else if metric !== "counters"}
    {metric satisfies never}
  {/if}
{/snippet}

{#if !hasTooltip}
  <span class={triggerClass}>{@render children()}</span>
{:else}
  <QuickTooltip {tooltip} class={triggerClass} placement={metric === "player" ? "right" : undefined}>
    {@render children()}
  </QuickTooltip>
{/if}

<style>
  @media (height < 190px) {
    .player {
      font-size: min(1em, 12px);
      line-height: 1.15;
      row-gap: 2px;
    }
  }

  @media (height < 140px) {
    .player {
      line-height: 1.1;
      row-gap: 1px;
    }

    .split {
      grid-template-columns: auto auto;
      column-gap: 1em;
    }

    .split .positions {
      flex-direction: column;
      justify-content: space-evenly;
      gap: 0;
    }

    .split .cores {
      display: block;
      padding: 0;
      border: none;
    }

    .split .cores > span {
      display: none;
    }
  }
</style>
