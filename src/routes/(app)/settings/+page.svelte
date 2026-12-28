<script lang="ts">
  import { createDialog, createRadioGroup, createSlider } from "@melt-ui/svelte";
  import { onMount } from "svelte";
  import { writable } from "svelte/store";
  import { fade } from "svelte/transition";

  import {
    checkStartOnBoot,
    relaunchApp,
    setAlwaysOnTop,
    setBlur,
    setBossOnlyDamage,
    setMeterMode,
    setStartOnBoot,
    stopNineveh
  } from "#lib/api.ts";
  import { maxCompactColumns, minCompactColumns, compactColumns, type CompactColumn } from "#lib/compactColumns.ts";
  import { addToast } from "#lib/components/Toaster.svelte";
  import { settings } from "#lib/stores.svelte.ts";
  import { melt } from "#lib/utils/melt.ts";
  import { networkSettingsChanged } from "#lib/utils/toasts.ts";

  import Header from "../Header.svelte";
  import ClassColors from "./ClassColors.svelte";
  import DatabaseInfo from "./DatabaseInfo.svelte";
  import Shortcuts from "./Shortcuts.svelte";

  let currentTab = $state("General");
  const isLinux = typeof navigator !== "undefined" && navigator.platform.startsWith("Linux");
  let meterMode = settings.app.general.mini;

  const meterLayouts = [
    ["classic", "Classic"],
    ["compact", "New"]
  ] as const;

  const compactOptions = $derived(compactColumns(settings.app.meter.positionalDmgPercent));
  const columns = $derived(settings.app.meter.compactColumns);

  function setCompactColumn(index: number, column: CompactColumn | "") {
    if (!column) {
      columns.splice(index, 1);
    } else if (index === columns.length) {
      const order = Object.keys(compactOptions);
      const position = order.indexOf(column);
      const next = columns.findIndex((key) => order.indexOf(key) > position);
      columns.splice(next === -1 ? index : next, 0, column);
    } else {
      const previous = columns.indexOf(column);
      if (previous !== -1) columns[previous] = columns[index];
      columns[index] = column;
    }
    const highlight = settings.app.meter.compactHighlightColumn;
    if (highlight && !columns.includes(highlight)) {
      settings.app.meter.compactHighlightColumn = "dps";
    }
  }

  let minDuration = writable([settings.app.logs.minEncounterDuration]);
  const {
    elements: { root, range, thumbs, ticks }
  } = createSlider({
    defaultValue: $minDuration,
    value: minDuration,
    min: 0,
    step: 10,
    max: 300
  });

  const {
    elements: { root: radioRoot, item },
    helpers: { isChecked }
  } = createRadioGroup({
    defaultValue: settings.app.mini.info
  });

  const infoOptions = [
    {
      value: "damage",
      label: "Damage %"
    },
    {
      value: "buff",
      label: "Support Buff Summary (Buff/Brand/Identity)"
    }
  ];

  $effect(() => {
    settings.app.logs.minEncounterDuration = $minDuration[0];
  });

  $effect(() => {
    let isMini = settings.app.general.mini;
    if (isMini === meterMode) return;
    meterMode = isMini;
    (async () => {
      await setMeterMode(isMini);
    })();
  });

  const {
    elements: {
      portalled: exitlagPortalled,
      overlay: exitlagOverlay,
      content: exitlagContent,
      title: exitlagTitle,
      description: exitlagDescription
    },
    states: { open: exitlagOpen }
  } = createDialog();

  let applyingExitlag = $state(false);

  onMount(() => {
    (async () => {
      settings.app.general.startOnBoot = await checkStartOnBoot();
    })();
  });

  const themes = [
    {
      name: "theme-red",
      color: "--color-red-500"
    },
    {
      name: "theme-pink",
      color: "--color-pink-500"
    },
    {
      name: "theme-rose",
      color: "oklch(69.9% 0.123 356.37)"
    },
    {
      name: "theme-violet",
      color: "oklch(72.3% 0.15 293.69)"
    },
    {
      name: "theme-purple",
      color: "--color-purple-500"
    },
    {
      name: "theme-blue",
      color: "--color-blue-500"
    },
    {
      name: "theme-green",
      color: "--color-green-500"
    },
    {
      name: "theme-yellow",
      color: "--color-yellow-500"
    },
    {
      name: "theme-orange",
      color: "--color-orange-500"
    }
  ];

  let before = $state(settings.app.general.autoIface);
  let beforePort = $state(settings.app.general.port);
  let networkChanged = $derived(before !== settings.app.general.autoIface || beforePort !== settings.app.general.port);
  let networkNotification = $state(false);

  $effect(() => {
    if (networkChanged) {
      if (!networkNotification) {
        addToast(networkSettingsChanged);
        setTimeout(() => {
          networkNotification = false;
        }, 20000);
      }
    }
  });
</script>

