<script module lang="ts">
  import type { LogColumn } from "#lib/column.ts";
  import { type CompactColumn, compactColumns, type SharedColumnId } from "#lib/compactColumns.ts";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { EntityState } from "#lib/entity.svelte.js";
  import { EntityType } from "#lib/types.ts";
  import { abbreviateNumber, abbreviateNumberSplit, customRound } from "#lib/utils.ts";

  import { multiCritColumns } from "./CritColumns.svelte";
  import { badTooltip, damageValue, fadTooltip, percentValue } from "./Snippets.svelte";

  export { skillInterruptsTooltip, unbuffedDamageTooltip, unbuffedDpsTooltip };

  type CompactCell = Pick<LogColumn<EncounterState, EntityState>, "value" | "valueTooltip"> & {
    available?: (state: EntityState) => boolean;
  };

  function critCell(setting: (typeof multiCritColumns)[number]["setting"]): CompactCell {
    const { value } = multiCritColumns.find((column) => column.setting === setting)!;
    return { value, valueTooltip: null };
  }

  const hasUnbuffed = (state: EntityState) => state.hasUdpsContributions || state.anyUnbuffedDamage;
  const hasRdps = (state: EntityState) => state.encounter.anyRdpsContributions;
  const hasBuffDamage = (state: EntityState) => state.damageDealtWithoutSpecialOrHa > 0;

  // The compact meter keeps selected slots even when Classic's show() would hide the column.
  export const sharedColumns: Record<SharedColumnId, CompactCell> = {
    deathTime: { value: deadFor, valueTooltip: null, available: (state) => state.entity.isDead },
    deaths: { value: deaths, valueTooltip: null },
    grab: { value: grabs, valueTooltip: null },
    incapacitatedTime: {
      value: incap,
      valueTooltip: incapTooltip,
      available: (state) => state.encounter.anyPlayerIncapacitated
    },
    unbuffedDamage: { value: unbuffedDamage, valueTooltip: unbuffedDamageTooltip, available: hasUnbuffed },
    ndmg: { value: ndmg, valueTooltip: ndmgTooltip, available: hasRdps },
    rdmg: { value: rdmg, valueTooltip: rdmgTooltip, available: hasRdps },
    unbuffedDps: {
      value: unbuffedDps,
      valueTooltip: unbuffedDpsTooltip,
      available: (state) => state.encounter.duration > 0 && hasUnbuffed(state)
    },
    supportContrib: { value: supportContribPct, valueTooltip: supportContribTooltip, available: hasUnbuffed },
    rdpsContrib: {
      value: rdpsContribPct,
      valueTooltip: rdpsContribTooltip,
      available: (state) => hasRdps(state) && state.rdpsContribDamage > 0
    },
    critDmg: { value: critDmgPct, valueTooltip: null, available: hasBuffDamage },
    multiCritRate: critCell("multiCritRate"),
    multiCritDmg: critCell("multiCritDmg"),
    effectiveCritRate: critCell("effectiveCritRate"),
    percentBuffBySup: { value: buffPct, valueTooltip: null, available: hasBuffDamage },
    percentBrand: { value: brandPct, valueTooltip: null, available: hasBuffDamage },
    percentIdentityBySup: { value: identityPct, valueTooltip: null, available: hasBuffDamage },
    percentHatBySup: {
      value: hatPct,
      valueTooltip: null,
      available: (state) => state.damageDealtWithoutSpecial > 0 && state.entity.damageStats.buffedByHat != null
    }
  };

  export function isSharedColumn(metric: CompactColumn): metric is SharedColumnId {
    return Object.hasOwn(sharedColumns, metric);
  }

  const columns = compactColumns(true);

  function sharedColumn(id: SharedColumnId) {
    return { headerText: columns[id].label, ...sharedColumns[id] };
  }

  export const logColumns: LogColumn<EncounterState, EntityState>[] = [
    // Dead for
    {
      show(enc) {
        if (!enc.curSettings.deathTime) return false;
        return enc.anyDead;
      },
      ...sharedColumn("deathTime"),
      headerTooltip: "Dead for"
    },

    // Number of deaths
    {
      show(enc) {
        if (!enc.curSettings.deathTime) return false;
        return enc.multipleDeaths;
      },
      ...sharedColumn("deaths"),
      headerTooltip: "Death Count",
      width: "w-14"
    },

    // Number of grabs
    {
      show(enc) {
        if (!enc.curSettings.incapacitatedTime) return false;
        return enc.anyPlayerGrabbed;
      },
      ...sharedColumn("grab"),
      headerTooltip: "Number of times grabbed",
      width: "w-14"
    },

    // Incapacitation time
    {
      show(enc) {
        if (!enc.curSettings.incapacitatedTime) return false;
        return enc.anyPlayerIncapacitated;
      },
      ...sharedColumn("incapacitatedTime"),
      headerTooltip: "Time spent in the air, on the floor, paralyzed, grabbed, or affected by crowd control effects."
    },

    // Damage dealt
    {
      show(enc) {
        return enc.curSettings.damage;
      },
      headerText: "DMG",
      headerTooltip: "Damage Dealt",
      value: damage,
      valueTooltip: damageTooltip,
      width: "w-15"
    },

    // Damage percentage
    {
      show(enc) {
        if (!enc.curSettings.damagePercent) return false;
        return !enc.isSolo;
      },
      headerText: "D%",
      headerTooltip: "Damage %",
      value: damagePct,
      valueTooltip: null
    },

    // Unbuffed damage dealt
    {
      show(enc) {
        if (!enc.curSettings.unbuffedDamage) return false;
        return enc.anyUnbuffedDamage || enc.anyUdpsContributions;
      },
      ...sharedColumn("unbuffedDamage"),
      headerTooltip: "Unbuffed Damage Dealt (damage dealt excluding buffs or debuffs from the support)",
      width: "w-15"
    },

    // Neutral damage
    {
      show(enc) {
        if (!enc.curSettings.ndmg) return false;
        return enc.anyRdpsContributions;
      },
      ...sharedColumn("ndmg"),
      headerTooltip: "Neutral Damage (self damage with incoming buffs removed)",
      width: "w-15"
    },

    // Raid damage
    {
      show(enc) {
        if (!enc.curSettings.rdmg) return false;
        return enc.anyRdpsContributions;
      },
      ...sharedColumn("rdmg"),
      headerTooltip: "Raid Damage (self damage + damage given to others from synergies and buffs)",
      width: "w-15"
    },

    // Damage per second
    {
      show(enc) {
        return enc.curSettings.dps;
      },
      headerText: "DPS",
      headerTooltip: "Damage per second",
      value: dps,
      valueTooltip: dpsTooltip,
      width: "w-14"
    },

    // Net damage per second
    {
      show(enc) {
        if (!enc.curSettings.ndps) return false;
        return enc.anyRdpsContributions;
      },
      headerText: "nDPS",
      headerTooltip: "Neutral Damage per second (self damage with incoming buffs removed)",
      value: ndps,
      valueTooltip: ndpsTooltip,
      width: "w-14"
    },

    // Raid damage per second
    {
      show(enc) {
        if (!enc.curSettings.rdps) return false;
        return enc.anyRdpsContributions;
      },
      headerText: "rDPS",
      headerTooltip: "Raid Damage per second (self damage + damage given to others from synergies and buffs)",
      value: rdps,
      valueTooltip: rdpsTooltip,
      width: "w-14"
    },

    // Unbuffed damage per second
    {
      show(enc) {
        if (!enc.curSettings.unbuffedDps) return false;
        return enc.anyUnbuffedDamage || enc.anyUdpsContributions;
      },
      ...sharedColumn("unbuffedDps"),
      headerTooltip: "Unbuffed Damage per second (DPS excluding buffs or debuffs from the support)",
      width: "w-14"
    },

    // Support contribution percentage
    {
      show(enc) {
        if (!enc.curSettings.supportContrib) return false;
        return enc.anyUdpsContributions;
      },
      ...sharedColumn("supportContrib"),
      headerTooltip: "Support's % contribution to total party damage via buffs"
    },

    // rDPS contribution percentage
    {
      show(enc) {
        if (!enc.curSettings.rdpsContrib) return false;
        return enc.anyRdpsContributions;
      },
      ...sharedColumn("rdpsContrib"),
      headerTooltip: "Contribution % from all party members' buffs and synergies",
      width: "w-14"
    },

    // Crit rate
    {
      show(enc) {
        return enc.curSettings.critRate;
      },
      headerText: "CRIT",
      headerTooltip: "Crit %",
      value: critPct,
      valueTooltip: null
    },

    // Crit damage percentage
    {
      show(enc) {
        return enc.curSettings.critDmg;
      },
      ...sharedColumn("critDmg"),
      headerTooltip: "% Damage that Crit",
      width: "w-14"
    },

    ...multiCritColumns.map((column) => ({
      ...column,
      show: (enc: EncounterState) => enc.curSettings[column.setting] && enc.hasCritTiers,
      valueTooltip: null,
      width: "w-14"
    })),

    // Front attack percentage
    {
      show(enc) {
        if (!enc.curSettings.frontAtk) return false;
        return !enc.curSettings.positionalDmgPercent && enc.anyFrontAtk;
      },
      headerText: "F.A",
      headerTooltip: "Front Attack %",
      value: faPct,
      valueTooltip: null
    },

    // Front attack damage percentage
    {
      show(enc) {
        if (!enc.curSettings.frontAtk) return false;
        return enc.curSettings.positionalDmgPercent && enc.anyFrontAtk;
      },
      headerText: "F.AD%",
      headerTooltip: "Front Attack Damage %",
      value: fadPct,
      valueTooltip: fadTooltip,
      width: "w-14"
    },

    // Back attack percentage
    {
      show(enc) {
        if (!enc.curSettings.backAtk) return false;
        return !enc.curSettings.positionalDmgPercent && enc.anyBackAtk;
      },
      headerText: "B.A",
      headerTooltip: "Back Attack %",
      value: baPct,
      valueTooltip: null
    },

    // Back attack damage percentage
    {
      show(enc) {
        if (!enc.curSettings.backAtk) return false;
        return enc.curSettings.positionalDmgPercent && enc.anyBackAtk;
      },
      headerText: "B.AD%",
      headerTooltip: "Back Attack Damage %",
      value: badPct,
      valueTooltip: badTooltip,
      width: "w-14"
    },

    // Support buff percentage
    {
      show(enc) {
        if (!enc.curSettings.percentBuffBySup) return false;
        return enc.anySupportBuff;
      },
      ...sharedColumn("percentBuffBySup"),
      headerTooltip: "% Damage buffed by Support Atk. Power buff"
    },

    // Brand percentage
    {
      show(enc) {
        if (!enc.curSettings.percentBrand) return false;
        return enc.anySupportBrand;
      },
      ...sharedColumn("percentBrand"),
      headerTooltip: "% Damage buffed by Brand"
    },

    // Identity percentage
    {
      show(enc) {
        if (!enc.curSettings.percentIdentityBySup) return false;
        return enc.anySupportIdentity;
      },
      ...sharedColumn("percentIdentityBySup"),
      headerTooltip: "% Damage buffed by Support Identity"
    },

    // Hat percentage
    {
      show(enc) {
        if (!enc.curSettings.percentHatBySup) return false;
        return enc.anySupportHat;
      },
      ...sharedColumn("percentHatBySup"),
      headerTooltip: "% Damage buffed by Support Hyper Awakening Skill (T Skill)"
    },

    // Stagger
    {
      show(enc) {
        return enc.curSettings.stagger && enc.anyStagger;
      },
      headerText: "STAG",
      headerTooltip: "Total Stagger Damage",
      value: stagger,
      valueTooltip: staggerTooltip
    },

    // Skill Interrupts
    {
      show(enc) {
        return enc.curSettings.skillInterrupts && enc.anySkillInterrupts;
      },
      headerText: "INT",
      headerTooltip: "Skills interrupted by paralysis, push, crowd control, grab, or other effects",
      value: skillInterrupts,
      valueTooltip: skillInterruptsTooltip,
      width: "w-10"
    },

    // Counters
    {
      show(enc) {
        return enc.curSettings.counters && enc.anyCounters;
      },
      headerText: "CTR",
      headerTooltip: "Counters",
      value: counters,
      valueTooltip: null,
      width: "w-10"
    }
  ];
