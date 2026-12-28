<script lang="ts">
  import { onDestroy } from "svelte";

  import Card from "#lib/components/Card.svelte";
  import { critTooltip } from "#lib/components/CritColumns.svelte";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { middot } from "#lib/components/Snippets.svelte";
  import BuffTooltip from "#lib/components/tooltips/BuffTooltip.svelte";
  import { IconChevronLeft, IconChevronRight } from "#lib/icons.ts";
  import { focusedCast } from "#lib/stores.svelte.js";
  import type { EncounterDamageStats, Entity } from "#lib/types.ts";
  import { abbreviateNumber, customRound, getSkillIcon, timestampToMinutesAndSeconds } from "#lib/utils.ts";
  import { getSkillCastBuffs, getSkillCastSupportBuffs } from "#lib/utils/buffs.ts";
  import { critTierNames, getCastCritStats } from "#lib/utils/crit.ts";

  let {
    player,
    encounterDamageStats
  }: {
    player: Entity;
    encounterDamageStats: EncounterDamageStats;
  } = $props();

  type buffTypes = "Party" | "Self" | "Misc";
  let buffType: buffTypes = $state("Party");
  let skill = $derived(focusedCast.skillId ? player.skills[focusedCast.skillId] : undefined);
  let cast = $derived(skill?.skillCastLog?.[focusedCast.cast]);
  let castCritStats = $derived(skill?.critTiers && cast ? getCastCritStats(cast.hits) : undefined);
  let summary = $derived.by(() => {
    const result = {
      maxHitDamage: 0,
      totalCastDamage: 0,
      totalCastUnbuffedDamage: 0,
      anyUdmg: false,
      anyNdmg: false,
      crits: 0,
      critDamage: 0,
      bas: 0,
      fas: 0,
      supportBuffs: { buff: 0, brand: 0, identity: 0 }
    };
    for (const hit of cast?.hits ?? []) {
      result.maxHitDamage = Math.max(result.maxHitDamage, hit.damage);
      result.totalCastDamage += hit.damage;
      result.totalCastUnbuffedDamage += hit.unbuffedDamage ?? 0;
      if (hit.unbuffedDamage && hit.unbuffedDamage !== hit.damage) result.anyUdmg = true;
      if (hit.rdpsDamageReceived > 0) result.anyNdmg = true;
      if (hit.crit) {
        result.crits++;
        result.critDamage += hit.damage;
      }
      if (hit.backAttack) result.bas++;
      if (hit.frontAttack) result.fas++;
      const buffs = getSkillCastSupportBuffs(hit, encounterDamageStats);
      result.supportBuffs.buff += buffs.buff;
      result.supportBuffs.brand += buffs.brand;
      result.supportBuffs.identity += buffs.identity;
    }
    return result;
  });

  let allGroupedBuffs = $derived.by(() => {
    if (!cast) return;
    return cast.hits.map((hit) => getSkillCastBuffs(hit, encounterDamageStats, player, buffType));
  });

  onDestroy(() => {
    focusedCast.skillId = 0;
    focusedCast.cast = 0;
  });

  function getHighestDamageCastIndex() {
    if (!skill) return 0;
    let highestDamage = 0;
    let highestIndex = 0;
    for (const [i, cast] of skill.skillCastLog.entries()) {
      const totalDamage = cast.hits.reduce((total, hit) => total + hit.damage, 0);
      if (totalDamage > highestDamage) {
        highestDamage = totalDamage;
        highestIndex = i;
      }
    }

    focusedCast.cast = highestIndex;
  }
</script>

