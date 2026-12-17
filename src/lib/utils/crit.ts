import type { Skill, SkillHit } from "#lib/types.ts";

import { hyperAwakeningIds } from "./buffs";

export const critTierNames = ["Normal", "Single", "Double", "Triple", "Quadruple", "Quintuple"];

export function getCritStats(skills: Skill[]) {
  const tiers = critTierNames.map((name) => ({ name, hits: 0, damage: 0 }));
  let hits = 0;
  let damage = 0;
  let crits = 0;
  for (const skill of skills) {
    if (skill.special || skill.isHyperAwakening || hyperAwakeningIds.has(skill.id)) continue;
    if (!skill.critTiers) continue;
    for (const [tier, [count, dealt]] of skill.critTiers.entries()) {
      tiers[tier].hits += count;
      tiers[tier].damage += dealt;
      hits += count;
      damage += dealt;
      crits += count * tier;
    }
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

export function castCritSummary(hits: SkillHit[]) {
  const counts = critTierNames.map(() => 0);
  for (const hit of hits) counts[hit.criticalTier ?? Number(hit.crit)]++;
  return counts
    .map((count, tier) => (count ? `${critTierNames[tier]} ×${count}` : ""))
    .filter(Boolean)
    .join(" · ");
}
