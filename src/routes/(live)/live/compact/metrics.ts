import { isSupportClassId, isSupportSpec } from "#lib/constants/support.ts";
import type { EncounterState } from "#lib/encounter.svelte.ts";
import { type EntityState, percent } from "#lib/entity.svelte.ts";
import { EntityType } from "#lib/types.ts";

// Weight by eligible damage. Hyper Awakening benefits from T but not AP, Brand or Identity.
function coverage(recipients: EntityState[]) {
  let eligible = 0;
  let ap = 0;
  let brand = 0;
  let identity = 0;
  let eligibleT = 0;
  let t = 0;
  for (const state of recipients) {
    const stats = state.entity.damageStats;
    if (state.damageDealtWithoutSpecialOrHa > 0) {
      eligible += state.damageDealtWithoutSpecialOrHa;
      ap += stats.buffedBySupport;
      brand += stats.debuffedBySupport;
      identity += stats.buffedByIdentity;
    }
    if (state.damageDealtWithoutSpecial > 0 && stats.buffedByHat != null) {
      eligibleT += state.damageDealtWithoutSpecial;
      t += stats.buffedByHat;
    }
  }
  return [percent(ap, eligible), percent(brand, eligible), percent(identity, eligible), percent(t, eligibleT)];
}

export function getMetrics(enc: EncounterState, states: EntityState[]) {
  const hasNdps = enc.anyRdpsContributions;
  const byDamage = enc.curSettings.positionalDmgPercent;
  // A stale roster can still list the same name in two parties.
  const parties = new Map<string, number | null>();
  enc.partyInfo?.forEach((names, index) => {
    for (const name of names) parties.set(name, parties.has(name) ? null : index + 1);
  });
  const rows = states.map((state) => {
    const entity = state.entity;
    const isPlayer = entity.entityType === EntityType.PLAYER;
    const isSupport = isPlayer && (entity.spec != null ? isSupportSpec(entity.spec) : isSupportClassId(entity.classId));
    const party = isPlayer ? (parties.get(entity.name) ?? null) : null;
    return { state, isPlayer, isSupport, party };
  });
  return rows
    .sort((a, b) => b.state.damageDealt - a.state.damageDealt)
    .map((row) => {
      const { state, isPlayer, isSupport, party } = row;
      let recipients = isPlayer && !isSupport ? [state] : [];
      if (isSupport && party !== null) {
        // Party-wide totals are attributable only when there is one support.
        const others = rows.filter((p) => p.party === party && p !== row);
        if (!others.some((p) => p.isSupport)) recipients = others.map((p) => p.state);
      }
      return {
        state,
        isPlayer,
        isSupport,
        dps: enc.duration > 0 ? state.dps : 0,
        damage: state.damageDealt,
        share: percent(state.damageDealt, enc.totalDamageDealt),
        buffs: coverage(recipients),
        crit: isPlayer ? state.critRate : null,
        fa: isPlayer ? (byDamage ? state.fadRate : state.faRate) || null : null,
        ba: isPlayer ? (byDamage ? state.badRate : state.baRate) || null : null,
        ndps: isPlayer && hasNdps ? state.ndps : null,
        rdps: isPlayer && hasNdps ? state.rdps : null,
        counters: isPlayer ? state.entity.skillStats.counters : null,
        interrupts: isPlayer ? state.skillInterrupts.total || null : null,
        stagger: state.entity.damageStats.stagger || null
      };
    });
}

export type Row = ReturnType<typeof getMetrics>[number];