</script>

{#snippet deadFor(state: EntityState)}
  {#if state.entity.isDead}
    {state.deadFor}
  {/if}
{/snippet}

{#snippet deaths(state: EntityState)}
  {#if state.entity.damageStats.deaths > 0}
    {state.entity.damageStats.deaths}
  {:else}
    -
  {/if}
{/snippet}

{#snippet grabs(state: EntityState)}
  {#if state.grabCount > 0}
    {state.grabCount}
  {:else}
    -
  {/if}
{/snippet}

{#snippet incap(state: EntityState)}
  {#if state.entity.entityType === EntityType.ESTHER}
    -
  {:else}
    {(state.incapacitatedTimeMs.total / 1000).toFixed(1)}s
  {/if}
{/snippet}

{#snippet incapTooltip(state: EntityState)}
  {#if state.entity.entityType === EntityType.ESTHER}
    N/A
  {:else}
    {const { knockDown, paralysis, cc, grab } = $derived(state.incapacitatedTimeMs)}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Knockdowns: {(knockDown / 1000).toFixed(1)}s</span>
      <span>Paralysis: {(paralysis / 1000).toFixed(1)}s</span>
      <span>Crowd control: {(cc / 1000).toFixed(1)}s</span>
      <span>Grabbed: {(grab / 1000).toFixed(1)}s</span>
    </div>
  {/if}
{/snippet}

{#snippet damage(state: EntityState)}
  {@render damageValue(state.damageDealtString)}
{/snippet}

{#snippet damageTooltip(state: EntityState)}
  {state.damageDealt.toLocaleString()}
{/snippet}

{#snippet ndmg(state: EntityState)}
  {@render damageValue(state.ndmgString)}
{/snippet}

{#snippet ndmgTooltip(state: EntityState)}
  {state.baseDamage.toLocaleString()}
{/snippet}

{#snippet rdmg(state: EntityState)}
  {@render damageValue(state.rdmgString)}
{/snippet}

{#snippet rdmgTooltip(state: EntityState)}
  {state.rdamage.toLocaleString()}
{/snippet}

{#snippet dps(state: EntityState)}
  {@render damageValue(state.dpsString)}
{/snippet}

{#snippet dpsTooltip(state: EntityState)}
  {state.dps.toLocaleString()}
{/snippet}

{#snippet ndps(state: EntityState)}
  {@render damageValue(state.ndpsString)}
{/snippet}

{#snippet ndpsTooltip(state: EntityState)}
  <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
    <span>nDPS: {state.ndps.toLocaleString()}</span>
    <span>Self DMG: {abbreviateNumber(state.baseDamage, 2)}</span>
  </div>
{/snippet}

{#snippet rdps(state: EntityState)}
  {@render damageValue(state.rdpsString)}
{/snippet}

{#snippet rdpsTooltip(state: EntityState)}
  <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
    <span>rDPS: {state.rdps.toLocaleString()}</span>
    <span>Self DMG: {abbreviateNumber(state.baseDamage, 2)}</span>
    <span>Outgoing: {abbreviateNumber(state.entity.damageStats.rdpsDamageGiven, 2)}</span>
  </div>
{/snippet}

{#snippet damagePct(state: EntityState)}
  {@render percentValue(state.damagePercentage)}
{/snippet}

{#snippet critPct(state: EntityState)}
  {@render percentValue(state.critPercentage)}
{/snippet}

{#snippet critDmgPct(state: EntityState)}
  {@render percentValue(state.critDmgPercentage)}
{/snippet}

{#snippet faPct(state: EntityState)}
  {@render percentValue(state.faPercentage)}
{/snippet}

{#snippet fadPct(state: EntityState)}
  {@render percentValue(state.fadPercentage)}
{/snippet}

{#snippet baPct(state: EntityState)}
  {@render percentValue(state.baPercentage)}
{/snippet}

{#snippet badPct(state: EntityState)}
  {@render percentValue(state.badPercentage)}
{/snippet}

{#snippet buffPct(state: EntityState)}
  {@render percentValue(
    customRound((state.entity.damageStats.buffedBySupport / state.damageDealtWithoutSpecialOrHa) * 100)
  )}
{/snippet}

{#snippet brandPct(state: EntityState)}
  {@render percentValue(
    customRound((state.entity.damageStats.debuffedBySupport / state.damageDealtWithoutSpecialOrHa) * 100)
  )}
{/snippet}

{#snippet identityPct(state: EntityState)}
  {@render percentValue(
    customRound((state.entity.damageStats.buffedByIdentity / state.damageDealtWithoutSpecialOrHa) * 100)
  )}
{/snippet}

{#snippet hatPct(state: EntityState)}
  {@render percentValue(
    customRound(((state.entity.damageStats.buffedByHat ?? 0) / state.damageDealtWithoutSpecial) * 100)
  )}
{/snippet}

{#snippet counters(state: EntityState)}
  {#if state.entity.entityType === EntityType.ESTHER}
    -
  {:else}
    {state.entity.skillStats.counters}
  {/if}
{/snippet}

{#snippet skillInterrupts(state: EntityState)}
  {#if state.entity.entityType === EntityType.ESTHER || state.skillInterrupts.total === 0}
    -
  {:else}
    {state.skillInterrupts.total}
  {/if}
{/snippet}

{#snippet skillInterruptsTooltip(state: EntityState)}
  {#if state.entity.entityType === EntityType.ESTHER || state.skillInterrupts.total === 0}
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

{#snippet stagger(state: EntityState)}
  {#if state.entity.damageStats.stagger > 0}
    {@render damageValue(abbreviateNumberSplit(state.entity.damageStats.stagger))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet staggerTooltip(state: EntityState)}
  {state.entity.damageStats.stagger ? state.entity.damageStats.stagger.toLocaleString() : "N/A"}
{/snippet}

{#snippet unbuffedDamage(state: EntityState)}
  {#if state.hasUdpsContributions}
    {@render damageValue(state.totalDamageBuffedString)}
  {:else if !state.anyUnbuffedDamage}
    -
  {:else}
    {@render damageValue(abbreviateNumberSplit(state.entity.damageStats.unbuffedDamage))}
  {/if}
{/snippet}

{#snippet unbuffedDamageTooltip(state: EntityState)}
  {#if state.hasUdpsContributions}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Total Damage Buffed: {abbreviateNumber(state.totalDamageBuffed, 2)}</span>
    </div>
  {:else if !state.anyUnbuffedDamage}
    N/A
  {:else}
    {const unbuffed = $derived(state.entity.damageStats.unbuffedDamage)}
    {const buffed = $derived(state.damageDealt - unbuffed)}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Base: {abbreviateNumber(unbuffed, 2)}</span>
      <span>Buffed: {abbreviateNumber(buffed, 2)}</span>
    </div>
  {/if}
{/snippet}

{#snippet unbuffedDps(state: EntityState)}
  {#if state.hasUdpsContributions}
    {@render damageValue(state.totalDpsBuffedString)}
  {:else if !state.anyUnbuffedDamage}
    -
  {:else}
    {@render damageValue(abbreviateNumberSplit(state.unbuffedDps))}
  {/if}
{/snippet}

{#snippet unbuffedDpsTooltip(state: EntityState)}
  {#if state.hasUdpsContributions}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Buff DPS: {abbreviateNumber(state.totalDpsBuffed, 2)}</span>
    </div>
  {:else if !state.anyUnbuffedDamage}
    N/A
  {:else}
    {const unbuffed = $derived(state.unbuffedDps)}
    {const buffed = $derived(state.dps - unbuffed)}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      <span>Base: {abbreviateNumber(unbuffed, 2)}</span>
      <span>Buffed: {abbreviateNumber(buffed, 2)}</span>
      {#if state.dps > 0}
        <span>Contribution: {((buffed / state.dps) * 100).toFixed(1)}%</span>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet supportContribPct(state: EntityState)}
  {#if state.hasUdpsContributions}
    {@render percentValue(customRound(state.supportContribPercent))}
  {:else if state.anyUnbuffedDamage}
    {const buffed = $derived(state.damageDealt - state.entity.damageStats.unbuffedDamage)}
    {@render percentValue(customRound((buffed / state.damageDealt) * 100))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet supportContribTooltip(state: EntityState)}
  {#if state.hasUdpsContributions}
    The support contributed {customRound(state.supportContribPercent)}% damage to the party with primary buffs
  {:else if state.anyUnbuffedDamage}
    {const buffed = $derived(state.damageDealt - state.entity.damageStats.unbuffedDamage)}
    The support contributed {customRound((buffed / state.damageDealt) * 100)}% of the damage from primary buffs
  {/if}
{/snippet}

{#snippet rdpsContribPct(state: EntityState)}
  {#if state.rdpsContribDamage > 0}
    {@render percentValue(customRound(state.rdpsContribPercent))}
  {:else}
    -
  {/if}
{/snippet}

{#snippet rdpsContribTooltip(state: EntityState)}
  {#if state.rdpsContribDamage > 0}
    <div class="-mx-px flex flex-col space-y-1 py-px text-xs font-normal">
      {#if state.isSupport}
        <div>The support contributed {customRound(state.rdpsContribPercent)}% damage to the party</div>
        <div>Given: {abbreviateNumber(state.entity.damageStats.rdpsDamageGiven, 2)}</div>
      {:else}
        {#if state.damageDealt > 0}
          {const dpsContrib = $derived(
            state.entity.damageStats.rdpsDamageReceived -
              state.entity.damageStats.rdpsDamageReceivedSupport -
              (state.entity.damageStats.rdpsDamageReceivedNpc ?? 0) -
              state.darkGrenadeDamageReceived -
              state.atropineDamageReceived
          )}
          {#if state.entity.damageStats.rdpsDamageReceivedSupport > 0}
            <div>
              Support Contribution:
              {customRound((state.entity.damageStats.rdpsDamageReceivedSupport / state.damageDealt) * 100)}%
            </div>
          {/if}
          {#if dpsContrib > 0}
            <div>DPS Contribution: {customRound((dpsContrib / state.damageDealt) * 100)}%</div>
          {/if}
          {#if state.darkGrenadeDamageReceived > 0}
            <div>Dark Contribution: {customRound((state.darkGrenadeDamageReceived / state.damageDealt) * 100)}%</div>
          {/if}
          {#if state.atropineDamageReceived > 0}
            <div>Atropine Contribution: {customRound((state.atropineDamageReceived / state.damageDealt) * 100)}%</div>
          {/if}
          {#if (state.entity.damageStats.rdpsDamageReceivedNpc ?? 0) > 0}
            <div>
              NPC Contribution:
              {customRound(((state.entity.damageStats.rdpsDamageReceivedNpc ?? 0) / state.damageDealt) * 100)}%
            </div>
          {/if}
        {/if}
        <div>Received: {abbreviateNumber(state.entity.damageStats.rdpsDamageReceived, 2)}</div>
      {/if}
    </div>
  {:else}
    N/A
  {/if}
{/snippet}
