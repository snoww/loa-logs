<script lang="ts">
  import { untrack } from "svelte";
  import { flip } from "svelte/animate";

  import { type CompactColumn, compactColumns, minCompactColumns } from "#lib/compactColumns.ts";
  import { isSharedColumn, sharedColumns } from "#lib/components/DamageMeterColumns.svelte";
  import PersonalBestIndicator from "#lib/components/PersonalBestIndicator.svelte";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import ClassTooltip from "#lib/components/tooltips/ClassTooltip.svelte";
  import { estherNameToIcon } from "#lib/constants/esthers.ts";
  import type { EncounterState } from "#lib/encounter.svelte.ts";
  import { EntityState } from "#lib/entity.svelte.ts";
  import { settings } from "#lib/stores.svelte.ts";
  import { EntityType } from "#lib/types.ts";
  import {
    abbreviateNumber,
    abbreviateNumberSplit,
    formatPlayerName,
    getClassIcon,
    getSkillIcon,
    normalizeIlvl
  } from "#lib/utils.ts";

  import CompactBar from "./CompactBar.svelte";
  import { getMetrics, type Row } from "./metrics.ts";
  import RosterTooltip, { buffNames, getBuffIcons } from "./RosterTooltip.svelte";

  interface Props {
    enc: EncounterState;
    inspectPlayer: (name: string) => void;
  }

  let { enc, inspectPlayer }: Props = $props();

  // Keep one set of reactive stats per visible player across encounter snapshots.
  let states = $state.raw<EntityState[]>([]);
  $effect.pre(() => {
    const previous = untrack(() => new Map(states.map((state) => [state.entity.name, state])));
    states = enc.players.map((entity) => {
      const state = previous.get(entity.name);
      if (!state) return new EntityState(entity, enc);
      state.entity = entity;
      state.encounter = enc;
      return state;
    });
  });

  const players = $derived(getMetrics(enc, states));
  const columns = $derived(settings.app.meter.compactColumns);
  const headers = $derived(compactColumns(enc.curSettings.positionalDmgPercent));
  const tracks = $derived(
    columns.map((key) => (["percent", "position", "count"].includes(headers[key].format) ? "1fr" : "1.25fr")).join(" ")
  );
</script>

