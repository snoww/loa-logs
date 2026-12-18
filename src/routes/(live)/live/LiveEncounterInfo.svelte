<script lang="ts">
  import { createDropdownMenu, melt } from "@melt-ui/svelte";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { MediaQuery } from "svelte/reactivity";
  import { fly } from "svelte/transition";

  import { openMostRecentEncounter, openUrl, resetRequest, saveRequest, toggleMeterPause } from "#lib/api.ts";
  import LiveShareButton from "#lib/components/LiveShareButton.svelte";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import {
    IconCamera,
    IconChevronDown,
    IconMinus,
    IconPause,
    IconPlay,
    IconPointer,
    IconRefresh,
    IconSave,
    IconSettings,
    IconUndo
  } from "#lib/icons.ts";
  import { misc, screenshot, settings } from "#lib/stores.svelte.js";
  import { EntityType } from "#lib/types.ts";
  import { abbreviateNumber, takeScreenshot, timestampToMinutesAndSeconds } from "#lib/utils.ts";

  import LiveBossInfo from "./LiveBossInfo.svelte";

  let { enc, screenshotDiv, compact }: { enc: EncounterState; screenshotDiv?: HTMLElement; compact: boolean } =
    $props();

  const appWindow = getCurrentWebviewWindow();

  const {
    elements: { menu, item, trigger, arrow },
    states: { open }
  } = createDropdownMenu({
    preventScroll: false
  });

  let durationPretty = $derived.by(() => {
    if (enc.duration <= 0) {
      return timestampToMinutesAndSeconds(0, false, false, true);
    } else {
      return timestampToMinutesAndSeconds(enc.duration, false, false, true);
    }
  });

  const minWidth = new MediaQuery("min-width: 460px");
  const showTwo = new MediaQuery("min-width: 470px");
  const showThree = new MediaQuery("min-width: 480px");
  const showFour = new MediaQuery("min-width: 490px");
  const minHeight = new MediaQuery("min-height: 200px");

  const showRecent = $derived(!compact && minWidth.current);
  const showScreenshot = $derived(!compact && showTwo.current);
  const showReset = $derived(!compact && showThree.current);
  const showPause = $derived(!compact && showFour.current);
  const compactButton = $derived(compact ? "grid h-[min(1.5rem,22px)] w-[20px] place-items-center" : "");
</script>

{#snippet dataInfo(name: string, tooltip: string, data: string, dataTooltip: string)}
  <div class="flex items-center gap-1 tracking-tighter text-neutral-400" data-tauri-drag-region>
    <QuickTooltip {tooltip}>
      <div data-tauri-drag-region>{name}</div>
    </QuickTooltip>
    <QuickTooltip tooltip={dataTooltip}>
      <div data-tauri-drag-region class="text-neutral-300">
        {data}
      </div>
    </QuickTooltip>
  </div>
{/snippet}

<div
  class="flex items-center px-1 pr-2 {compact
    ? 'relative h-6 bg-meter-surface/90 text-[min(.8rem,14px)] text-meter-text'
    : 'h-7 bg-neutral-900/80'}"
