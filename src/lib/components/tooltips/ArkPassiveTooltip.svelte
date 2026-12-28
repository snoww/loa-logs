<script module lang="ts">
  const INDEX_COLORS = ["bg-sky-500/80", "bg-green-600/80", "bg-amber-600/80"];
  export { renderArkGridIndex };
</script>

<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";

  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { AP, type APTypes } from "#lib/constants/classes.ts";
  import { EFTable_ArkPassive } from "#lib/constants/EFTable_ArkPassive.ts";
  import type { EntityState } from "#lib/entity.svelte.ts";
  import type { ArkPassiveNode } from "#lib/types.ts";
  import { isSupportSpec, LOA_BIBLE_URL, normalizeIlvl } from "#lib/utils.ts";
  import { getArkGridOrderNames } from "#lib/utils/arkGrid.ts";

  import { playerName } from "./ClassTooltip.svelte";

  const { state }: { state: EntityState } = $props();

  let arkPassiveSpec = $derived.by(() => {
    if (!state.entity.arkPassiveData || !state.entity.arkPassiveData.enlightenment) return "";
    for (const node of state.entity.arkPassiveData.enlightenment) {
      const specName = getSpecFromArkPassive(node);
      if (specName !== "Unknown") {
        return specName;
      }
    }
  });

  let arkGridOrderRows = $derived.by(() => {
    const order = state.entity.arkPassiveData?.arkGridOrder;
    const names = getArkGridOrderNames(state.entity.arkPassiveData?.enlightenment);
    const row = (index: number | undefined, coreType: 0 | 1 | 2) => ({
      index,
      name: index ? names?.[coreType][index - 1] : undefined
    });

    return [row(order?.sun, 0), row(order?.moon, 1), row(order?.star, 2)];
  });

  function getSpecFromArkPassive(node: ArkPassiveNode): string {
    switch (node.id) {
      case 2160000:
        return "Berserker Technique";
      case 2160010:
        return "Mayhem";
      case 2170000:
        return "Lone Knight";
      case 2170010:
        return "Combat Readiness";
      case 2180000:
        return "Rage Hammer";
      case 2180010:
        return "Gravity Training";
      case 2360000:
        return "Judgment";
      case 2360010:
        return "Blessed Aura";
      case 2450000:
        return "Punisher";
      case 2450010:
        return "Predator";
      case 2480000:
        return "Shining Knight";
      case 2480100:
        return "Liberator";
      case 2230000:
        return "Ultimate Skill: Taijutsu";
      case 2230100:
        return "Shock Training";
      case 2220000:
        return "First Intention";
      case 2220100:
        return "Esoteric Skill Enhancement";
      case 2240000:
        return "Supreme Art";
      case 2240100:
        return "Robust Spirit";
      case 2340000:
        return "Control";
      case 2340100:
        return "Pinnacle";
      case 2470000:
        return "Brawl King Storm";
      case 2470100:
        return "Asura's Path";
      case 2390000:
        return "Esoteric Flurry";
      case 2390100:
        return "Deathblow";
      case 2300000:
        return "Barrage Enhancement";
      case 2300100:
        return "Firepower Enhancement";
      case 2290000:
        return "Enhanced Weapon";
      case 2290100:
        return "Pistoleer";
      case 2280000:
        return "Death Strike";
      case 2280100:
        return "Loyal Companion";
      case 2350000:
        return "Evolutionary Legacy";
      case 2350100:
        return "Arthetinean Skill";
      case 2380000:
        return "Peacemaker";
      case 2380100:
        return "Time to Hunt";
      case 2370000:
        return "Igniter";
      case 2370100:
        return "Reflux";
      case 2190000:
        return "Grace of the Empress";
      case 2190100:
        return "Order of the Emperor";
      case 2200000:
        return "Communication Overflow";
      case 2200100:
        return "Master Summoner";
      case 2210000:
        return "Desperate Salvation";
      case 2210100:
        return "True Courage";
      case 2270000:
        return "Demonic Impulse";
      case 2270600:
        return "Perfect Suppression";
      case 2250000:
        return "Surge";
      case 2250600:
        return "Remaining Energy";
      case 2260000:
        return "Lunar Voice";
      case 2260600:
        return "Hunger";
      case 2460000:
        return "Full Moon Harvester";
      case 2460600:
        return "Night's Edge";
      case 2320000:
        return "Wind Fury";
      case 2320600:
        return "Drizzle";
      case 2310000:
        return "Full Bloom";
      case 2310600:
        return "Recurrence";
      case 2330000:
        return "Ferality";
      case 2330100:
        return "Phantom Beast Awakening";
      case 220500000:
        return "Time Wielder";
      case 220500100:
        return "Space Wielder";
      case 2490000:
        return "Hellfire Successor";
      case 2490100:
        return "Dreadful Roar";
      default:
        return "Unknown";
    }
  }