{#snippet settingsTab(tabName: string)}
  <button
    class="rounded-sm px-2 py-1 text-sm text-nowrap text-white transition focus:outline-hidden {tabName === currentTab
      ? 'border-transparent bg-accent-600/80'
      : 'bg-transparent hover:bg-neutral-700/60'}"
    onclick={() => {
      currentTab = tabName;
    }}
  >
    {tabName}
  </button>
{/snippet}
{#snippet settingOption(category: string, setting: string, name: string, description?: string, breakdown?: boolean)}
  {const appSettings = $derived(settings.app as any)}
  <div class="w-fit">
    <label class="flex items-center gap-2">
      {#if !breakdown}
        <input
          type="checkbox"
          bind:checked={appSettings[category][setting]}
          onchange={() => {
            if (category === "general" && setting === "mini") {
              if (settings.app.general.mini) {
                currentTab = "Mini";
              } else {
                settings.app.general.miniEdit = false;
              }
            }
          }}
          class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
        />
      {:else}
        <input
          type="checkbox"
          bind:checked={appSettings[category]["breakdown"][setting]}
          class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
        />
      {/if}
      <div class="ml-5">
        <div class="text-sm">{name}</div>
        {#if description}
          <div class="text-xs text-neutral-300">{description}</div>
        {/if}
      </div>
    </label>
  </div>
{/snippet}
{#snippet multiCritOptions(category: string, breakdown = false)}
  {const prefix = $derived(breakdown ? "Skill " : "")}
  {@render settingOption(
    category,
    "multiCritRate",
    prefix + "Multicrit Rate",
    "Show the percentage of hits that crit twice or more",
    breakdown
  )}
  {@render settingOption(
    category,
    "multiCritDmg",
    prefix + "Multicrit Damage",
    "Show the percentage of damage from hits that crit twice or more",
    breakdown
  )}
  {@render settingOption(
    category,
    "effectiveCritRate",
    prefix + "Effective Crit Rate",
    "Show the average number of crits per hit as a percentage. A double crit counts as two, so this can exceed 100%.",
    breakdown
  )}
{/snippet}
{#snippet scaleOption(tab: string)}
  <div class="flex items-center gap-2 py-1">
    <div>
      <select
        id="modifiers"
        bind:value={settings.app.general[tab === "meter" ? "scale" : "logScale"]}
        class="w-28 rounded-lg bg-neutral-700 py-1 text-sm placeholder-neutral-400 focus:border-accent-500 focus:ring-accent-500"
      >
        <option value="0">Small</option>
        <option value="1">Normal</option>
        <option value="2">Large</option>
        <option value="3">Largest</option>
      </select>
    </div>
    <div>{tab === "meter" ? "Meter" : "Logs"} UI Scale</div>
  </div>
{/snippet}
{#snippet themeSetting()}
  <div class="flex flex-col gap-2 py-2">
    <div class="text-sm">Color Theme</div>
    <div class="flex items-center gap-2">
      {#each themes as theme}
        {@render themePreview(theme.name, theme.color)}
      {/each}
    </div>
  </div>
{/snippet}
{#snippet themePreview(theme: string, color: string)}
  <button
    class="size-8 rounded-full opacity-90 hover:opacity-100 {theme === settings.app.general.accentColor
      ? 'border-2 border-white'
      : ''}"
    style="background-color: var({color}); background-color: {color}"
    aria-label={theme}
    onclick={() => {
      settings.app.general.accentColor = theme;
    }}
  ></button>
{/snippet}

<Header title="Settings" />
<div class="mx-auto max-w-[180rem] px-8 py-4">
  <div class="flex flex-col gap-2">
    <div class="flex gap-2 overflow-x-auto px-2 max-md:max-w-[100vw]">
      {@render settingsTab("General")}
      {@render settingsTab("Accessibility")}
      {@render settingsTab("Logs")}
      {@render settingsTab("Meter")}
      {#if settings.app.general.mini}
        {@render settingsTab("Mini")}
      {/if}
      {@render settingsTab("Buffs")}
      {@render settingsTab("Colors")}
      {@render settingsTab("Shortcuts")}
      {@render settingsTab("Database")}
    </div>
    <div class="flex flex-col gap-2 px-4 py-2">
      {#if currentTab === "General"}
        {@render themeSetting()}
        {@render settingOption("general", "mini", "Mini Mode", "Experimental horizontal mode for live meter.")}
        {@render settingOption(
          "general",
          "autoShow",
          "Auto Show/Hide",
          "Automatically show and hide meter window when encounter starts and ends."
        )}
        {#if settings.app.general.autoShow}
          <div class="flex items-center">
            <input
              type="number"
              class="form-input h-8 w-12 rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
              bind:value={settings.app.general.autoHideDelay}
              placeholder={settings.app.general.autoHideDelay.toString()}
            />
            <div class="ml-5">
              <div>Hide Delay</div>
              <div class="text-xs text-neutral-300">
                Set a delay in seconds before the meter hides after an encounter ends.
              </div>
            </div>
          </div>
        {/if}
        {@render settingOption(
          "general",
          "startLoaOnStart",
          "Auto Launch Lost Ark",
          "Automatically start Lost Ark when the app is opened."
        )}
        <label class="flex items-center gap-2">
          <input
            type="checkbox"
            bind:checked={settings.app.general.startOnBoot}
            onchange={async () => {
              await setStartOnBoot(settings.app.general.startOnBoot);
            }}
            class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600 focus:ring-0"
          />
          <div class="ml-5">
            <div class="text-sm">Start with Windows</div>
            <div class="text-xs text-neutral-300">Automatically start the app when Windows boots up.</div>
          </div>
        </label>
        {@render settingOption(
          "general",
          "lowPerformanceMode",
          "Low Performance Mode",
          "Lowers meter UI update frequency, skips extra rDPS stat calculations. (Requires Restart)"
        )}
        {@render settingOption(
          "general",
          "showNames",
          "Show Player Names",
          "Show player names if it's loaded. If disabled, it will show the class name (e.g. Arcanist)."
        )}
        {@render settingOption(
          "general",
          "showGearScore",
          "Show Gear Score",
          "Show player's item level if it's loaded."
        )}
        {@render settingOption(
          "general",
          "hideNames",
          "Hide Names",
          "Hides player names completely, will not show class name either."
        )}
        {@render settingOption(
          "general",
          "showEsther",
          "Show Esther",
          "Show damage dealt by Esther skills in meter and log view"
        )}
        {@render settingOption(
          "general",
          "hideLogo",
          "Hide Logo in Screenshot",
          'Hides the meter name "LOA Logs" in the screenshot.'
        )}
        <label class="flex items-center gap-2">
          <input
            type="checkbox"
            bind:checked={settings.app.general.bossOnlyDamage}
            onchange={() => {
              setBossOnlyDamage(settings.app.general.bossOnlyDamage);
            }}
            class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
          />
          <div class="ml-5">
            <div class="text-sm">Boss Only Damage</div>
            <div class="text-xs text-neutral-300">Only track damage dealt to bosses.</div>
          </div>
        </label>
        {@render settingOption(
          "general",
          "showDetails",
          "Show Details",
          "Enables live details tab in live meter for your character."
        )}
        {@render settingOption(
          "general",
          "showRaidsOnly",
          "Show Raids Only",
          "Only show raids in recent encounters (bosses with valid difficulty). Logs from cube, paradise, etc. will be hidden."
        )}
        <label class="flex items-center gap-2">
          <input
            type="checkbox"
            bind:checked={settings.app.general.autoIface}
            onchange={() => {}}
            class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
          />
          <div class="ml-5">
            <div class="text-sm">Auto Port Selection</div>
            <div class="text-xs text-neutral-300">Automatically select port to listen on. (Requires Restart)</div>
          </div>
        </label>
        {#if !settings.app.general.autoIface}
          <div>
            <label class="flex items-center">
              <input
                type="number"
                class="form-input h-8 w-18 rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
                bind:value={settings.app.general.port}
                placeholder={settings.app.general.port.toString()}
              />
              <div class="ml-5">
                <div>Port</div>
                <div class="text-xs text-neutral-300">
                  Set custom port if not using default. Default is 6040. (Requires Restart)
                </div>
              </div>
            </label>
          </div>
        {/if}
        {@render settingOption(
          "general",
          "experimentalFeatures",
          "Enable Experimental Features",
          "Enables experimental features that may not be fully complete or stable."
        )}
        <div class="w-fit">
          <label class="flex items-center gap-2">
            <input
              type="checkbox"
              checked={settings.app.general.exitlagCompat}
              class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
              onclick={(e) => {
                e.preventDefault();
                $exitlagOpen = true;
              }}
            />
            <div class="ml-5">
              <div class="text-sm">ExitLag Compatibility</div>
              <div class="text-xs text-neutral-300">Turn on this setting if you're using ExitLag with Lost Ark.</div>
            </div>
          </label>
        </div>
      {:else if currentTab === "Logs"}
        <div class="flex flex-col gap-2">
          <label class="flex items-center justify-between gap-2">
            <div>Minimum Encounter Duration (to be shown)</div>
            <input
              type="text"
              disabled
              class="form-input h-8 w-16 rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
              value={$minDuration[0] + "s"}
            />
          </label>
          <span {...$root} {@attach melt(root)} class="relative flex h-[20px] items-center">
            <span class="h-[3px] w-full bg-neutral-700">
              <span {...$range} {@attach melt(range)} class="h-[3px] bg-accent-500/80"></span>
            </span>

            {#each $ticks as tick}
              <span {...tick} {@attach melt(ticks)} class="h-[3px] w-[3px] rounded-full bg-neutral-300/50"></span>
            {/each}

            <span {...$thumbs[0]} {@attach melt(thumbs)} class="h-5 w-5 rounded-full bg-white focus:ring-0"></span>
          </span>
        </div>
        {@render settingOption(
          "logs",
          "abbreviateHeader",
          "Abbreviate Header",
          "Abbreviates the Total DMG and Total DPS numbers in the header"
        )}
        {@render settingOption(
          "logs",
          "splitPartyDamage",
          "Split Party Damage",
          "Split players into their respective parties for damage dealt"
        )}
        {@render settingOption(
          "logs",
          "splitPartyBuffs",
          "Split Party Buffs",
          "Split players into their respective parties for party buffs"
        )}
        {@render settingOption("logs", "deathTime", "Death Time", "Show how long a party member has died")}
        {@render settingOption(
          "logs",
          "incapacitatedTime",
          "Incapacitated Time",
          "Show how long a party member has been incapacitated for (e.g. on the floor, paralyzed, stunned, grabbed)"
        )}
        {@render settingOption(
          "logs",
          "damage",
          "Damage",
          "Show the damage dealt by the player in the current encounter"
        )}
        {@render settingOption("logs", "ndmg", "nDMG", "Neutral Damage (self damage with incoming buffs removed)")}
        {@render settingOption(
          "logs",
          "rdmg",
          "rDMG",
          "Raid Damage (self damage + damage given to others from synergies and buffs)"
        )}
        {@render settingOption(
          "logs",
          "unbuffedDamage",
          "uDMG",
          "Unbuffed Damage Dealt (damage excluding support buffs/debuffs)"
        )}
        {@render settingOption("logs", "supportContrib", "Contribution %", "Show legacy uDPS Con% contribution column")}
        {@render settingOption("logs", "rdpsContrib", "rCon%", "Show rDPS rCon% contribution column")}
        {@render settingOption(
          "logs",
          "damagePercent",
          "Damage %",
          "Show the damage percentage of the player relative to the entire raid"
        )}
        {@render settingOption("logs", "dps", "DPS", "Show the current damage per second")}
        {@render settingOption(
          "logs",
          "ndps",
          "nDPS",
          "Neutral Damage per second (self damage with incoming buffs removed)"
        )}
        {@render settingOption(
          "logs",
          "rdps",
          "rDPS",
          "Raid Damage per second (self damage + damage given to others from synergies and buffs)"
        )}
        {@render settingOption(
          "logs",
          "unbuffedDps",
          "Unbuffed/Buffed DPS",
          "Pseudo rDPS from in-game Combat Analyzer. Shows damage per second without support buffs"
        )}
        {@render settingOption("logs", "critRate", "Crit Rate", "Show the critical strike rate")}
        {@render settingOption("logs", "critDmg", "Crit Damage", "Show percentage of damage that crit")}
        {@render multiCritOptions("logs")}
        {@render settingOption("logs", "frontAtk", "Front Attack", "Show the front attack percentage")}
        {@render settingOption("logs", "backAtk", "Back Attack", "Show the back attack percentage")}
        {@render settingOption(
          "logs",
          "positionalDmgPercent",
          "Positional Damage %",
          "Show front/back attack percentage as % of total damage"
        )}
        {@render settingOption(
          "logs",
          "percentBuffBySup",
          "Support Buff %",
          "Show the percentage of damage buffed by support attack power buff"
        )}
        {@render settingOption(
          "logs",
          "percentBrand",
          "Support Brand %",
          "Show the percentage of damage buffed by support's brand skill (e.g. Bard's Sound Shock)"
        )}
        {@render settingOption(
          "logs",
          "percentIdentityBySup",
          "Support Identity %",
          "Show the percentage of damage buffed by support identity"
        )}
        {@render settingOption(
          "logs",
          "percentHatBySup",
          "Support Hyper %",
          "Show the percentage of damage buffed by support hyper awakening skill (T Skill)"
        )}
        {@render settingOption("logs", "stagger", "Stagger", "Show the total stagger damage dealt")}
        {@render settingOption("logs", "counters", "Counters", "Show the number of counters hit")}
        {@render settingOption(
          "logs",
          "skillInterrupts",
          "Skill Interrupts",
          "Show how many times player skills were interrupted (broken down by paralysis, push, crowd control, grab, and other)"
        )}
        <div class="mt-4 h-px w-full bg-neutral-600"></div>
        <div class="py-2 text-sm">Skill Breakdown</div>
        {@render settingOption("logs", "damage", "Skill Damage", "Show the total damage dealt by the skill", true)}
        {@render settingOption(
          "logs",
          "unbuffedDamage",
          "Skill Unbuffed Damage",
          "Pseudo rDPS from in-game Combat Analyzer. Show the total damage dealt by the skill without support buffs.",
          true
        )}
        {@render settingOption(
          "logs",
          "damagePercent",
          "Skill Damage %",
          "Show the damage percentage of the skill relative to all skills",
          true
        )}
        {@render settingOption("logs", "dps", "Skill DPS", "Show the damage per second of the skill", true)}
        {@render settingOption(
          "logs",
          "ndps",
          "Skill nDMG / nDPS",
          "Neutral Damage and Neutral DPS per skill (self damage with incoming buffs removed)",
          true
        )}
        {@render settingOption(
          "logs",
          "unbuffedDps",
          "Skill Unbuffed DPS",
          "Pseudo rDPS from in-game Combat Analyzer. Show the dps of the skill without support buffs.",
          true
        )}
        {@render settingOption(
          "logs",
          "critRate",
          "Skill Crit Rate",
          "Show the critical strike rate of the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "adjustedCritRate",
          "Skill Adjusted Crit Rate",
          "Show the adjusted critical strike rate. Hits that are less than 5% of the average cast are excluded. Useful for skills with one big hit and many smaller hits like Doomsday.",
          true
        )}
        {@render settingOption(
          "logs",
          "critDmg",
          "Skill Crit Damage",
          "Show the percentage of damage that crit for the skill",
          true
        )}
        {@render multiCritOptions("logs", true)}
        {@render settingOption(
          "logs",
          "frontAtk",
          "Skill Front Attack",
          "Show the front attack percentage of the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "backAtk",
          "Skill Back Attack",
          "Show the back attack percentage of the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "percentBuffBySup",
          "Support Buff %",
          "Show the percentage of damage of the skill buffed by support",
          true
        )}
        {@render settingOption(
          "logs",
          "percentBrand",
          "Support Brand %",
          "Show the percentage of damage of the skill buffed by support's brand skill (e.g. Bard's Sound Shock)",
          true
        )}
        {@render settingOption(
          "logs",
          "percentIdentityBySup",
          "Support Identity %",
          "Show the percentage of damage of the skill buffed by support identity",
          true
        )}
        {@render settingOption(
          "logs",
          "percentHatBySup",
          "Support Hyper %",
          "Show the percentage of damage of the skill buffed by support hyper awakening skill (T Skill)",
          true
        )}
        {@render settingOption(
          "logs",
          "avgDamage",
          "Skill Average Damage",
          "Show the average damage dealt by the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "maxDamage",
          "Skill Max Damage",
          "Show the maximum damage dealt by the skill",
          true
        )}
        {@render settingOption(
          "logs",
          "casts",
          "Skill Casts",
          "Show the total number of casts of the skill (note: cancelled skills still count as cast)",
          true
        )}
        {@render settingOption(
          "logs",
          "interrupts",
          "Skill Interrupts",
          "Show how many times each skill was interrupted by paralysis, push, crowd control, grab, or other effects",
          true
        )}
        {@render settingOption("logs", "cpm", "Skill Casts/min", "Show the casts per minute of the skill", true)}
        {@render settingOption(
          "logs",
          "hits",
          "Skill Hits",
          "Show the hits of the skill (note: each tick of a multi-hit skill is counted as a hit)",
          true
        )}
        {@render settingOption("logs", "hpm", "Skill Hits/min", "Show the hits per minute of the skill", true)}
      {:else if currentTab === "Meter"}
        <fieldset class="space-y-1.5 border-b border-neutral-700 pb-3">
          <legend class="text-sm font-medium">
            Live meter layout
            {#if settings.app.general.mini}
              <span class="ml-2 text-xs font-normal text-neutral-300">Turn off Mini Mode to use this layout.</span>
            {/if}
          </legend>
          <div class="flex items-center gap-5">
            {#each meterLayouts as [value, label] (value)}
              <label class="flex items-center gap-2">
                <input
                  type="radio"
                  bind:group={settings.app.meter.layout}
                  {value}
                  class="form-radio size-4 border-neutral-500 bg-neutral-700 checked:text-accent-600/80 focus:ring-accent-500 focus:ring-offset-neutral-900"
                />
                {label}
              </label>
            {/each}
          </div>
          {#if settings.app.meter.layout === "compact"}
            <div class="flex flex-wrap items-center gap-1 pt-1 text-xs">
              {#each { length: maxCompactColumns } as _, index (index)}
                <select
                  aria-label={`Damage dealer stat ${index + 1}`}
                  value={columns[index] ?? ""}
                  disabled={index > columns.length}
                  onchange={(event) => setCompactColumn(index, event.currentTarget.value as CompactColumn | "")}
                  class="w-20 rounded-sm border-neutral-600 bg-neutral-700 py-1 pr-6 pl-1 text-xs focus:ring-accent-500 disabled:opacity-50"
                >
                  {#if !columns[index] || (columns[index] !== "dps" && columns.length > minCompactColumns)}
                    <option value="">Off</option>
                  {/if}
                  {#each Object.entries(compactOptions) as [value, option] (value)}
                    {const visible = $derived(columns.includes(value as CompactColumn))}
                    <option {value} disabled={columns[index] === "dps" ? !visible : !columns[index] && visible}>
                      {option.label}
                    </option>
                  {/each}
                </select>
              {/each}
              <label class="flex items-center gap-1.5 whitespace-nowrap sm:ml-2">
                Highlight column
                <select
                  bind:value={settings.app.meter.compactHighlightColumn}
                  class="w-20 rounded-sm border-neutral-600 bg-neutral-700 py-1 pr-6 pl-1 text-xs focus:ring-accent-500"
                >
                  <option value={null}>None</option>
                  {#each columns as column (column)}
                    <option value={column}>{compactOptions[column].label}</option>
                  {/each}
                </select>
              </label>
            </div>
          {/if}
        </fieldset>
        {@render settingOption("meter", "bossInfo", "Boss HP Info", "Show boss info in live meter")}
        {@render settingOption(
          "meter",
          "bossHpBar",
          "Boss HP Bars",
          "Show boss HP bars (e.g. x65) for the current boss. turn this off to show hp percentage."
        )}
        {@render settingOption(
          "meter",
          "splitBossHpBar",
          "Split Boss HP Bar",
          "Add vertical bars to the boss hp at 25%, 50%, and 75% intervals."
        )}
        {@render settingOption(
          "meter",
          "profileShortcut",
          "Profile Shortcut",
          "Show uwu shortcut when hovering over player name"
        )}
        {@render settingOption(
          "meter",
          "showTimeUntilKill",
          "Show Time To Kill",
          "Shows approximate time until Boss HP reaches 0"
        )}
        {@render settingOption(
          "meter",
          "personalBest",
          "Personal Best",
          "Show how your nDPS/Buff Performance compares with your best cleared log of this fight "
        )}
        {@render settingOption(
          "meter",
          "showClassColors",
          "Show Class Colors",
          "Shows class colors in the meter. Width of the bar shows relative % damage dealt."
        )}
        {@render settingOption(
          "meter",
          "splitPartyBuffs",
          "Split Party Buffs",
          "Split players into their respective parties for party buffs"
        )}
        {@render settingOption(
          "meter",
          "pinSelfParty",
          "Pin Player Party",
          "Pin the local player's party to the top of the meter in the when party buffs are split."
        )}
        {@render settingOption(
          "meter",
          "positionalDmgPercent",
          "Positional Damage %",
          "Use damage instead of hit counts for front and back attacks in both layouts and skill breakdowns."
        )}
        <div class="mt-4 h-px w-full bg-neutral-600"></div>
        <div class="py-2 text-sm">Classic roster columns</div>
        {@render settingOption("meter", "deathTime", "Death Time", "Show how long a party member has died")}
        {@render settingOption(
          "meter",
          "incapacitatedTime",
          "Incapacitated Time",
          "Show how long a party member has been incapacitated for (e.g. on the floor, paralyzed, stunned, grabbed)"
        )}
        {@render settingOption("meter", "damage", "Damage", "Show the damage dealt by player in the current encounter")}
        {@render settingOption("meter", "ndmg", "nDMG", "Neutral Damage (self damage with incoming buffs removed)")}
        {@render settingOption(
          "meter",
          "rdmg",
          "rDMG",
          "Raid Damage (self damage + damage given to others from synergies and buffs)"
        )}
        {@render settingOption(
          "meter",
          "unbuffedDamage",
          "uDMG",
          "Unbuffed Damage Dealt (damage excluding support buffs/debuffs)"
        )}
        {@render settingOption(
          "meter",
          "supportContrib",
          "Contribution %",
          "Show legacy uDPS Con% contribution column"
        )}
        {@render settingOption("meter", "rdpsContrib", "rCon%", "Show rDPS rCon% contribution column")}
        {@render settingOption(
          "meter",
          "damagePercent",
          "Damage %",
          "Show the damage percentage of the player relative to the entire raid"
        )}
        {@render settingOption("meter", "dps", "DPS", "Show the current damage per second")}
        {@render settingOption(
          "meter",
          "ndps",
          "nDPS",
          "Neutral Damage per second (self damage with incoming buffs removed)"
        )}
        {@render settingOption(
          "meter",
          "rdps",
          "rDPS",
          "Raid Damage per second (self damage + damage given to others from synergies and buffs)"
        )}
        {@render settingOption(
          "meter",
          "unbuffedDps",
          "Unbuffed/Buffed DPS",
          "Pseudo rDPS from in-game Combat Analyzer. Shows damage per second without support buffs"
        )}
        {@render settingOption("meter", "critRate", "Crit Rate", "Show the critical strike rate")}
        {@render settingOption("meter", "critDmg", "Crit Damage", "Show percentage of damage that crit")}
        {@render multiCritOptions("meter")}
        {@render settingOption("meter", "frontAtk", "Front Attack", "Show the front attack percentage")}
        {@render settingOption("meter", "backAtk", "Back Attack", "Show the back attack percentage")}
        {@render settingOption(
          "meter",
          "percentBuffBySup",
          "Support Buff %",
          "Show the percentage of damage buffed by support attack power buff"
        )}
        {@render settingOption(
          "meter",
          "percentBrand",
          "Support Brand %",
          "Show the percentage of damage buffed by support's brand skill (e.g. Bard's Sound Shock)"
        )}
        {@render settingOption(
          "meter",
          "percentIdentityBySup",
          "Support Identity %",
          "Show the percentage of damage buffed by support identity"
        )}
        {@render settingOption(
          "meter",
          "percentHatBySup",
          "Support Hyper %",
          "Show the percentage of damage buffed by support hyper awakening skill"
        )}
        {@render settingOption("meter", "stagger", "Stagger", "Show the total stagger damage dealt")}
        {@render settingOption("meter", "counters", "Counters", "Show the number of counters hit")}
        {@render settingOption(
          "meter",
          "skillInterrupts",
          "Skill Interrupts",
          "Show how many times your skills were cancelled (interrupted by paralysis, push, crowd control, grab, etc.)"
        )}
        <div class="mt-4 h-px w-full bg-neutral-600"></div>
        <div class="py-2 text-sm">Skill Breakdown</div>
        {@render settingOption("meter", "damage", "Skill Damage", "Show the total damage dealt by the skill", true)}
        {@render settingOption(
          "meter",
          "unbuffedDamage",
          "Skill Unbuffed Damage",
          "Pseudo rDPS from in-game Combat Analyzer. Show the total damage dealt by the skill without support buffs.",
          true
        )}
        {@render settingOption(
          "meter",
          "damagePercent",
          "Skill Damage %",
          "Show the damage percentage of the skill relative to all skills",
          true
        )}
        {@render settingOption("meter", "dps", "Skill DPS", "Show the damage per second of the skill", true)}
        {@render settingOption(
          "meter",
          "ndps",
          "Skill nDMG / nDPS",
          "Neutral Damage and Neutral DPS per skill (self damage with incoming buffs removed)",
          true
        )}
        {@render settingOption(
          "meter",
          "unbuffedDps",
          "Skill Unbuffed DPS",
          "Pseudo rDPS from in-game Combat Analyzer. Show the dps of the skill without support buffs.",
          true
        )}
        {@render settingOption(
          "meter",
          "critRate",
          "Skill Crit Rate",
          "Show the critical strike rate of the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "critDmg",
          "Skill Crit Damage",
          "Show the percentage of damage that crit for the skill",
          true
        )}
        {@render multiCritOptions("meter", true)}
        {@render settingOption(
          "meter",
          "frontAtk",
          "Skill Front Attack",
          "Show the front attack percentage of the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "backAtk",
          "Skill Back Attack",
          "Show the back attack percentage of the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "percentBuffBySup",
          "Support Buff %",
          "Show the percentage of damage of the skill buffed by support",
          true
        )}
        {@render settingOption(
          "meter",
          "percentBrand",
          "Support Brand %",
          "Show the percentage of damage of the skill buffed by support's brand skill (e.g. Bard's Sound Shock)",
          true
        )}
        {@render settingOption(
          "meter",
          "percentIdentityBySup",
          "Support Identity %",
          "Show the percentage of damage of the skill buffed by support identity",
          true
        )}
        {@render settingOption(
          "meter",
          "percentHatBySup",
          "Support Hyper %",
          "Show the percentage of damage of the skill buffed by support hyper awakening skill (T Skill)",
          true
        )}
        {@render settingOption(
          "meter",
          "avgDamage",
          "Skill Average Damage",
          "Show the average damage dealt by the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "maxDamage",
          "Skill Max Damage",
          "Show the maximum damage dealt by the skill",
          true
        )}
        {@render settingOption(
          "meter",
          "casts",
          "Skill Casts",
          "Show the total number of casts of the skill (note: cancelled skills still count as cast)",
          true
        )}
        {@render settingOption(
          "meter",
          "interrupts",
          "Skill Interrupts",
          "Show how many times each skill was interrupted by paralysis, push, crowd control, grab, or other effects",
          true
        )}
        {@render settingOption("meter", "cpm", "Skill Casts/min", "Show the casts per minute of the skill", true)}
        {@render settingOption(
          "meter",
          "hits",
          "Skill Hits",
          "Show the hits of the skill (note: each tick of a multi-hit skill is counted as a hit)",
          true
        )}
        {@render settingOption("meter", "hpm", "Skill Hits/min", "Show the hits per minute of the skill", true)}
      {:else if currentTab === "Mini"}
        {@render settingOption(
          "general",
          "miniEdit",
          "Edit Mini Meter",
          "Preview sample players and drag or resize the window. Turn off when finished."
        )}
        {#if settings.app.general.miniEdit}
          <label class="flex items-center gap-2">
            <select
              bind:value={settings.app.mini.previewPlayers}
              class="form-select rounded-md border-0 bg-neutral-700 text-sm focus:ring-0"
            >
              <option value={4}>4 players</option>
              <option value={8}>8 players</option>
            </select>
            <div class="ml-5 text-sm">Preview Party</div>
          </label>
        {/if}
        {#if isLinux}
          {@render settingOption(
            "general",
            "miniOverlay",
            "Wayland Overlay",
            "Show the mini meter above fullscreen games and never take focus (needs a compositor with layer-shell, e.g. KDE, Hyprland, Sway, niri, and gtk-layer-shell installed). Restart LOA Logs to apply."
          )}
        {/if}
        {@render settingOption(
          "mini",
          "bossHpBar",
          "Boss HP Bars",
          "Show boss HP bars (e.g. x65) for the current boss."
        )}
        <div class="flex flex-col gap-2">
          <p>Player Info</p>
          <div {...$radioRoot} {@attach melt(radioRoot)} class="flex flex-col gap-2">
            {#each infoOptions as option}
              <div class="flex items-center gap-2">
                <button
                  {...$item(option.value)}
                  {@attach melt(item)}
                  class="size-5 cursor-default place-items-center rounded-full bg-neutral-600 shadow-sm hover:bg-neutral-600/80"
                  onclick={() => (settings.app.mini.info = option.value)}
                  id={option.value}
                >
                  {#if $isChecked(option.value)}
                    <div class="h-3 w-3 rounded-full bg-accent-500"></div>
                  {/if}
                </button>
                <label class="pl-5" for={option.value} id="{option}-label">
                  {option.label}
                </label>
              </div>
            {/each}
          </div>
        </div>
      {:else if currentTab === "Buffs"}
        {@render settingOption(
          "buffs",
          "default",
          "Offensive Buffs Only",
          "Only show Damage, Crit, Atk Speed, and Cooldown buffs. Disabling this will show all buffs"
        )}
      {:else if currentTab === "Accessibility"}
        {@render scaleOption("meter")}
        {@render scaleOption("logs")}
        <label class="flex items-center gap-2">
          <input
            type="checkbox"
            bind:checked={settings.app.general.alwaysOnTop}
            onchange={async () => {
              await setAlwaysOnTop(settings.app.general.alwaysOnTop);
            }}
            class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600 focus:ring-0"
          />
          <div class="ml-5">
            <div class="text-sm">Always on Top</div>
            <div class="text-xs text-neutral-300">Sets the live meter to always be on top of other windows.</div>
          </div>
        </label>
        {@render settingOption(
          "general",
          "constantLocalPlayerColor",
          "Constant Local Player Color",
          "Keeps the color for the local player the same regardless of class. (Change in Class Colors)"
        )}
        {@render settingOption(
          "general",
          "splitLines",
          "Split Lines",
          "Split breakdown lines with alternating background colors for better readability"
        )}
        {@render settingOption(
          "general",
          "underlineHovered",
          "Underline Hovered",
          "Underlines the text in the row when hovering over it for better readability"
        )}
        {@render settingOption(
          "general",
          "hideMeterOnStart",
          "Hide Meter on Launch",
          "Hide the meter window when starting the app."
        )}
        {@render settingOption(
          "general",
          "hideLogsOnStart",
          "Hide Logs on Launch",
          "Hide the logs window when starting the app."
        )}
        {#if settings.app.general.isWin11}
          <label class="flex items-center gap-2">
            <input
              type="checkbox"
              bind:checked={settings.app.general.blurWin11}
              onchange={async () => {
                await setBlur(settings.app.general.blurWin11);
              }}
              class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600 focus:ring-0"
            />
            <div class="ml-5">
              <div class="text-sm">Blur Meter Background</div>
              <div class="text-xs text-neutral-300">
                Adds background blur effect to live meter (only works on Windows 10).
              </div>
            </div>
          </label>
        {:else}
          <label class="flex items-center gap-2">
            <input
              type="checkbox"
              bind:checked={settings.app.general.blur}
              onchange={async () => {
                await setBlur(settings.app.general.blur);
              }}
              class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600 focus:ring-0"
            />
            <div class="ml-5">
              <div>Blur Meter Background</div>
              <div class="text-xs text-neutral-300">Adds background blur effect to live meter.</div>
            </div>
          </label>
        {/if}
        {#if settings.app.general.isWin11}
          {@render settingOption(
            "general",
            "transparent",
            "Transparent Meter",
            "Turn off to enable Dark Mode for Windows 11 (with blur setting off)."
          )}
        {:else}
          {@render settingOption(
            "general",
            "transparent",
            "Transparent Meter",
            "Toggle transparent background for live meter."
          )}
        {/if}
      {:else if currentTab === "Database"}
        <DatabaseInfo />
      {:else if currentTab === "Colors"}
        <ClassColors />
      {:else if currentTab === "Shortcuts"}
        <Shortcuts />
      {/if}
    </div>
  </div>
</div>

{#if $exitlagOpen}
  <div {...$exitlagPortalled} {@attach melt(exitlagPortalled)}>
    <div
      {...$exitlagOverlay}
      {@attach melt(exitlagOverlay)}
      class="fixed inset-0 z-50 bg-black/50"
      transition:fade={{ duration: 150 }}
    ></div>
    <div
      class="fixed top-1/2 left-1/2 z-50 w-[28rem] -translate-x-1/2 -translate-y-1/2 rounded-xl bg-neutral-800/40 p-6 shadow-lg drop-shadow-xl backdrop-blur-xl
      {settings.app.general.accentColor} flex flex-col gap-4 text-white"
      {...$exitlagContent}
      {@attach melt(exitlagContent)}
    >
      <h2 {...$exitlagTitle} {@attach melt(exitlagTitle)} class="text-lg font-semibold">
        {settings.app.general.exitlagCompat ? "Disable ExitLag Compatibility" : "Enable ExitLag Compatibility"}
      </h2>
      <p {...$exitlagDescription} {@attach melt(exitlagDescription)} class="text-sm text-neutral-300">
        LOA Logs needs to restart to apply this change. Your game will disconnect back to server select.
      </p>
      <div class="flex justify-end gap-3">
        <button
          class="rounded-md bg-neutral-700 px-3 py-1.5 text-sm hover:bg-neutral-600 focus:ring-0 disabled:opacity-50"
          disabled={applyingExitlag}
          onclick={() => {
            $exitlagOpen = false;
          }}
        >
          Cancel
        </button>
        <button
          class="rounded-md bg-accent-500/70 px-3 py-1.5 text-sm hover:bg-accent-500/60 focus:ring-0 disabled:opacity-50"
          disabled={applyingExitlag}
          onclick={async () => {
            applyingExitlag = true;
            settings.app.general.exitlagCompat = !settings.app.general.exitlagCompat;
            await stopNineveh();
            await relaunchApp();
          }}
        >
          {applyingExitlag ? "Restarting..." : "Confirm"}
        </button>
      </div>
    </div>
  </div>
{/if}
