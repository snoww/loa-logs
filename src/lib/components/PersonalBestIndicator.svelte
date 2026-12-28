<script lang="ts">
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import type { EncounterState } from "#lib/encounter.svelte.ts";
  import { abbreviateNumber } from "#lib/utils.ts";
  import { formatPbLogMeta, formatSignedAbbreviated, formatSignedFixed } from "#lib/utils/personalBest.ts";
  import { BOSS_ACTIVITY_WINDOW_MS } from "#lib/utils/personalBestMatcher.ts";

  interface Props {
    enc: EncounterState;
    compact?: boolean;
    details?: boolean;
    previewDelta?: number;
  }

  let { enc, compact = false, details = false, previewDelta }: Props = $props();

  let comparison = $derived(enc.personalBestComparison);
  let idle = $derived(enc.encounter && enc.duration - (enc.end - enc.encounter.fightStart) > BOSS_ACTIVITY_WINDOW_MS);
  let delta = $derived(previewDelta ?? (comparison?.kind === "dps" ? comparison.deltaPercent : comparison?.deltaScore));
  let deltaColor = $derived((delta ?? 0) >= 0 ? "text-lime-400" : "text-red-300");
</script>

{#snippet pbDelta(value: number)}
  <span
    class={[
      "tracking-[-0.01em] whitespace-nowrap tabular-nums",
      compact && !details && "w-11 shrink-0 text-right text-[10px]",
      !compact && "text-xs",
      deltaColor
    ]}
    style="text-shadow: 0 1px 2px rgba(0, 0, 0, 0.85)"
  >
    {formatSignedFixed(value, 1, "%")}
  </span>
{/snippet}

{#if compact && !details && delta !== undefined}
  {@render pbDelta(delta)}
{:else if comparison && delta !== undefined}
  {#snippet pbTooltip()}
    <span class="flex min-w-55 flex-col leading-[1.55] tracking-tighter tabular-nums">
      {#if comparison.kind === "dps"}
        {const match = $derived(comparison.match)}
        <span>
          <span class="text-neutral-400">{comparison.metric}</span>
          {abbreviateNumber(comparison.liveDps)}
          <span class="text-neutral-400">{comparison.held || (match && idle) ? "last match" : "now"}</span>
          &middot;
          {abbreviateNumber(comparison.pbDps)}
          <span class="text-neutral-400">
            PB at
            {#if !match}
              clear
            {:else if match.shieldPercent !== undefined}
              {match.shieldPercent.toFixed(1)}% shield
            {:else if match.hpBars > 1}
              {Math.ceil((match.bossHpPercent / 100) * match.hpBars)}x
            {:else}
              {match.bossHpPercent.toFixed(1)}% boss HP
            {/if}
          </span>
        </span>
        <span class={deltaColor}>
          {formatSignedAbbreviated(comparison.deltaDps, abbreviateNumber)} ({formatSignedFixed(
            comparison.deltaPercent,
            1,
            "%"
          )})
        </span>
      {:else}
        <span>
          <span class="text-neutral-400">Buff performance</span>
          {comparison.liveScore.toFixed(1)}%
          <span class="text-neutral-400">now</span>
          &middot;
          {comparison.pbScore.toFixed(1)}%
          <span class="text-neutral-400">PB</span>
        </span>
        <span>
          <span class="text-red-300">AP {comparison.liveAp.toFixed(1)}%</span>
          &middot;
          <span class="text-green-300">Brand {comparison.liveBrand.toFixed(1)}%</span>
          &middot;
          <span class="text-yellow-300">Identity {comparison.liveIdentity.toFixed(1)}%</span>
        </span>
      {/if}
      <span class="text-neutral-400">
        {formatPbLogMeta(comparison.logId, comparison.fightStart)}
      </span>
    </span>
  {/snippet}

  <QuickTooltip tooltip={pbTooltip} class="shrink-0 {compact ? 'text-[10px] leading-tight' : 'w-14 text-right'}">
    {@render pbDelta(delta)}
  </QuickTooltip>
{/if}