>
  <div data-tauri-drag-region class="flex w-full items-center justify-between">
    {#if compact}
      <div data-tauri-drag-region class="flex min-w-0 flex-1 cursor-default items-center gap-[6px] pl-1 font-medium">
        <span data-tauri-drag-region class="font-semibold text-meter-accent">{durationPretty}</span>
        {#if settings.app.general.bossOnlyDamage}
          <QuickTooltip tooltip="Boss Only Damage" delay={150} class="shrink-0">
            <img
              src="/images/icons/boss.png"
              alt="Boss Only Damage"
              class="size-[min(1rem,16px)]"
              data-tauri-drag-region
            />
          </QuickTooltip>
        {/if}
        {#if settings.app.meter.bossInfo && enc.encounter?.currentBoss}
          <LiveBossInfo boss={enc.encounter.currentBoss} {compact} />
        {:else}
          <span data-tauri-drag-region class="flex-1 truncate text-meter-muted">
            {enc.players.length ? "" : "Waiting for combat"}
          </span>
        {/if}
        {#snippet totalDps()}
          <span class="mr-2 text-meter-muted">Total DPS</span>
          <strong>{Math.round(enc.dps).toLocaleString()}</strong>
        {/snippet}
        <QuickTooltip tooltip={totalDps} delay={150} class="mr-1 shrink-0">
          <div data-tauri-drag-region class="font-bold whitespace-nowrap">
            {abbreviateNumber(enc.dps)}
            <span data-tauri-drag-region class="text-[.85em] font-medium text-meter-muted">DPS</span>
          </div>
        </QuickTooltip>
      </div>
    {:else}
      <div data-tauri-drag-region class="flex cursor-default items-center gap-1">
        {#if settings.app.general.bossOnlyDamage}
          <QuickTooltip tooltip="Boss Only Damage">
            <img src="/images/icons/boss.png" alt="Boss Only Damage" class="size-5 shrink-0" data-tauri-drag-region />
          </QuickTooltip>
        {/if}
        <div data-tauri-drag-region class="w-10">
          {durationPretty}
        </div>
        <div class="flex items-center gap-2">
          {@render dataInfo(
            "T. DMG",
            "Total Damage Dealt",
            abbreviateNumber(enc.totalDamageDealt),
            enc.totalDamageDealt.toLocaleString()
          )}
          {@render dataInfo("T. DPS", "Total DPS", abbreviateNumber(enc.dps), Math.round(enc.dps).toLocaleString())}
          {#if enc.timeToKill}
            {@render dataInfo("TTK", "Time to Kill", enc.timeToKill, enc.timeToKill)}
          {/if}
        </div>
      </div>
    {/if}

    {#if !screenshot.state}
      <!-- menu icons depending on how big window is -->
      <div class={["flex items-center gap-0.5 text-neutral-300", compact && "shrink-0 [&_svg]:size-[min(1rem,18px)]"]}>
        {#if showRecent}
          <button class="group" onclick={() => openMostRecentEncounter()}>
            <QuickTooltip tooltip="Open Recent Log">
              <IconUndo class="size-5 group-hover:text-accent-500/80" />
            </QuickTooltip>
          </button>
        {/if}
        {#if showScreenshot}
          <button class="group" onclick={() => takeScreenshot(screenshotDiv)}>
            <QuickTooltip tooltip="Take Screenshot">
              <IconCamera class="size-5 group-hover:text-accent-500/80" />
            </QuickTooltip>
          </button>
        {/if}
        {#if showReset}
          <button class="group" onclick={() => resetRequest()}>
            <QuickTooltip tooltip="Reset Session">
              <IconRefresh class="size-4.5 group-hover:text-accent-500/80" />
            </QuickTooltip>
          </button>
        {/if}
        {#if showPause || (compact && misc.paused)}
          <button
            class="group {compactButton}"
            aria-label={misc.paused ? "Resume Session" : "Pause Session"}
            onclick={() => toggleMeterPause()}
          >
            <QuickTooltip tooltip={misc.paused ? "Resume Session" : "Pause Session"}>
              {#if misc.paused}
                <IconPlay
                  class="size-5 animate-pulse {compact
                    ? 'text-meter-accent'
                    : 'text-accent-500/80'} group-hover:text-accent-500/80"
                />
              {:else}
                <IconPause class="size-5 opacity-80 group-hover:text-accent-500/80" />
              {/if}
            </QuickTooltip>
          </button>
        {/if}
        {#if settings.app.general.experimentalFeatures}
          <LiveShareButton />
        {/if}

        <!-- dropdown menu trigger -->
        <button use:melt={$trigger} class={compactButton} aria-label="Meter menu">
          <IconChevronDown
            class="size-5 transform transition-all duration-300 hover:text-accent-500/80 {$open
              ? '-rotate-180 text-accent-500/80'
              : ''}"
          />
        </button>

        <!-- minimize window -->
        <button class="group {compactButton}" onclick={() => appWindow.hide()}>
          <QuickTooltip tooltip="Minimize">
            <IconMinus class="size-5 group-hover:text-accent-500/80" />
          </QuickTooltip>
        </button>
      </div>
    {/if}
  </div>
</div>

<!-- dropdown menu content -->
{#if $open}
  <div
    use:melt={$menu}
    class:z-60={compact}
    class="noscroll flex flex-col gap-0.5 rounded-md bg-neutral-800/80 p-1 px-2 text-sm shadow-lg drop-shadow-lg backdrop-blur-xl {compact
      ? 'max-h-[calc(100vh-1.5rem-16px)] overflow-y-auto'
      : !minHeight.current
        ? 'max-h-20 overflow-y-scroll'
        : ''} {settings.app.general.accentColor} text-neutral-300"
    transition:fly={{ duration: 150, y: -10 }}
  >
    {#if !showRecent}
      <button
        use:melt={$item}
        class="group flex items-center justify-between gap-2"
        onclick={() => openMostRecentEncounter()}
      >
        <p class="group-hover:text-accent-500/80">Recent</p>
        <IconUndo class="size-5 group-hover:text-accent-500/80" />
      </button>
    {/if}
    {#if !showScreenshot}
      <button
        use:melt={$item}
        class="group flex items-center justify-between gap-2"
        onclick={() => takeScreenshot(screenshotDiv)}
      >
        <p class="group-hover:text-accent-500/80">Screenshot</p>
        <IconCamera class="size-5 group-hover:text-accent-500/80" />
      </button>
    {/if}
    {#if !showReset}
      <button use:melt={$item} class="group flex items-center justify-between gap-2" onclick={() => resetRequest()}>
        <p class="group-hover:text-accent-500/80">Reset</p>
        <IconRefresh class="size-5 group-hover:text-accent-500/80" />
      </button>
    {/if}
    {#if !showPause}
      <button use:melt={$item} class="group flex items-center justify-between gap-2" onclick={() => toggleMeterPause()}>
        <p class="group-hover:text-accent-500/80">{misc.paused ? "Resume" : "Pause"}</p>
        {#if misc.paused}
          <IconPlay class="size-5 animate-pulse text-accent-500/80 group-hover:text-accent-500/80" />
        {:else}
          <IconPause class="size-5 opacity-80 group-hover:text-accent-500/80" />
        {/if}
      </button>
    {/if}
    <button
      use:melt={$item}
      class="group flex items-center justify-between gap-2"
      onclick={() => {
        if (enc.encounter) {
          saveRequest();
        }
      }}
    >
      <p class="group-hover:text-accent-500/80">Save</p>
      <IconSave class="size-5 group-hover:text-accent-500/80" />
    </button>
    <QuickTooltip tooltip="click icon in system tray to disable" delay={300}>
      <button
        use:melt={$item}
        class="group flex items-center justify-between gap-2"
        onclick={() => appWindow.setIgnoreCursorEvents(true)}
      >
        <p class="group-hover:text-accent-500/80">Clickthrough</p>
        <IconPointer class="size-5 group-hover:text-accent-500/80" />
      </button>
    </QuickTooltip>
    <button use:melt={$item} class="group flex items-center justify-between gap-2" onclick={() => openUrl("settings")}>
      <p class="group-hover:text-accent-500/80">Settings</p>
      <IconSettings class="size-5 group-hover:text-accent-500/80" />
    </button>
    <div use:melt={$arrow}></div>
  </div>
{/if}
