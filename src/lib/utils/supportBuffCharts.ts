/* eslint-disable @typescript-eslint/no-explicit-any */
import { format } from "echarts/core";

import type { EncounterState } from "#lib/encounter.svelte.ts";
import type { StatusEffect } from "#lib/types.ts";
import { abbreviateNumber, customRound, getSkillIcon, timestampToMinutesAndSeconds } from "#lib/utils.ts";

import { chartTooltipTheme, defaultOptions } from "../charts";
import {
  addBardBubbles,
  groupedSynergiesAdd,
  hyperAwakeningIds,
  isPartySynergy,
  isSupportBuff,
  makeSupportBuffKey,
  supportSkills
} from "./buffs";
import { getBossHpTooltip, getTimelineHeader } from "./dpsCharts";

const partyColors = ["#54AD56", "#C3B1E1", "#A7C7E7", "#FDFD96"];
const bardSerenadeOfAmplification = "Serenade of Amplification";
const artistBlessingOfTheSun = "Blessing of the Sun";

interface SupportBuff {
  id: number;
  hyperOnly: boolean;
  bonus?: number;
  icon: string;
  sourceIcon?: string;
  percentages: number[];
}

interface SupportCategory {
  buffs: SupportBuff[];
  percentages: number[];
}

function cumulativePercentages(values: number[], damage: number[]) {
  let total = 0;
  let buffed = 0;
  for (let i = 0; i < values.length; i++) {
    total += damage[i];
    buffed += values[i];
    values[i] = total ? (buffed / total) * 100 : 0;
  }
}

function addStatusEffect(map: Map<string, Map<number, StatusEffect>>, effect: [string, StatusEffect]) {
  const [id, statusEffect] = effect;
  if (
    !isPartySynergy(statusEffect) ||
    !isSupportBuff(statusEffect) ||
    statusEffect.source.name === bardSerenadeOfAmplification
  ) {
    return;
  }
  const key = makeSupportBuffKey(statusEffect);
  if (statusEffect.source.name === artistBlessingOfTheSun) {
    return;
  }
  const idNumber = Number(id);
  groupedSynergiesAdd(map, key, idNumber, statusEffect, undefined, true);
}

export function getSupportSynergiesOverTime(
  state: EncounterState,
  fightStartMs: number,
  fightEndMs: number,
  intervalMs: number
) {
  const groupedSupportSynergies = new Map<string, Map<number, StatusEffect>>();
  Object.entries(state.encounter!.encounterDamageStats.buffs).forEach((effect) =>
    addStatusEffect(groupedSupportSynergies, effect)
  );
  Object.entries(state.encounter!.encounterDamageStats.debuffs).forEach((effect) =>
    addStatusEffect(groupedSupportSynergies, effect)
  );

  const sampleCount = Math.max(0, Math.floor((fightEndMs - fightStartMs) / intervalMs) + 1);
  const times = Array.from({ length: sampleCount }, (_, i) => timestampToMinutesAndSeconds(i * intervalMs));
  const parties = state.parties.map((party) => {
    const categories = new Map<string, SupportCategory>();
    for (const [key, effects] of groupedSupportSynergies) {
      const category = ["_0_", "_1_", "_2_", "_3_"].find((type) => key.includes(type));
      if (!category) continue;
      for (const [id, effect] of effects) {
        if (!party.some(({ damageStats }) => damageStats.buffedBy[id] || damageStats.debuffedBy[id])) continue;
        const buff: SupportBuff = {
          id,
          hyperOnly: supportSkills.hyperHat.includes(id),
          icon: effect.source.icon,
          sourceIcon: effect.source.skill?.icon,
          percentages: new Array(sampleCount).fill(0)
        };
        addBardBubbles(key, buff, effect);
        if (!categories.has(category)) {
          categories.set(category, { buffs: [], percentages: new Array(sampleCount).fill(0) });
        }
        categories.get(category)!.buffs.push(buff);
      }
    }
    if (!categories.size) return categories;

    const normalDamage = new Array<number>(sampleCount).fill(0);
    const allDamage = new Array<number>(sampleCount).fill(0);
    for (const player of party) {
      for (const skill of Object.values(player.skills)) {
        if (skill.special) continue;
        const isHyper = skill.isHyperAwakening || hyperAwakeningIds.has(skill.id);
        for (const cast of skill.skillCastLog ?? []) {
          for (const hit of cast.hits) {
            // A sample includes hits up to and including its timestamp.
            const index = Math.max(0, Math.ceil(hit.timestamp / intervalMs));
            if (index >= sampleCount) continue;
            allDamage[index] += hit.damage;
            if (!isHyper) normalDamage[index] += hit.damage;
            for (const [category, group] of categories) {
              if (isHyper && category !== "_3_") continue;
              let applied = false;
              for (const buff of group.buffs) {
                // Older logs used the regular H.A. buff for hyper awakenings too.
                if (!isHyper && buff.hyperOnly) continue;
                if (hit.buffedBy.includes(buff.id) || hit.debuffedBy.includes(buff.id)) {
                  buff.percentages[index] += hit.damage;
                  applied = true;
                }
              }
              if (applied) group.percentages[index] += hit.damage;
            }
          }
        }
      }
    }

    for (const [category, group] of categories) {
      const damage = category === "_3_" ? allDamage : normalDamage;
      cumulativePercentages(group.percentages, damage);
      for (const buff of group.buffs) cumulativePercentages(buff.percentages, damage);
    }
    return categories;
  });
  return { times, parties };
}

