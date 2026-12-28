<script module lang="ts">
  import type { LogColumn } from "#lib/column.ts";
  import { EntityState } from "#lib/entity.svelte.js";
  import { SkillState } from "#lib/skill.svelte.js";
  import { settings } from "#lib/stores.svelte.js";
  import { abbreviateNumber, abbreviateNumberSplit, customRound, isSupportSpec } from "#lib/utils.ts";
  import { hyperAwakeningIds } from "#lib/utils/buffs.ts";

  import { multiCritColumns } from "./CritColumns.svelte";
  import { damageValue, percentValue } from "./Snippets.svelte";

  export function getSortedBreakdownColumns(isSupport: boolean): LogColumn<EntityState, SkillState>[] {
    if (!isSupport) return playerBreakdownColumns;
    return [...playerBreakdownColumns].sort((a, b) => (a.supportPriority ?? 999) - (b.supportPriority ?? 999));
  }

  export const playerBreakdownColumns: LogColumn<EntityState, SkillState>[] = [
    // Damage
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.damage;
      },
      headerText: "DMG",
      headerTooltip: "Damage Dealt",
      value: damage,
      valueTooltip: damageTooltip,
      supportPriority: 4
    },

    // Unbuffed damage dealt
    {
      show(enc) {
        if (!enc.encounter.curSettings.breakdown.unbuffedDamage) return false;
        return enc.anyUnbuffedDamage;
      },
      headerText: "uDMG",
      headerTooltip: "Unbuffed Damage Dealt (damage dealt excluding buffs or debuffs from the support)",
      value: unbuffedDamage,
      valueTooltip: unbuffedDamageTooltip,
      supportPriority: 7
    },

    // Neutral damage
    {
      show(enc) {
        if (isSupportSpec(enc.entity.spec)) return false;
        if (!enc.encounter.curSettings.breakdown.ndps) return false;
        return enc.encounter.anyRdpsContributions;
      },
      headerText: "nDMG",
      headerTooltip: "Neutral Damage (self damage with incoming buffs removed)",
      value: ndmg,
      valueTooltip: ndmgTooltip
    },

    // Buffed damage (support's view)
    {
      show(enc) {
        return enc.hasUdpsContributions;
      },
      headerText: "bDMG",
      headerTooltip: "Total Damage Buffed",
      value: buffedDamage,
      valueTooltip: buffedDamageTooltip,
      supportPriority: 1
    },

    // DPS
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.dps;
      },
      headerText: "DPS",
      headerTooltip: "Damage per second",
      value: dps,
      valueTooltip: dpsTooltip,
      supportPriority: 5
    },

    // Unbuffed DPS
    {
      show(enc) {
        if (!enc.encounter.curSettings.breakdown.unbuffedDps) return false;
        return enc.anyUnbuffedDamage;
      },
      headerText: "uDPS",
      headerTooltip: "Unbuffed Damage per second (DPS excluding buffs or debuffs from the support)",
      value: unbuffedDps,
      valueTooltip: unbuffedDpsTooltip,
      supportPriority: 8
    },

    // Neutral DPS
    {
      show(enc) {
        if (isSupportSpec(enc.entity.spec)) return false;
        if (!enc.encounter.curSettings.breakdown.ndps) return false;
        return enc.encounter.anyRdpsContributions;
      },
      headerText: "nDPS",
      headerTooltip: "Neutral Damage per second (self damage with incoming buffs removed)",
      value: ndps,
      valueTooltip: ndpsTooltip
    },

    // Buffed dps (support's view)
    {
      show(enc) {
        return enc.hasUdpsContributions;
      },
      headerText: "bDPS",
      headerTooltip: "Damage Per Second Buffed",
      value: buffedDps,
      valueTooltip: buffedDpsTooltip,
      supportPriority: 2
    },

    // Damage %
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.damagePercent;
      },
      headerText: "D%",
      headerTooltip: "Damage %",
      value: damagePct,
      valueTooltip: null,
      supportPriority: 6
    },

    // Buffed damage % (support's view)
    {
      show(enc) {
        return enc.hasUdpsContributions;
      },
      headerText: "bD%",
      headerTooltip: "Percentage of Total Buffed",
      value: buffedPct,
      valueTooltip: null,
      supportPriority: 3
    },

    // Crit %
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.critRate;
      },
      headerText: "CRIT",
      headerTooltip: "Crit %",
      value: critPct,
      valueTooltip: null
    },

    // Adjusted Crit %
    {
      show(enc) {
        return !enc.encounter.live && settings.app.logs.breakdown.adjustedCritRate;
      },
      headerText: "aCRIT",
      headerTooltip: "Adjusted Crit %",
      value: adjCritPct,
      valueTooltip: null,
      width: "w-14"
    },

    // Crit Damage %
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.critDmg;
      },
      headerText: "CDMG",
      headerTooltip: "% Damage that Crit",
      value: critDmgPct,
      valueTooltip: null,
      width: "w-14"
    },

    ...multiCritColumns.map((column) => ({
      ...column,
      show: (enc: EntityState) => enc.encounter.curSettings.breakdown[column.setting] && !!enc.critStats,
      valueTooltip: null,
      width: "w-14"
    })),

    // Front Attack %
    {
      show(enc) {
        return (
          !enc.encounter.curSettings.positionalDmgPercent &&
          enc.encounter.curSettings.breakdown.frontAtk &&
          enc.anyFrontAttacks
        );
      },
      headerText: "F.A",
      headerTooltip: "Front Attack %",
      value: faPct,
      valueTooltip: null
    },

    // Front Attack Damage %
    {
      show(enc) {
        return (
          enc.encounter.curSettings.positionalDmgPercent &&
          enc.encounter.curSettings.breakdown.frontAtk &&
          enc.anyFrontAttacks
        );
      },
      headerText: "F.AD%",
      headerTooltip: "Front Attack Damage %",
      value: fadPct,
      valueTooltip: fadTooltip,
      width: "w-14"
    },

    // Back Attack %
    {
      show(enc) {
        return (
          !enc.encounter.curSettings.positionalDmgPercent &&
          enc.encounter.curSettings.breakdown.backAtk &&
          enc.anyBackAttacks
        );
      },
      headerText: "B.A",
      headerTooltip: "Back Attack %",
      value: baPct,
      valueTooltip: null
    },

    // Back Attack Damage %
    {
      show(enc) {
        return (
          enc.encounter.curSettings.positionalDmgPercent &&
          enc.encounter.curSettings.breakdown.backAtk &&
          enc.anyBackAttacks
        );
      },
      headerText: "B.AD%",
      headerTooltip: "Back Attack Damage %",
      value: badPct,
      valueTooltip: badTooltip,
      width: "w-14"
    },

    // Support Buff %
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.percentBuffBySup && enc.anySupportBuff;
      },
      headerText: "Buff%",
      headerTooltip: "% Damage buffed by Support Atk. Power Buff",
      value: buffPct,
      valueTooltip: null
    },

    // Brand %
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.percentBrand && enc.anySupportBrand;
      },
      headerText: "B%",
      headerTooltip: "% Damage buffed by Brand",
      value: brandPct,
      valueTooltip: null
    },

    // Iden %
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.percentIdentityBySup && enc.anySupportIdentity;
      },
      headerText: "Iden%",
      headerTooltip: "% Damage buffed by Support Identity",
      value: idenPct,
      valueTooltip: null
    },

    // T%
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.percentHatBySup && enc.anySupportHat;
      },
      headerText: "T%",
      headerTooltip: "% Damage buffed by Support Hyper Awakening Skill (T Skill)",
      value: tSkillPct,
      valueTooltip: null
    },

    // APH
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.avgDamage;
      },
      headerText: "APH",
      headerTooltip: "Skill Average Damage per Hit",
      value: avgPerHit,
      valueTooltip: avgPerHitTooltip
    },

    // APC
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.avgDamage;
      },
      headerText: "APC",
      headerTooltip: "Skill Average Damage per Cast",
      value: avgPerCast,
      valueTooltip: avgPerCastTooltip
    },

    // Max Hit
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.maxDamage;
      },
      headerText: "MaxH",
      headerTooltip: "Skill Max Hit Damage",
      value: maxHit,
      valueTooltip: maxHitTooltip
    },

    // Max Cast
    {
      show(enc) {
        return !enc.encounter.live && enc.encounter.curSettings.breakdown.maxDamage;
      },
      headerText: "MaxC",
      headerTooltip: "Skill Max Cast Damage",
      value: maxCast,
      valueTooltip: maxCastTooltip
    },

    // Casts
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.casts;
      },
      headerText: "Casts",
      headerTooltip: "Number of casts",
      value: casts,
      valueTooltip: null
    },

    // CPM
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.cpm;
      },
      headerText: "CPM",
      headerTooltip: "Casts per minute",
      value: castsPerMinute,
      valueTooltip: null
    },

    // Hits
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.hits;
      },
      headerText: "Hits",
      headerTooltip: "Number of hits",
      value: hits,
      valueTooltip: null,
      width: "w-10"
    },

    // HPM
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.hpm;
      },
      headerText: "HPM",
      headerTooltip: "Hits per minute",
      value: hitsPerMinute,
      valueTooltip: null
    },

    // Cooldown Ratio %
    {
      show(enc) {
        return enc.anyCooldownRatio;
      },
      headerText: "CDR%",
      headerTooltip: "Cooldown Ratio % - Percentage of time a skill was on cooldown",
      value: cooldownEfficiency,
      valueTooltip: cooldownEfficiencyTooltip
    },

    // Stagger
    {
      show(enc) {
        return enc.anyStagger;
      },
      headerText: "STAG",
      headerTooltip: "Total Stagger Damage",
      value: stagger,
      valueTooltip: staggerTooltip
    },

    // Skill Interrupts
    {
      show(enc) {
        return enc.encounter.curSettings.breakdown.interrupts && enc.anySkillInterrupts;
      },
      headerText: "INT",
      headerTooltip: "Times this skill was interrupted by paralysis, push, crowd control, grab, or other effects",
      value: skillInterrupts,
      valueTooltip: skillInterruptsTooltip,
      width: "w-10"
    },

    // Damage reduced (support's view)
    {
      show(enc) {
        return enc.hasDrContributions;
      },
      headerText: "DR",
      headerTooltip: "Total Damage Reduced by Skill",
      value: drDamage,
      valueTooltip: drDamageTooltip
    }
  ];