</script>

{#snippet renderTree(name: string, tree?: ArkPassiveNode[])}
  {const [text, color] = $derived(AP[name as APTypes])}
  {#if tree && tree.length}
    <div class="text-purple-400">[{text}]</div>
    <div class="flex flex-col">
      {#each tree as node}
        {const data = $derived(EFTable_ArkPassive[node.id])}
        {#if data}
          <div class="flex items-center gap-1">
            <div class={color}>T{data[3] + 1} {data[0]}</div>
            <span class="text-white">Lv. {node.lv}</span>
          </div>
        {/if}
      {/each}
    </div>
  {/if}
{/snippet}

{#snippet renderArkGridIndex(index?: number, compact = false)}
  <span
    class="flex {compact ? 'size-[1em]' : 'size-4'} items-center justify-center rounded-sm font-mono text-white {index
      ? INDEX_COLORS[index - 1]
      : 'bg-neutral-700/80'}"
  >
    {index}
  </span>
{/snippet}

{#snippet tooltip()}
  <div class="flex flex-col">
    <div class="flex items-center gap-1">
      {#if state.encounter.compactMeter}
        {@render playerName(state)}
      {:else}
        <p>{state.name}</p>
      {/if}
      {#if state.entity.loadoutHash && !state.encounter.compactMeter}
        <button
          class="text-xs text-neutral-300 underline"
          title="View Loadout Snapshot"
          onclick={(e) => {
            e.stopPropagation();
            openUrl(LOA_BIBLE_URL + `/character/snapshot/${state.entity.loadoutHash}`);
          }}
        >
          Loadout Snapshot
        </button>
      {/if}
    </div>
    {#if state.entity.combatPower}
      <p class="text-xs {isSupportSpec(state.entity.spec) ? 'text-green-400' : 'text-red-400'}">
        {normalizeIlvl(state.entity.combatPower)} Combat Power
      </p>
    {/if}
    <div class="text-xs">
      {#if state.entity.arkPassiveData?.arkGridOrder}
        <div class="mb-1">
          <div class="text-purple-400">[Ark Grid]</div>
          <div class="flex flex-col gap-0.5 text-xs">
            {#each arkGridOrderRows as row}
              <div class="flex h-4 items-center gap-1">
                {@render renderArkGridIndex(row.index)}
                {#if row.name}
                  <span class="text-neutral-200">{row.name}</span>
                {/if}
              </div>
            {/each}
          </div>
        </div>
      {/if}
      {#if state.entity.arkPassiveData && state.entity.spec && !state.encounter.live}
        {#if arkPassiveSpec === state.entity.spec}
          {@render renderTree("evolution", state.entity.arkPassiveData.evolution)}
          {@render renderTree("enlightenment", state.entity.arkPassiveData.enlightenment)}
          {@render renderTree("leap", state.entity.arkPassiveData.leap)}
        {:else}
          <div class="text-violet-400">Mismatched Ark Passive Data</div>
        {/if}
      {/if}
    </div>
  </div>
{/snippet}

<QuickTooltip {tooltip} delay={500} class="truncate">
  {state.name}
</QuickTooltip>