export function getSupportSynergiesOverTimeChart(
  { times, parties }: ReturnType<typeof getSupportSynergiesOverTime>,
  category: string,
  chartBosses: any[]
) {
  const partyBuffs = parties.map((categories) => categories.get(category));
  const buffSeries = partyBuffs.map((group, partyId) => ({
    name: `Party ${partyId + 1}`,
    color: partyColors[partyId],
    type: "line",
    data: times.map((time, i) => [time, group?.percentages[i] ?? 0]),
    showSymbol: false,
    smooth: 0.1,
    yAxisIndex: 1
  }));
  const series = [...buffSeries, ...chartBosses];

  return {
    ...defaultOptions,
    legend: {
      data: series.map((item) => item.name),
      textStyle: {
        color: "white"
      },
      type: "scroll",
      width: "90%",
      pageIconInactiveColor: "#313131",
      pageIconColor: "#aaa",
      pageTextStyle: {
        color: "#aaa"
      },
      selector: true
    },
    tooltip: {
      ...chartTooltipTheme,
      trigger: "axis",
      formatter: function (params: any[]) {
        const time = params[0].name;
        const bossTooltips = new Array<string>();
        const buffToolTips: string[] = [];
        params.forEach((param) => {
          const partyLabel: string = param.seriesName;
          if (param.seriesIndex < partyBuffs.length) {
            const buffs = partyBuffs[param.seriesIndex]?.buffs ?? [];
            let buffBreakdown = "";
            for (const buff of buffs) {
              const buffedDamage = customRound(buff.percentages[param.dataIndex]);
              if (buffedDamage === "0") continue;
              const icon = getSkillIcon(buff.sourceIcon || buff.icon);
              const bonus = buff.sourceIcon && buff.bonus ? `[${buff.bonus}%] ` : "";
              buffBreakdown += `<div class="flex min-w-[4.5rem] items-center gap-1 font-mono text-xs text-zinc-300">
                <img src="${format.encodeHTML(icon)}" alt="" class="size-5 rounded-sm"/>
                <span>${bonus}${buffedDamage}%</span>
              </div>`;
            }
            buffToolTips.push(`<div class="mt-1.5 flex items-center gap-3 border-t border-zinc-700 pt-1.5">
              <span class="font-semibold">${param.marker}${format.encodeHTML(partyLabel)}</span>
              <div class="flex gap-1">${buffBreakdown}</div>
              <span class="ml-auto font-mono font-semibold">${customRound(param.value[1])}%</span>
            </div>`);
          } else {
            bossTooltips.push(getBossHpTooltip(param));
          }
        });
        return getTimelineHeader(time, bossTooltips) + buffToolTips.join("");
      }
    },
    xAxis: {
      type: "category",
      splitLine: {
        show: false
      },
      data: times,
      boundaryGap: false,
      axisLabel: {
        color: "white"
      }
    },
    yAxis: [
      {
        type: "value",
        splitLine: {
          show: true,
          lineStyle: {
            color: "#333"
          }
        },
        axisLabel: {
          color: "white",
          formatter: function (value: number) {
            return abbreviateNumber(value);
          }
        }
      },
      {
        type: "value",
        splitLine: {
          show: false
        },
        axisLabel: {
          color: "white",
          formatter: "{value}%"
        }
      }
    ],
    series
  };
}