</script>

{#snippet damage(state: SkillState)}
  {@render damageValue(state.skillDamageString)}
{/snippet}

{#snippet damageTooltip(state: SkillState)}
  {state.skill.totalDamage.toLocaleString()}
{/snippet}

{#snippet dps(state: SkillState)}
  {@render damageValue(state.skillDpsString)}
{/snippet}

{#snippet dpsTooltip(state: SkillState)}
  {state.skillDps.toLocaleString()}
{/snippet}

{#snippet damagePct(state: SkillState)}
  {@render percentValue(customRound((state.skill.totalDamage / state.entity.damageDealt) * 100))}
{/snippet}

{#snippet critPct(state: SkillState)}
  {#if state.skill.special || state.skill.isHyperAwakening || hyperAwakeningIds.has(state.skill.id)}
    -
  {:else}
    {@render percentValue(state.critPercentage)}
  {/if}
{/snippet}

{#snippet adjCritPct(state: SkillState)}
  {#if
    state.adjustedCrit &&
    !state.skill.special &&
    !state.skill.isHyperAwakening &&
    !hyperAwakeningIds.has(state.skill.id)
  }
    {@render percentValue(state.adjustedCrit)}
  {:else}
    -
  {/if}
{/snippet}

{#snippet critDmgPct(state: SkillState)}
  {#if state.skill.special || state.skill.isHyperAwakening || hyperAwakeningIds.has(state.skill.id)}
    -
  {:else}
    {@render percentValue(state.critDmgPercentage)}
  {/if}
{/snippet}

{#snippet faPct(state: SkillState)}
  {#if state.skill.special || state.skill.isHyperAwakening || hyperAwakeningIds.has(state.skill.id)}
    -
  {:else}
    {@render percentValue(state.faPercentage)}
  {/if}
{/snippet}

{#snippet fadPct(state: SkillState)}
  {#if state.skill.special || state.skill.isHyperAwakening || hyperAwakeningIds.has(state.skill.id)}
    -
  {:else}
    {@render percentValue(state.fadPercentage)}
  {/if}
{/snippet}

{#snippet fadTooltip(state: SkillState)}
  <span>
    Raw Front Attack
    {@render percentValue(state.faPercentage)}
  </span>
{/snippet}

{#snippet baPct(state: SkillState)}
  {#if state.skill.special || state.skill.isHyperAwakening || hyperAwakeningIds.has(state.skill.id)}
    -
  {:else}
    {@render percentValue(state.baPercentage)}
  {/if}
{/snippet}

{#snippet badPct(state: SkillState)}
  {#if state.skill.special || state.skill.isHyperAwakening || hyperAwakeningIds.has(state.skill.id)}
    -
  {:else}
    {@render percentValue(state.badPercentage)}
  {/if}
{/snippet}

{#snippet badTooltip(state: SkillState)}
  <span>
    Raw Back Attack
    {@render percentValue(state.baPercentage)}
  </span>
{/snippet}

{#snippet buffPct(state: SkillState)}
  {#if state.skill.special || state.skill.isHyperAwakening || hyperAwakeningIds.has(state.skill.id)}
    -
  {:else if state.skill.totalDamage > 0}
    {@render percentValue(customRound((state.skill.buffedBySupport / state.skill.totalDamage) * 100))}
  {:else}
    {@render percentValue(0)}
  {/if}
{/snippet}

{#snippet brandPct(state: SkillState)}
  {#if state.skill.special || state.skill.isHyperAwakening || hyperAwakeningIds.has(state.skill.id)}
    -
  {:else if state.skill.totalDamage > 0}
    {@render percentValue(customRound((state.skill.debuffedBySupport / state.skill.totalDamage) * 100))}
  {:else}
    {@render percentValue(0)}
  {/if}
{/snippet}

{#snippet idenPct(state: SkillState)}
  {#if state.skill.special || state.skill.isHyperAwakening || hyperAwakeningIds.has(state.skill.id)}
    -
  {:else if state.skill.totalDamage > 0}
    {@render percentValue(customRound((state.skill.buffedByIdentity / state.skill.totalDamage) * 100))}
  {:else}
    {@render percentValue(0)}
  {/if}
{/snippet}

{#snippet tSkillPct(state: SkillState)}
  {#if state.skill.special}
    -
  {:else if state.skill.totalDamage > 0}
    {@render percentValue(customRound(((state.skill.buffedByHat ?? 0) / state.skill.totalDamage) * 100))}
  {:else}
    {@render percentValue(0)}
  {/if}
{/snippet}

{#snippet avgPerHit(state: SkillState)}
  {const averagePerHit = $derived(state.skill.hits > 0 ? state.skill.totalDamage / state.skill.hits : 0)}
  {@render damageValue(abbreviateNumberSplit(averagePerHit))}
{/snippet}

{#snippet avgPerHitTooltip(state: SkillState)}
  {const averagePerHit = $derived(state.skill.hits > 0 ? state.skill.totalDamage / state.skill.hits : 0)}
  {Math.round(averagePerHit).toLocaleString()}
{/snippet}

{#snippet avgPerCast(state: SkillState)}
  {@render damageValue(abbreviateNumberSplit(state.averagePerCast))}
{/snippet}

{#snippet avgPerCastTooltip(state: SkillState)}
  {Math.round(state.averagePerCast).toLocaleString()}
{/snippet}

{#snippet maxHit(state: SkillState)}
  {@render damageValue(abbreviateNumberSplit(state.skill.maxDamage))}
{/snippet}

{#snippet maxHitTooltip(state: SkillState)}
  {state.skill.maxDamage.toLocaleString()}
{/snippet}

{#snippet maxCast(state: SkillState)}
  {#if state.skill.maxDamageCast > 0}
    {@render damageValue(abbreviateNumberSplit(state.skill.maxDamageCast))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet maxCastTooltip(state: SkillState)}
  {state.skill.maxDamageCast.toLocaleString()}
{/snippet}

{#snippet casts(state: SkillState)}
  {state.skill.casts}
{/snippet}

{#snippet skillInterrupts(state: SkillState)}
  {#if state.skillInterrupts.total > 0}
    {state.skillInterrupts.total}
  {:else}
    -
  {/if}
{/snippet}

{#snippet skillInterruptsTooltip(state: SkillState)}
  {#if state.skillInterrupts.total === 0}
    N/A
  {:else}
    {const { paralysis, push, crowdControl, grab, other } = $derived(state.skillInterrupts)}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Paralysis: {paralysis}</span>
      <span>Push: {push}</span>
      <span>Crowd control: {crowdControl}</span>
      <span>Grab: {grab}</span>
      <span>Other: {other}</span>
    </div>
  {/if}
{/snippet}

{#snippet castsPerMinute(state: SkillState)}
  {customRound(state.skill.casts / (state.entity.encounter.duration / 1000 / 60))}
{/snippet}

{#snippet hits(state: SkillState)}
  {state.skill.hits}
{/snippet}

{#snippet hitsPerMinute(state: SkillState)}
  {#if state.skill.hits > 0}
    {customRound(state.skill.hits / (state.entity.encounter.duration / 1000 / 60))}
  {:else}
    0
  {/if}
{/snippet}

{#snippet cooldownEfficiency(state: SkillState)}
  {#if state.cooldownRatio}
    {@render percentValue(state.cooldownRatio)}
  {:else}
    -
  {/if}
{/snippet}

{#snippet cooldownEfficiencyTooltip(state: SkillState)}
  {#if state.cooldownRatio}
    <span>{state.skill.name} was on cooldown for {state.cooldownRatio}% of the fight</span>
  {:else}
    <span>N/A</span>
  {/if}
{/snippet}

{#snippet stagger(state: SkillState)}
  {#if state.skill.stagger > 0}
    {@render damageValue(abbreviateNumberSplit(state.skill.stagger))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet staggerTooltip(state: SkillState)}
  {state.skill.stagger ? state.skill.stagger.toLocaleString() : "N/A"}
{/snippet}

{#snippet unbuffedDamage(state: SkillState)}
  {#if state.skill.special || !Object.keys(state.skill.rdpsReceived).length}
    -
  {:else}
    {@render damageValue(state.skillUnbuffedDamageString)}
  {/if}
{/snippet}

{#snippet unbuffedDamageTooltip(state: SkillState)}
  {#if state.skill.special}
    N/A
  {:else}
    {const unbuffed = $derived(state.skillUnbuffedDamage)}
    {const buffed = $derived(state.skill.totalDamage - unbuffed)}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span class="text-gray-300">Base: {abbreviateNumber(unbuffed, 2)}</span>
      <span class="text-gray-300">Buffed: {abbreviateNumber(buffed, 2)}</span>
    </div>
  {/if}
{/snippet}

{#snippet unbuffedDps(state: SkillState)}
  {#if state.skill.special || !Object.keys(state.skill.rdpsReceived).length}
    -
  {:else}
    {@render damageValue(state.skillUnbuffedDpsString)}
  {/if}
{/snippet}

{#snippet unbuffedDpsTooltip(state: SkillState)}
  {#if state.skill.special}
    N/A
  {:else}
    {const unbuffed = $derived(state.skillUnbuffedDps)}
    {const buffed = $derived(state.skillDps - unbuffed)}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span class="text-gray-300">Base: {abbreviateNumber(unbuffed, 2)}</span>
      <span class="text-gray-300">Buffed: {abbreviateNumber(buffed, 2)}</span>
      {#if state.skill.dps > 0}
        <span class="text-gray-300">Contribution: {((buffed / state.skill.dps) * 100).toFixed(1)}%</span>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet buffedDamage(state: SkillState)}
  {#if state.skillBuffedDamage > 0}
    {@render damageValue(abbreviateNumberSplit(state.skillBuffedDamage))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet buffedDamageTooltip(state: SkillState)}
  {#if state.skillBuffedDamage > 0}
    {state.skillBuffedDamage.toLocaleString()}
  {:else}
    N/A
  {/if}
{/snippet}

{#snippet buffedDps(state: SkillState)}
  {#if state.skillBuffedDamage > 0}
    {@render damageValue(abbreviateNumberSplit(state.skillBuffedDps))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet buffedDpsTooltip(state: SkillState)}
  {#if state.skillBuffedDamage > 0}
    {state.skillBuffedDps.toLocaleString()}
  {:else}
    N/A
  {/if}
{/snippet}

{#snippet buffedPct(state: SkillState)}
  {#if state.skillBuffedDamage > 0}
    {@render percentValue(customRound((state.skillBuffedDamage / state.entity.totalDamageBuffed) * 100))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet drDamage(state: SkillState)}
  {#if state.skillDamageReduced > 0}
    {@render damageValue(abbreviateNumberSplit(state.skillDamageReduced))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet drDamageTooltip(state: SkillState)}
  {#if state.skillDamageReduced > 0}
    {state.skillDamageReduced.toLocaleString()}
  {:else}
    N/A
  {/if}
{/snippet}

{#snippet ndmg(state: SkillState)}
  {@render damageValue(state.skillNdmgString)}
{/snippet}

{#snippet ndmgTooltip(state: SkillState)}
  {const received = $derived(state.skill.rdpsDamageReceived ?? 0)}
  <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
    <span class="text-gray-300">Neutral: {state.skillNdmg.toLocaleString()}</span>
    <span class="text-gray-300">rDPS received: {received.toLocaleString()}</span>
  </div>
{/snippet}

{#snippet ndps(state: SkillState)}
  {@render damageValue(state.skillNdpsString)}
{/snippet}

{#snippet ndpsTooltip(state: SkillState)}
  {state.skillNdps.toLocaleString()}
{/snippet}
