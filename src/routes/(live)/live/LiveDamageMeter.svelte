<script lang="ts">
  import { setContext } from "svelte";

  import BossBreakdown from "#lib/components/BossBreakdown.svelte";
  import BossTable from "#lib/components/BossTable.svelte";
  import Buffs from "#lib/components/Buffs.svelte";
  import DamageMeterPartySplit from "#lib/components/DamageMeterPartySplit.svelte";
  import DamageTaken from "#lib/components/DamageTaken.svelte";
  import PlayerBreakdown from "#lib/components/PlayerBreakdown.svelte";
  import { addToast } from "#lib/components/Toaster.svelte";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { misc, nineveh, screenshot, settings } from "#lib/stores.svelte.js";
  import { MeterState, MeterTab } from "#lib/types.ts";
  import { isNameValid } from "#lib/utils.ts";
  import { missingInfo } from "#lib/utils/toasts.ts";

  import CompactRoster from "./compact/CompactRoster.svelte";

  import "./compact/table.css";
  import "./compact/theme.css";
  import LiveBossInfo from "./LiveBossInfo.svelte";
  import LiveDetails from "./LiveDetails.svelte";
  import LiveEncounterInfo from "./LiveEncounterInfo.svelte";
  import LiveFooter from "./LiveFooter.svelte";

  let { enc }: { enc: EncounterState } = $props();

  const compact = $derived(enc.compactMeter);
  setContext("compact-live-meter", () => compact);
  const expand = $derived(compact && screenshot.state);
  const separateBoss = $derived(!compact && settings.app.meter.bossInfo && enc.encounter?.currentBoss);

  let meterState = $state(MeterState.PARTY);
  let tab = $state(MeterTab.DAMAGE);
  let playerName = $state("");
  let player = $derived.by(() => {
    if (playerName && enc.encounter) {
      return enc.encounter.entities[playerName];
    }
  });
  let focusedBoss = $state("");
  let scrollArea: HTMLDivElement;

  function inspectPlayer(name: string) {
    meterState = MeterState.PLAYER;
    playerName = name;
    scrollToTop();
  }

  function inspectBoss(name: string) {
    if (enc.encounter?.entities[name]) {
      focusedBoss = name;
      scrollToTop();
    }
  }

  $effect(() => {
    if (misc.raidInProgress) {
      reset();
    }
  });

  $effect(() => {
    misc.reset;
    reset();
  });

  $effect(() => {
    if (misc.missingInfo) {
      addToast(missingInfo);
    }
  });

  $effect(() => {
    if (enc.encounter && enc.duration > 0 && !misc.missingInfo) {
      if (enc.encounter.localPlayer === "You" || !isNameValid(enc.encounter.localPlayer)) {
        misc.missingInfo = true;
      }
    }
  });

  function reset() {
    meterState = MeterState.PARTY;
    enc.reset();
    playerName = "";
    focusedBoss = "";
    misc.missingInfo = false;
  }

  function handleRightClick(e?: MouseEvent) {
    if (e) {
      e.preventDefault();
    }
    if (compact && tab === MeterTab.BOSS) {
      focusedBoss = "";
      return;
    }
    if (meterState === MeterState.PLAYER) {
      meterState = MeterState.PARTY;
      playerName = "";
      focusedBoss = "";
      scrollToTop();
    }
  }
  function scrollToTop() {
    if (compact) scrollArea.scrollTo(0, 0);
    window.scrollTo(0, 0);
  }
  let screenshotDiv: HTMLDivElement | undefined = $state();
</script>

<div
  class={[
    expand ? "h-auto" : "h-full",
    compact && "compact relative isolate bg-meter-panel tabular-nums",
    { transparent: compact && settings.app.general.transparent }
  ]}
  bind:this={screenshotDiv}
>
  <LiveEncounterInfo {enc} {screenshotDiv} {compact} />
  {#if separateBoss}
    <LiveBossInfo boss={separateBoss} />
  {/if}
  {#if !nineveh.connections.length}
    <div
      class="absolute right-0 left-0 flex flex-col gap-1 p-2 {compact
        ? 'top-6 bottom-5 z-50 overflow-y-auto bg-black/90 text-xs text-red-300'
        : 'top-7 bottom-6 bg-black/70 pt-7 text-red-500'}"
    >
      <div>Warning: No active game connections.</div>
      <div>
        If you're already in game, please go back to the <span class="font-bold">Server Select</span> screen (NOT character
        select) and re-enter the game.
      </div>
    </div>
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={scrollArea}
    class="{screenshot.state ? 'overflow-visible' : 'overflow-scroll'} select-none"
    style:height={compact
      ? expand
        ? "auto"
        : "calc(100% - 2.75rem)"
      : `calc(100% - 1.5rem - 1.75rem ${separateBoss ? " - 1.75rem" : ""})`}
    oncontextmenu={handleRightClick}
  >
    {#if tab === MeterTab.DAMAGE}
      {#if meterState === MeterState.PARTY}
        {#if compact}
          <CompactRoster {enc} {inspectPlayer} />
        {:else}
          <DamageMeterPartySplit {enc} {inspectPlayer} />
        {/if}
      {:else if meterState === MeterState.PLAYER && player !== undefined}
        <table class="relative isolate w-full table-fixed" class:compact-table={compact}>
          <PlayerBreakdown entity={player} {enc} {handleRightClick} />
        </table>
      {/if}
    {:else if tab === MeterTab.PARTY_BUFFS || tab === MeterTab.SELF_BUFFS}
      <Buffs {tab} {enc} focusedPlayer={player} {inspectPlayer} {handleRightClick} />
    {:else if tab === MeterTab.TANK}
      <DamageTaken {enc} />
    {:else if tab === MeterTab.BOSS}
      {#if !focusedBoss}
        <BossTable {enc} {inspectBoss} />
      {:else}
        <BossBreakdown {enc} boss={enc.encounter!.entities[focusedBoss]} handleRightClick={() => (focusedBoss = "")} />
      {/if}
    {:else if tab === MeterTab.DETAILS && settings.app.general.showDetails}
      <LiveDetails {compact} />
    {/if}
  </div>
  <LiveFooter bind:tab {enc} {compact} />
</div>
