<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";

  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import type { EncounterState } from "#lib/encounter.svelte.ts";
  import { screenshot, settings } from "#lib/stores.svelte.ts";
  import { MeterTab } from "#lib/types.ts";
  import { abbreviateNumber } from "#lib/utils.ts";

  let { tab = $bindable(), enc, compact }: { tab: MeterTab; enc: EncounterState; compact: boolean } = $props();
</script>

{#snippet meterTab(name: string, t: MeterTab)}
  <button
    class="shrink-0 transition {compact
      ? 'h-full px-[5px] hover:text-white aria-pressed:text-meter-accent aria-pressed:shadow-[inset_0_-2px_currentColor]'
      : 'rounded-xs px-1.5 aria-pressed:bg-accent-500/40'}"
    aria-pressed={tab === t}
    onclick={() => (tab = t)}
  >
    {name}
  </button>
{/snippet}
<div
  class="flex items-center justify-between px-1 select-none {compact
    ? 'h-5 border-t border-white/10 bg-meter-surface/90 text-[min(.7rem,13px)] font-medium text-meter-muted'
    : 'h-6 bg-neutral-800/70 text-xs text-neutral-300'}"
>
  <div class="flex h-full items-center {screenshot.state ? 'overflow-visible' : 'overflow-x-scroll'}">
    {@render meterTab("DPS", MeterTab.DAMAGE)}
    {@render meterTab("PARTY", MeterTab.PARTY_BUFFS)}
    {@render meterTab("SELF", MeterTab.SELF_BUFFS)}
    {@render meterTab("TANK", MeterTab.TANK)}
    {@render meterTab("BOSS", MeterTab.BOSS)}
    {#if settings.app.general.showDetails}
      {@render meterTab("DETAILS", MeterTab.DETAILS)}
    {/if}
  </div>
  {#if compact}
    <div data-tauri-drag-region class="@container flex flex-1 items-center justify-end gap-1 px-1 whitespace-nowrap">
      {#if enc.timeToKill}
        <QuickTooltip tooltip="Estimated time to kill" delay={150}>
          <div data-tauri-drag-region class="flex gap-1">
            TTK <span data-tauri-drag-region class="mr-1 text-meter-text">{enc.timeToKill}</span>
          </div>
        </QuickTooltip>
      {/if}
      {#snippet totalDamage()}
        <span class="mr-2 text-meter-muted">Total damage</span>
        <strong>{enc.totalDamageDealt.toLocaleString()}</strong>
      {/snippet}
      <QuickTooltip tooltip={totalDamage} delay={150} class={enc.timeToKill ? "hidden @min-[14em]:block" : ""}>
        <span data-tauri-drag-region>
          DMG <span data-tauri-drag-region class="text-meter-text">{abbreviateNumber(enc.totalDamageDealt)}</span>
        </span>
      </QuickTooltip>
    </div>
  {:else}
    <div class="flex items-center gap-1 px-1 tracking-tighter">
      <div class="text-xs">LOA Logs</div>
      <div class="text-xs text-neutral-500">
        {#await getVersion()}
          v
        {:then version}
          v{version}
        {/await}
      </div>
    </div>
  {/if}
</div>
