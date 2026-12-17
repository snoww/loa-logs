import type { Skill, SkillHit } from "#lib/types.ts";

import { hyperAwakeningIds } from "./buffs";

export const critTierNames = ["Normal", "Single", "Double", "Triple", "Quadruple", "Quintuple"];

function emptyTiers() {
  return critTierNames.map((name) => ({ name, hits: 0, damage: 0 }));
}

function summarizeTiers(tiers: ReturnType<typeof emptyTiers>) {
  let hits = 0;
  let damage = 0;
  let crits = 0;
  for (const [tier, row] of tiers.entries()) {
    hits += row.hits;
    damage += row.damage;
    crits += row.hits * tier;
  }
  if (!hits) return;
  return {
    tiers,
    hits,
    damage,
    multiCritRate: (hits - tiers[0].hits - tiers[1].hits) / hits,
    multiCritDmg: damage > 0 ? (damage - tiers[0].damage - tiers[1].damage) / damage : 0,
    effectiveCritRate: crits / hits
  };
}

export function getCritStats(skills: Skill[]) {
  const tiers = emptyTiers();
  for (const skill of skills) {
    if (skill.special || skill.isHyperAwakening || hyperAwakeningIds.has(skill.id) || !skill.critTiers) continue;
    for (const [tier, [hits, damage]] of skill.critTiers.entries()) {
      tiers[tier].hits += hits;
      tiers[tier].damage += damage;
    }
  }
  return summarizeTiers(tiers);
}

export function getCastCritStats(hits: SkillHit[]) {
  const tiers = emptyTiers();
  for (const hit of hits) {
    const row = tiers[hit.criticalTier ?? Number(hit.crit)];
    row.hits++;
    row.damage += hit.damage;
  }
  return summarizeTiers(tiers);
}
