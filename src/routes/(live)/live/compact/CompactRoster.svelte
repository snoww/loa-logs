<script lang="ts">
  import { type CompactColumn, compactColumns, minCompactColumns } from "#lib/compactColumns.ts";
  import { isSharedColumn, sharedColumns } from "#lib/components/DamageMeterColumns.svelte";
  import PersonalBestIndicator from "#lib/components/PersonalBestIndicator.svelte";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import ClassTooltip from "#lib/components/tooltips/ClassTooltip.svelte";
  import { estherNameToIcon } from "#lib/constants/esthers.ts";
  import type { EncounterState } from "#lib/encounter.svelte.ts";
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

  import { getMetrics, type Row } from "./metrics.ts";
  import RosterTooltip, { buffNames, getBuffIcons } from "./RosterTooltip.svelte";

  interface Props {
    enc: EncounterState;
    inspectPlayer: (name: string) => void;
  }

  let { enc, inspectPlayer }: Props = $props();

  const players = $derived(getMetrics(enc));
  const columns = $derived(settings.app.meter.compactColumns);
  const headers = $derived({
    dps: { label: "DPS", tip: "Damage per second" },
    ...compactColumns(enc.curSettings.positionalDmgPercent)
  });
  const tracks = $derived(
    columns.map((key) => (["percent", "position", "count"].includes(headers[key].format) ? "1fr" : "1.25fr")).join(" ")
  );
</script>

{#snippet heading(metric: keyof typeof headers)}
  <span><QuickTooltip tooltip={headers[metric].tip}>{headers[metric].label}</QuickTooltip></span>
{/snippet}

{#snippet percent(value: number | null, decimals = 0)}
  {#if value != null}{!decimals && value > 0 && value < 0.5 ? "<1" : value.toFixed(decimals)}<span
      class="text-[.82em] opacity-70">%</span
    >{:else}-{/if}
{/snippet}

{#snippet compactValue(metric: CompactColumn, value: number | null)}
  {@const format = headers[metric].format}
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
  {@const icons = getBuffIcons(row.state.entity.classId)}
  <span class="col-start-2 -col-end-1 grid grid-cols-4 font-[550] text-meter-support">
    {#each row.buffs as buff, i (i)}
      <RosterTooltip {row} metric={i} class="metric flex items-center justify-end gap-[3px]">
        {#if buff != null}
          {#if icons[i]}
            <img src={getSkillIcon(icons[i])} alt={buffNames[i]} class="size-[1.3em]" />
          {:else}
            <small>{buffNames[i]}</small>
          {/if}
        {/if}
        <span class="w-[calc(3ch+.85em)] text-left">{@render percent(buff)}</span>
      </RosterTooltip>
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
      {@render heading("dps")}
      {#each columns as metric (metric)}
        {@render heading(metric)}
      {/each}
    </div>
    {#each players as row (row.state.entity.name)}
      {@const player = row.state}
      {@const entity = player.entity}
      {@const self = entity.name === enc.localPlayer}
      {@const esther = entity.entityType === EntityType.ESTHER}
      <button
        class={[
          "row relative isolate h-[1.75em] border-b border-meter-divider whitespace-nowrap text-meter-row hover:bg-meter-hover focus-visible:bg-meter-hover",
          { "hover:underline": settings.app.general.underlineHovered }
        ]}
        onclick={() => inspectPlayer(entity.name)}
        style:--bar={settings.app.meter.showClassColors ? player.color : "var(--neutral)"}
      >
        <span
          class="fill absolute inset-y-0 left-0 -z-1"
          style:width="{players[0].damage > 0 ? (row.damage / players[0].damage) * 100 : 0}%"
        ></span>
        <span class="flex min-w-0 items-center gap-[.3em] [&>:last-child]:w-auto">
          {#if esther}
            <img src={getClassIcon(estherNameToIcon[entity.name])} alt={player.name} class="size-[1.25em] shrink-0" />
          {:else}
            <span class="shrink-0 [&_img]:size-[1.25em]"><ClassTooltip {entity} /></span>
          {/if}
          <RosterTooltip {row} metric="player" class="min-w-0 flex-1">
            <span class="flex h-[1.35em] min-w-0 flex-wrap items-baseline gap-x-1.5 overflow-hidden leading-[1.35]">
              <span
                class={[
                  "truncate",
                  {
                    "font-[650]": self,
                    "text-meter-dead": entity.isDead,
                    "text-meter-accent": self && !entity.isDead
                  }
                ]}>{esther ? player.name : formatPlayerName(entity, false)}</span
              >
              {#if !esther && settings.app.general.showGearScore && entity.gearScore > 0}
                <span class="text-[.875em] text-meter-muted">{normalizeIlvl(entity.gearScore)}</span>
              {/if}
            </span>
          </RosterTooltip>
          {#if self && settings.app.meter.personalBest && enc.personalBest}
            <PersonalBestIndicator {enc} entityState={player} compact details />
          {/if}
        </span>
        {#if row.isSupport}
          {@render supportStats(row)}
        {:else}
          <RosterTooltip {row} metric="dps">
            <strong class="font-[650] {self ? 'text-meter-accent' : 'text-meter-text'}"
              >{player.dpsString.join("")}</strong
            >
          </RosterTooltip>
          {#each columns as metric (metric)}
            {#if isSharedColumn(metric)}
              {@const column = sharedColumns[metric]}
              {#if !row.isPlayer || column.available?.(player) === false}
                <span class="text-meter-faint">-</span>
              {:else if column.valueTooltip}
                <QuickTooltip
                  tooltip={column.valueTooltip}
                  tooltipProps={player}
                  class={"longAmount" in headers[metric] ? "text-[max(11px,.9em)]" : undefined}
                  >{@render column.value(player)}</QuickTooltip
                >
              {:else}
                <div>{@render column.value(player)}</div>
              {/if}
            {:else}
              <RosterTooltip {row} {metric}>{@render compactValue(metric, row[metric])}</RosterTooltip>
            {/if}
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
    grid-template-columns: max(7em, 100% - var(--stats-width) - var(--extra) * 4.5em) 1.25fr var(--tracks);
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

  .fill {
    background: rgb(from var(--bar) r g b / var(--bar-opacity));
    border-left: 2px solid var(--bar);
  }
</style>
