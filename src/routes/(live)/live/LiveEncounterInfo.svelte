<script lang="ts">
  import { createDropdownMenu } from "@melt-ui/svelte";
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
  import { abbreviateNumber, takeScreenshot, timestampToMinutesAndSeconds } from "#lib/utils.ts";
  import { melt } from "#lib/utils/melt.ts";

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

  function saveEncounter() {
    if (enc.encounter) saveRequest();
  }
</script>

{#snippet menuItem(label: string, Icon: typeof IconUndo, action: () => void)}
  <button
    {...$item}
    {@attach melt(item)}
    class="group flex items-center gap-2 {compact
      ? 'h-[2em] w-full shrink-0 px-[.65em] outline-hidden focus:bg-meter-hover focus:text-meter-accent'
      : 'justify-between'}"
    onclick={action}
  >
    <p class={compact ? "" : "group-hover:text-accent-500/80"}>{label}</p>
    <Icon
      class={[
        compact ? "order-first size-[1.15em] shrink-0" : "size-5 group-hover:text-accent-500/80",
        compact && Icon !== IconPlay && "text-meter-muted group-focus:text-meter-accent",
        Icon === IconPause && "opacity-80",
        Icon === IconPlay && (compact ? "animate-pulse text-meter-accent" : "animate-pulse text-accent-500/80")
      ]}
    />
  </button>
{/snippet}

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
        <button
          {...$trigger}
          {@attach melt(trigger)}
          class={[
            compactButton,
            compact &&
              "rounded-[2px] text-meter-muted hover:bg-meter-hover hover:text-meter-accent focus-visible:outline-meter-accent aria-expanded:bg-meter-hover aria-expanded:text-meter-accent"
          ]}
          aria-label="Meter menu"
        >
          <IconChevronDown
            class={[
              "size-5 transform transition-all duration-300",
              $open && "-rotate-180",
              !compact && "hover:text-accent-500/80",
              !compact && $open && "text-accent-500/80"
            ]}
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
    {...$menu}
    {@attach melt(menu)}
    class={[
      "noscroll flex flex-col",
      compact
        ? "compact-meter-menu z-60 max-h-[calc(100vh-1.5rem-16px)] min-w-[11em] overflow-y-auto rounded-[2px] border border-meter-tooltip-border bg-meter-tooltip p-[3px] text-[clamp(11px,.75rem,14px)] font-medium text-meter-text shadow-[0_3px_12px_#0008]"
        : "gap-0.5 rounded-md bg-neutral-800/80 p-1 px-2 text-sm text-neutral-300 shadow-lg drop-shadow-lg backdrop-blur-xl",
      !compact && !minHeight.current && "max-h-20 overflow-y-scroll",
      !compact && settings.app.general.accentColor
    ]}
    transition:fly={{ duration: 150, y: -10 }}
  >
    {#if !showRecent}
      {@render menuItem("Recent", IconUndo, openMostRecentEncounter)}
    {/if}
    {#if !showScreenshot}
      {@render menuItem("Screenshot", IconCamera, () => takeScreenshot(screenshotDiv))}
    {/if}
    {#if !showReset}
      {@render menuItem("Reset", IconRefresh, resetRequest)}
    {/if}
    {#if !showPause}
      {@render menuItem(misc.paused ? "Resume" : "Pause", misc.paused ? IconPlay : IconPause, toggleMeterPause)}
    {/if}
    {@render menuItem("Save", IconSave, saveEncounter)}
    <QuickTooltip tooltip="click icon in system tray to disable" delay={300}>
      {@render menuItem("Clickthrough", IconPointer, () => appWindow.setIgnoreCursorEvents(true))}
    </QuickTooltip>
    {#if compact}
      <hr class="my-[2px] border-meter-tooltip-border" />
    {/if}
    {@render menuItem("Settings", IconSettings, () => openUrl("settings"))}
    {#if !compact}
      <div {...$arrow} {@attach melt(arrow)}></div>
    {/if}
  </div>
{/if}