{#snippet stats(stat: string, rate: number)}
  <p>{stat}: <span class="font-semibold">{customRound(rate * 100)}%</span></p>
{/snippet}
{#snippet changeBuffType(type: buffTypes)}
  <button
    onclick={() => (buffType = type)}
    class="hover:text-accent-500/80 {type === buffType ? 'text-accent-500/70' : ''}"
  >
    {type}
  </button>
{/snippet}

<Card class="mt-4 mb-80">
  <div class="bg-black/10 px-3 py-2 font-medium">Skill Cast Details</div>
  <div class="overflow-x-scroll px-3 py-2">
    {#if focusedCast.skillId === 0}
      <div>Click on a skill icon in the chart above to show details.</div>
    {:else if cast && skill}
      <div class="flex flex-col gap-2">
        <!-- cast controls -->
        <div class="flex items-center gap-2">
          <button
            class="rounded-sm bg-accent-500/70 px-1 py-0.5 hover:bg-accent-500/80"
            onclick={getHighestDamageCastIndex}
          >
            <QuickTooltip tooltip="Show Highest Damage Cast" placement="top">Max Cast</QuickTooltip>
          </button>
          <button
            class="px-2 hover:text-accent-500/80"
            onclick={() => {
              focusedCast.cast = Math.max(0, focusedCast.cast - 1);
            }}
          >
            <QuickTooltip tooltip="Previous Cast" placement="top">
              <IconChevronLeft />
            </QuickTooltip>
          </button>
          <button
            class="px-2 hover:text-accent-500/80"
            onclick={() => {
              focusedCast.cast = Math.min(skill!.skillCastLog.length - 1, focusedCast.cast + 1);
            }}
          >
            <QuickTooltip tooltip="Next Cast" placement="top">
              <IconChevronRight />
            </QuickTooltip>
          </button>
        </div>

        <!-- skill name -->
        <div class="flex items-center gap-2">
          <img class="size-7 rounded-sm" src={getSkillIcon(skill.icon)} alt={skill.name} />
          <div class="font-semibold">{skill.name} #{focusedCast.cast + 1}</div>
        </div>

        <!-- cast time -->
        <div class="font-mono text-xs select-text">
          {#if cast.last - cast.timestamp === 0}
            <!-- instant cast / instant hit / no hit -->
            {timestampToMinutesAndSeconds(cast.timestamp, false, true)}
          {:else}
            {timestampToMinutesAndSeconds(cast.timestamp, false, true)} -
            {timestampToMinutesAndSeconds(cast.last, false, true)} ({((cast.last - cast.timestamp) / 1000).toFixed(2)}s)
          {/if}
        </div>

        <!-- cast summary -->
        <div class="flex flex-col gap-0.5">
          <div>Total Damage: <span class="font-semibold">{abbreviateNumber(summary.totalCastDamage)}</span></div>
          <div>
            Total Unbuffed Damage:
            <span class="font-semibold">
              {summary.totalCastUnbuffedDamage > 0 ? abbreviateNumber(summary.totalCastUnbuffedDamage) : "N/A"}
            </span>
          </div>
        </div>
        {#if !cast.hits.length}
          <div>No Hits</div>
        {:else}
          <div class="flex flex-col">
            <div class="flex items-center gap-2">
              {@render stats("Crit", summary.crits / cast.hits.length)}
              {@render middot()}
              {@render stats("CDMG", summary.totalCastDamage > 0 ? summary.critDamage / summary.totalCastDamage : 0)}
              {#if summary.bas > 0}
                {@render middot()}
                {@render stats("BA", summary.bas / cast.hits.length)}
              {/if}
              {#if summary.fas > 0}
                {@render middot()}
                {@render stats("FA", summary.fas / cast.hits.length)}
              {/if}
            </div>
            {#if castCritStats?.multiCritRate}
              <div class="flex items-center gap-2">
                <QuickTooltip tooltip={critTooltip} tooltipProps={castCritStats}>
                  {@render stats("MC", castCritStats.multiCritRate)}
                </QuickTooltip>
                {@render middot()}
                {@render stats("MCDMG", castCritStats.multiCritDmg)}
                {@render middot()}
                {@render stats("eCRIT", castCritStats.effectiveCritRate)}
              </div>
            {/if}
            <div class="flex items-center gap-2">
              {@render stats(
                "Buff",
                summary.totalCastDamage > 0 ? summary.supportBuffs.buff / summary.totalCastDamage : 0
              )}
              {@render middot()}
              {@render stats(
                "Brand",
                summary.totalCastDamage > 0 ? summary.supportBuffs.brand / summary.totalCastDamage : 0
              )}
              {@render middot()}
              {@render stats(
                "Identity",
                summary.totalCastDamage > 0 ? summary.supportBuffs.identity / summary.totalCastDamage : 0
              )}
            </div>
          </div>

          <!-- cast details -->
          <table class="table-fixed [&_td]:pr-2">
            <thead>
              <tr>
                <td class="w-12 font-semibold">
                  <QuickTooltip tooltip="Each damage tick" class="w-fit">Hits</QuickTooltip>
                </td>
                <td class="w-18 font-semibold">
                  <QuickTooltip tooltip="Time since cast start" class="w-fit">Elapsed</QuickTooltip>
                </td>
                <td class="w-18 font-semibold">
                  <QuickTooltip tooltip="Time since the previous hit or cast start for the first hit" class="w-fit">
                    Ticks
                  </QuickTooltip>
                </td>
                <td class="w-12 font-semibold">
                  <QuickTooltip tooltip="Hit modifiers, e.g. Crit, BA, FA" class="w-fit">Mods</QuickTooltip>
                </td>
                <td class="w-16 font-semibold">
                  <QuickTooltip tooltip="Stagger dealt by this hit" class="w-fit">Stagger</QuickTooltip>
                </td>
                <td class="w-36 font-semibold">
                  <QuickTooltip tooltip="Hit damage relative to the strongest hit in this cast" class="w-fit">
                    DMG
                  </QuickTooltip>
                </td>
                {#if summary.anyUdmg}
                  <td class="w-16 font-semibold">
                    <QuickTooltip tooltip="Hit unbuffed damage" class="w-fit">uDMG</QuickTooltip>
                  </td>
                {/if}
                {#if summary.anyNdmg}
                  <td class="w-16 font-semibold">
                    <QuickTooltip tooltip="Neutral damage (self damage with incoming buffs removed)" class="w-fit">
                      nDMG
                    </QuickTooltip>
                  </td>
                {/if}
                <td class="font-semibold">
                  <QuickTooltip tooltip="Choose which buffs to view" class="flex w-fit items-center gap-1">
                    {@render changeBuffType("Party")}
                    {@render middot()}
                    {@render changeBuffType("Self")}
                    {@render middot()}
                    {@render changeBuffType("Misc")}
                  </QuickTooltip>
                </td>
              </tr>
            </thead>
            <tbody>
              {#each cast.hits as hit, i (i)}
                {const timestamp = $derived(timestampToMinutesAndSeconds(hit.timestamp, false, true))}
                {const previous = $derived(cast.hits[i - 1]?.timestamp ?? cast.timestamp)}
                {const critColor = $derived(
                  !hit.crit ? "" : (hit.criticalTier ?? 1) >= 2 ? "text-red-300" : "text-amber-300"
                )}
                <tr>
                  <td class="h-7 font-mono">#{i + 1}</td>
                  <td class="font-mono">
                    <QuickTooltip tooltip={timestamp} class="w-fit">
                      +{((hit.timestamp - cast.timestamp) / 1000).toFixed(2)}s
                    </QuickTooltip>
                  </td>
                  <td class="font-mono text-neutral-400">
                    <QuickTooltip tooltip={timestamp} class="w-fit">
                      +{((hit.timestamp - previous) / 1000).toFixed(2)}s
                    </QuickTooltip>
                  </td>
                  <td class="font-mono">
                    <div class="flex items-center gap-1">
                      {#if hit.crit}
                        <QuickTooltip
                          tooltip={
                            hit.criticalTier ? `${critTierNames[hit.criticalTier]} Critical Hit` : "Critical Hit"
                          }
                          class="w-fit {critColor}"
                        >
                          C{hit.criticalTier ?? ""}
                        </QuickTooltip>
                      {/if}
                      {#if hit.backAttack}
                        <QuickTooltip tooltip="Back Attack" class="w-fit text-blue-300">B</QuickTooltip>
                      {/if}
                      {#if hit.frontAttack}
                        <QuickTooltip tooltip="Front Attack" class="w-fit text-emerald-300">F</QuickTooltip>
                      {/if}
                      {#if !hit.crit && !hit.backAttack && !hit.frontAttack}
                        -
                      {/if}
                    </div>
                  </td>
                  <td class="font-mono">
                    <QuickTooltip tooltip={hit.stagger ? hit.stagger.toLocaleString() : "N/A"} class="w-fit">
                      {#if hit.stagger}
                        {abbreviateNumber(hit.stagger)}
                      {:else}
                        -
                      {/if}
                    </QuickTooltip>
                  </td>
                  <td class="font-mono {critColor}">
                    <QuickTooltip tooltip={hit.damage.toLocaleString()} class="flex w-fit items-center gap-2">
                      <div class="w-16 shrink-0">
                        <div
                          class="h-1.5 rounded-xs bg-current"
                          style:width={`${summary.maxHitDamage > 0 ? (hit.damage / summary.maxHitDamage) * 100 : 0}%`}
                        ></div>
                      </div>
                      {abbreviateNumber(hit.damage)}
                    </QuickTooltip>
                  </td>
                  {#if summary.anyUdmg}
                    <td class="font-mono">
                      {#if hit.unbuffedDamage && hit.unbuffedDamage !== hit.damage}
                        <QuickTooltip tooltip={hit.unbuffedDamage.toLocaleString()} class="w-fit">
                          {abbreviateNumber(hit.unbuffedDamage)}
                        </QuickTooltip>
                      {:else}
                        -
                      {/if}
                    </td>
                  {/if}
                  {#if summary.anyNdmg}
                    <td class="font-mono">
                      {#if hit.rdpsDamageReceived > 0}
                        {const ndmg = $derived(hit.damage - hit.rdpsDamageReceived)}
                        <QuickTooltip tooltip={ndmg.toLocaleString()} class="w-fit">
                          {abbreviateNumber(ndmg)}
                        </QuickTooltip>
                      {:else}
                        -
                      {/if}
                    </td>
                  {/if}
                  <td>
                    <div class="flex">
                      {#if allGroupedBuffs && allGroupedBuffs[i] && allGroupedBuffs[i].size > 0}
                        {#each allGroupedBuffs[i] as [key, groupedBuffs] (key)}
                          {#each groupedBuffs as [id, buff] (id)}
                            <BuffTooltip {buff} size="size-6" />
                          {/each}
                        {/each}
                      {:else}
                        -
                      {/if}
                    </div>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    {/if}
  </div>
</Card>