{#snippet percent(value: number | null, decimals = 0)}
  {#if value != null}
    {!decimals && value > 0 && value < 0.5 ? "<1" : value.toFixed(decimals)}<span class="text-[.82em] opacity-70">
      %
    </span>
  {:else}
    -
  {/if}
{/snippet}

{#snippet compactValue(metric: CompactColumn, value: number | null)}
  {const format = $derived(headers[metric].format)}
  {#if value == null || (format === "position" && value < 0.5)}
    <span class="text-meter-faint">-</span>
  {:else if format === "dps"}
    {abbreviateNumberSplit(value).join("")}
  {:else if format === "amount"}
    {abbreviateNumber(value, 1)}
  {:else if format === "count"}
    {value}
  {:else}
    {@render percent(value, format === "share" ? 1 : 0)}
  {/if}
{/snippet}

{#snippet supportStats(row: Row)}
  {const icons = $derived(getBuffIcons(row.state.entity.classId))}
  <span class="col-start-2 -col-end-1 grid grid-cols-4 justify-items-end font-[550] text-meter-support">
    {#each row.buffs as buff, i (i)}
      <span class="w-[calc(2.15em+3ch+3px)]">
        <RosterTooltip {row} metric={i} class="metric flex w-fit items-center gap-[3px]">
          {#if buff != null}
            {#if icons[i]}
              <img src={getSkillIcon(icons[i])} alt={buffNames[i]} class="size-[1.3em]" />
            {:else}
              <small>{buffNames[i]}</small>
            {/if}
          {/if}
          <span>{@render percent(buff)}</span>
        </RosterTooltip>
      </span>
    {/each}
  </span>
{/snippet}

{#if players.length}
  <div
    class="roster @container text-[clamp(11px,.8125rem,14px)] text-meter-text"
    style:--tracks={tracks}
    style:--extra={columns.length - minCompactColumns}
  >
    <div
      class="row top-0 z-10 bg-meter-panel leading-[1.55em] font-medium text-meter-muted *:text-[.9em] [@media(height>=14rem)]:sticky"
    >
      <span class="text-left">Player</span>
      {#each columns as metric (metric)}
        <QuickTooltip tooltip={headers[metric].tip} class="justify-self-end">{headers[metric].label}</QuickTooltip>
      {/each}
    </div>
    {#each players as row (row.state.entity.name)}
      {const player = $derived(row.state)}
      {const entity = $derived(player.entity)}
      {const self = $derived(entity.name === enc.localPlayer)}
      {const esther = $derived(entity.entityType === EntityType.ESTHER)}
      <button
        animate:flip={{ duration: 200 }}
        class={[
          "row relative isolate h-[1.75em] border-b border-meter-divider whitespace-nowrap text-meter-row hover:bg-meter-hover focus-visible:bg-meter-hover",
          { "hover:underline": settings.app.general.underlineHovered }
        ]}
        onclick={() => inspectPlayer(entity.name)}
        style:--bar={settings.app.meter.showClassColors ? player.color : "var(--neutral)"}
      >
        <CompactBar width={players[0].damage > 0 ? (row.damage / players[0].damage) * 100 : 0} />
        <span class="flex min-w-0 items-center gap-[.3em]">
          {#if esther}
            <img src={getClassIcon(estherNameToIcon[entity.name])} alt={player.name} class="size-[1.25em] shrink-0" />
          {:else}
            <span class="shrink-0 [&_img]:size-[1.25em]"><ClassTooltip {entity} /></span>
          {/if}
          <RosterTooltip {row} metric="player" class="pointer-events-none min-w-0">
            <span class="flex h-[1.35em] min-w-0 flex-wrap items-baseline gap-x-1.5 overflow-hidden leading-[1.35]">
              <span
                class={[
                  "pointer-events-auto truncate",
                  {
                    "font-[650]": self,
                    "text-meter-dead": entity.isDead,
                    "text-meter-accent": self && !entity.isDead
                  }
                ]}
              >
                {esther ? player.name : formatPlayerName(entity, false)}
              </span>
              {#if !esther && settings.app.general.showGearScore && entity.gearScore > 0}
                <span class="pointer-events-auto text-[.875em] text-meter-muted">
                  {normalizeIlvl(entity.gearScore)}
                </span>
              {/if}
            </span>
          </RosterTooltip>
          {#if self && settings.app.meter.personalBest && enc.personalBest}
            <PersonalBestIndicator {enc} compact details />
          {/if}
        </span>
        {#if row.isSupport}
          {@render supportStats(row)}
        {:else}
          {#each columns as metric (metric)}
            {const highlighted = $derived(metric === settings.app.meter.compactHighlightColumn)}
            <div
              class={[
                "justify-self-end",
                "longAmount" in headers[metric] && "text-[max(11px,.9em)]",
                highlighted && "font-[650]",
                highlighted && (self ? "text-meter-accent" : "text-meter-text")
              ]}
            >
              {#if isSharedColumn(metric)}
                {const column = $derived(sharedColumns[metric])}
                {#if !row.isPlayer || column.available?.(player) === false}
                  <span class="text-meter-faint">-</span>
                {:else if column.valueTooltip}
                  <QuickTooltip tooltip={column.valueTooltip} tooltipProps={player}>
                    {@render column.value(player)}
                  </QuickTooltip>
                {:else}
                  {@render column.value(player)}
                {/if}
              {:else}
                <RosterTooltip {row} {metric}>{@render compactValue(metric, row[metric])}</RosterTooltip>
              {/if}
            </div>
          {/each}
        {/if}
      </button>
    {/each}
  </div>
{/if}

<style>
  .roster {
    min-width: calc(28.5em + var(--extra) * 4.25em);
  }

  .row {
    display: grid;
    --stats-width: 21.65em;
    grid-template-columns: max(7em, 100% - var(--stats-width) - var(--extra) * 4.5em) var(--tracks);
    width: 100%;
    align-items: center;
    text-align: right;
    padding: 0 0.5em 0 0.45em;
  }

  @container (width < 32em) {
    .row {
      --stats-width: 20.4em;
    }
  }

  .row :global(.text-xxs) {
    color: inherit;
    font-size: 0.82em;
    opacity: 0.7;
  }
</style>
