export const minCompactColumns = 5;
export const maxCompactColumns = 7;

type Column = {
  label: string;
  tip: string;
  format: "dps" | "amount" | "percent" | "position" | "share" | "count" | "classic";
  longAmount?: true;
};

export function compactColumns(byDamage: boolean) {
  // New stats use this order from the Classic damage table.
  return {
    deathTime: { label: "Dead", tip: "Time dead", format: "classic" },
    deaths: { label: "Deaths", tip: "Death count", format: "classic" },
    grab: { label: "GRAB", tip: "Times grabbed", format: "classic" },
    incapacitatedTime: { label: "INCAP", tip: "Time incapacitated", format: "classic" },
    damage: { label: "DMG", tip: "Damage dealt", format: "amount" },
    share: { label: "D%", tip: "Share of raid damage", format: "share" },
    unbuffedDamage: { label: "uDMG", tip: "Damage without support buffs", format: "classic", longAmount: true },
    ndmg: { label: "nDMG", tip: "Neutral damage", format: "classic", longAmount: true },
    rdmg: { label: "rDMG", tip: "Raid damage", format: "classic", longAmount: true },
    dps: { label: "DPS", tip: "Damage per second", format: "dps" },
    ndps: { label: "nDPS", tip: "Neutral damage per second", format: "dps" },
    rdps: { label: "rDPS", tip: "Raid damage per second", format: "dps" },
    unbuffedDps: { label: "uDPS", tip: "DPS without support buffs", format: "classic" },
    supportContrib: { label: "Con%", tip: "Support buff contribution", format: "classic" },
    rdpsContrib: { label: "rCon%", tip: "Party buff and synergy contribution", format: "classic" },
    crit: { label: "CRIT", tip: "Critical hit rate", format: "percent" },
    critDmg: { label: "CDMG", tip: "Damage from critical hits", format: "classic" },
    multiCritRate: { label: "MC%", tip: "Multicrit rate", format: "classic" },
    multiCritDmg: { label: "MCDMG", tip: "Damage from multicrits", format: "classic" },
    effectiveCritRate: { label: "eCRIT", tip: "Effective critical hit rate", format: "classic" },
    fa: {
      label: byDamage ? "F.AD%" : "F.A",
      tip: byDamage ? "Front attack damage %" : "Front attack %",
      format: "position"
    },
    ba: {
      label: byDamage ? "B.AD%" : "B.A",
      tip: byDamage ? "Back attack damage %" : "Back attack %",
      format: "position"
    },
    percentBuffBySup: { label: "Buff%", tip: "Damage with attack power buff", format: "classic" },
    percentBrand: { label: "B%", tip: "Damage with brand", format: "classic" },
    percentIdentityBySup: { label: "Iden%", tip: "Damage with identity buff", format: "classic" },
    percentHatBySup: { label: "T%", tip: "Damage with T skill buff", format: "classic" },
    stagger: { label: "STAG", tip: "Total stagger damage", format: "amount" },
    interrupts: { label: "INT", tip: "Skills interrupted", format: "count" },
    counters: { label: "CTR", tip: "Counters", format: "count" }
  } satisfies Record<string, Column>;
}

export type CompactColumn = keyof ReturnType<typeof compactColumns>;

export type SharedColumnId = {
  [K in CompactColumn]: ReturnType<typeof compactColumns>[K]["format"] extends "classic" ? K : never;
}[CompactColumn];
