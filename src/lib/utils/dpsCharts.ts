import { format } from "echarts/core";
import Heap from "heap-js";

/* eslint-disable @typescript-eslint/no-explicit-any */
import { bossHpMap } from "#lib/constants/encounters.ts";
import { settings } from "#lib/stores.svelte.ts";
import {
  BossHpLog,
  EntityType,
  IncapacitationEventType,
  MiniSkill,
  OpenerSkill,
  type DamageStats,
  type DeathInfo,
  type Entity,
  type Skill
} from "#lib/types.ts";
import {
  abbreviateNumber,
  customRound,
  getSkillIcon,
  isNameValid,
  normalize,
  resampleData,
  timestampToMinutesAndSeconds,
  timeToSeconds
} from "#lib/utils.ts";

import { defaultOptions } from "../charts";

const colors = ["#cc338b", "#A020F0", "#FFA500", "#800000"];

export function getLegendNames(players: Entity[]) {
  if (!settings.app.general.showNames) {
    return players.map((player, i) => `${player.class} #${i + 1}`);
  }

  return players.map((player) => (isNameValid(player.name) ? player.name : player.class));
}

export function getAllDeathInfo(chartablePlayers: Entity[], legendNames: string[], fightStart: number) {
  const allDeathInfo: Record<string, DeathInfo[]> = {};
  chartablePlayers.forEach((player, i) => {
    if (player.isDead || player.damageStats.deathInfo) {
      allDeathInfo[legendNames[i]] = getRelativeDeathInfo(player, fightStart);
    }
  });
  return allDeathInfo;
}

export function getPlayerSeries(
  chartablePlayers: Entity[],
  legendNames: string[],
  fightStart: number,
  field: keyof DamageStats
) {
  return chartablePlayers
    .filter((e) => e.entityType === EntityType.PLAYER)
    .map((player: Entity, i: number) => {
      let markPoints = [];
      if (player.isDead || player.damageStats.deathInfo) {
        let deathInfo = getRelativeDeathInfo(player);
        for (const death of deathInfo) {
          const rounded = Math.ceil((death.deathTime - fightStart) / 1000 / 5) * 5;
          const index =
            field === "dpsRolling10sAvg" ? Math.ceil((death.deathTime - fightStart) / 1000) : Math.floor(rounded / 5);
          markPoints.push({
            name: "Death",
            value: "💀",
            coord: [index, player.damageStats[field][index]]
          });
        }
      }
      return {
        name: legendNames[i],
        color: settings.classColors[player.class] || "gray",
        type: "line",
        data: player.damageStats[field],
        showSymbol: false,
        smooth: 0.1,
        markPoint: {
          data: markPoints
        },
        yAxisIndex: 0
      };
    });
}

export function getAveragePlayerSeries(chartablePlayers: Entity[], legendNames: string[], fightStart: number) {
  return getPlayerSeries(chartablePlayers, legendNames, fightStart, "dpsAverage");
}

export function getRollingPlayerSeries(chartablePlayers: Entity[], legendNames: string[], fightStart: number) {
  return getPlayerSeries(chartablePlayers, legendNames, fightStart, "dpsRolling10sAvg");
}

export function getAverageDpsChart(
  chartablePlayers: Entity[],
  legendNames: string[],
  chartPlayers: any[],
  chartBosses: any[],
  deathInfo: Record<string, DeathInfo[]>,
  entities?: Record<string, Entity>
) {
  return {
    ...defaultOptions,
    legend: {
      top: 0,
      bottom: "auto",
      data: legendNames,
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
      trigger: "axis",
      formatter(params: any[]) {
        const time = params[0].name;
        let tooltipStr = `<div>${time}</div><div style="min-width: 10rem">`;
        const bossTooltips: string[] = [];
        const playerTooltips: { dps: number; html: string }[] = [];
        const length = Object.keys(chartablePlayers).length;
        const totalDps = { value: 0 };
        params.forEach((param) =>
          generateTooltip(param, bossTooltips, totalDps, playerTooltips, deathInfo, time, length, entities)
        );
        const totalDpsString = `<div style="display:flex; justify-content: space-between;font-weight: 600;"><div style="padding-right: 1rem">Total DPS</div><div>${abbreviateNumber(totalDps.value, 2)}</div></div>`;
        const playerTooltip = playerTooltips
          .sort((a, b) => b.dps - a.dps)
          .map((row) => row.html)
          .join("");
        tooltipStr += bossTooltips.join("") + totalDpsString + playerTooltip + "</div>";
        return tooltipStr;
      }
    },
    xAxis: {
      type: "category",
      splitLine: {
        show: false
      },
      data: Array.from({ length: chartablePlayers[0].damageStats.dpsAverage.length }, (_, i) =>
        secondsToMinutesAndSeconds(i * 5)
      ),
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
          formatter(value: number) {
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
    series: [...chartPlayers, ...chartBosses]
  };
}

export function getRollingDpsChart(
  chartablePlayers: Entity[],
  legendNames: string[],
  chartPlayers: any[],
  chartBosses: any[],
  deathInfo: Record<string, DeathInfo[]>,
  entities?: Record<string, Entity>
) {
  return {
    ...defaultOptions,
    legend: {
      top: 0,
      bottom: "auto",
      data: legendNames,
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
      trigger: "axis",
      formatter(params: any[]) {
        const time = params[0].name;
        let tooltipStr = `<div>${time}</div><div style="min-width: 10rem">`;
        const bossTooltips: string[] = [];
        const length = Object.keys(chartablePlayers).length;
        const playerTooltips: { dps: number; html: string }[] = [];
        const totalDps = { value: 0 };
        params.forEach((param) =>
          generateTooltip(param, bossTooltips, totalDps, playerTooltips, deathInfo, time, length, entities)
        );
        const totalDpsString = `<div style="display:flex; justify-content: space-between;font-weight: 600;"><div style="padding-right: 1rem">Total DPS</div><div>${abbreviateNumber(totalDps.value, 2)}</div></div>`;
        const playerTooltip = playerTooltips
          .sort((a, b) => b.dps - a.dps)
          .map((row) => row.html)
          .join("");
        tooltipStr += bossTooltips.join("") + totalDpsString + playerTooltip + "</div>";
        return tooltipStr;
      }
    },
    xAxis: {
      type: "category",
      splitLine: {
        show: false
      },
      data: Array.from({ length: chartablePlayers[0].damageStats.dpsRolling10sAvg.length }, (_, i) =>
        secondsToMinutesAndSeconds(i)
      ),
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
          formatter(value: number) {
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
    series: [...chartPlayers, ...chartBosses]
  };
}

export function getBossHpSeries(bosses: [string, BossHpLog[]][], legendNames: string[], len: number, interval: number) {
  return bosses
    .filter((e) => e[1].length > 1)
    .sort((a, b) => {
      return a[1][0].time - b[1][0].time;
    })
    .map((entry, i) => {
      legendNames.push(entry[0]);
      const max = Math.max(...entry[1].slice(0, 5).map((e) => e.p));
      // if boss starts off with more than 100% hp (e.g. mordum g3 hm 0x phase), we normalize the hp percent to 0-1
      // boss hp bar x will be inaccurate
      const log = max > 1 ? entry[1].map((e) => new BossHpLog(e.time, e.hp, normalize(e.p, 0, max))) : entry[1];
      const resample = resampleData(log, interval, len);
      const data = resample.map((e) => {
        return [secondsToMinutesAndSeconds(e.time), customRound(e.p * 100, 1)];
      });
      return {
        name: entry[0],
        color: colors[i % colors.length],
        type: "line",
        data: data,
        showSymbol: false,
        smooth: 0.1,
        yAxisIndex: 1,
        lineStyle: {
          type: "dotted"
        }
      };
    });
}

export function getDetailedSkillLogChart(
  player: Entity,
  lastCombatPacket: number,
  fightStart: number,
  chartBosses: any[] = [],
  entities?: Record<string, Entity>
) {
  const sortedSkills = Object.values(player.skills)
    .filter((skill) => skill.skillCastLog.length > 0)
    .sort((a, b) => a.totalDamage - b.totalDamage);
  const skills = sortedSkills.map((skill) => skill.name);

  const hasOverlays = chartBosses.length > 0;
  const overlayNames = chartBosses.map((s: any) => s.name);

  return {
    ...defaultOptions,
    grid: {
      left: "2%",
      right: "5%",
      bottom: 70,
      top: hasOverlays ? "22%" : "10%",
      outerBoundsMode: "same",
      outerBoundsContain: "axisLabel"
    },
    dataZoom: [
      {
        type: "slider",
        fillerColor: "rgba(80,80,80,.5)",
        borderColor: "rgba(80,80,80,.5)",
        handleStyle: {
          color: "rgba(80,80,80,.5)"
        },
        moveHandleStyle: {
          color: "rgba(136,136,136)"
        }
      },
      {
        type: "inside",
        xAxisIndex: [0],
        throttle: 50
      },
      {
        type: "inside",
        yAxisIndex: [0],
        throttle: 50,
        zoomOnMouseWheel: false
      }
    ],
    tooltip: getSkillTimelineTooltip(sortedSkills, "skillCastLog", entities),
    legend: [
      {
        data: [...skills].reverse(),
        top: 0,
        bottom: "auto",
        textStyle: { color: "white" },
        type: "scroll",
        width: "90%",
        pageIconInactiveColor: "#313131",
        pageIconColor: "#aaa",
        pageTextStyle: { color: "#aaa" },
        itemWidth: 20,
        itemHeight: 20,
        selector: true
      },
      ...(hasOverlays
        ? [
            {
              data: overlayNames,
              top: 30,
              bottom: "auto",
              textStyle: { color: "white" },
              type: "scroll",
              width: "90%",
              pageIconInactiveColor: "#313131",
              pageIconColor: "#aaa",
              pageTextStyle: { color: "#aaa" },
              selector: true
            }
          ]
        : [])
    ],
    xAxis: {
      type: "category",
      splitLine: {
        show: false
      },
      data: Array.from(
        {
          length: (lastCombatPacket - fightStart) / 1000
        },
        (_, i) => secondsToMinutesAndSeconds(i)
      ),
      boundaryGap: false,
      axisLabel: {
        color: "white"
      }
    },
    yAxis: [
      {
        type: "category",
        splitLine: {
          show: true,
          lineStyle: {
            color: "#333"
          }
        },
        axisLabel: {
          show: false
        },
        data: skills.map((skill) => {
          return {
            value: skill
          };
        })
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
    series: [
      ...sortedSkills.map((skill) => {
        return {
          id: String(skill.id),
          name: skill.name,
          type: "scatter",
          symbol: "image://" + getSkillIcon(skill.icon),
          symbolSize: [20, 20],
          symbolKeepAspect: true,
          yAxisIndex: 0,
          data: skill.skillCastLog.map((cast) => [timestampToMinutesAndSeconds(cast.timestamp), skill.name])
        };
      }),
      ...chartBosses
    ]
  };
}

function getSkillTimelineTooltip(skills: Skill[], log: "skillCastLog" | "castLog", entities?: Record<string, Entity>) {
  return {
    trigger: "axis",
    confine: true,
    backgroundColor: "#27272a",
    borderColor: "#52525b",
    textStyle: { color: "#fafafa", fontSize: 13 },
    formatter(params: any[]) {
      const overlays: string[] = [];
      const casts: { timestamp: number; html: string }[] = [];
      params.forEach((p) => {
        if (p.seriesType === "scatter") {
          const skill = skills[p.seriesIndex];
          const cast = skill[log][p.dataIndex];
          const timestamp = typeof cast === "number" ? cast : cast.timestamp;
          const html = `<div class="mt-1.5 flex items-center gap-2 border-t border-zinc-700 pt-1.5">
            <img class="size-6 rounded-sm" src="${format.encodeHTML(getSkillIcon(skill.icon))}" alt="" />
            <span class="font-semibold">${format.encodeHTML(skill.name)} <span class="font-normal text-zinc-300">#${p.dataIndex + 1}</span></span>
            <span class="ml-auto pl-2 font-mono font-semibold">${timestampToMinutesAndSeconds(timestamp, false, true)}</span>
          </div>`;
          casts.push({ timestamp, html });
        } else if (!Array.isArray(p.value)) {
          // Incapacitation series are nonzero only while the effect is active.
          if (p.value) overlays.push(format.encodeHTML(p.seriesName));
        } else {
          // Boss HP series
          let value = p.value[1] + "%";
          const label = p.seriesName;
          const bossMaxHpBars =
            entities?.[label]?.hpBars ?? (Object.hasOwn(bossHpMap, label) ? bossHpMap[label] : undefined);
          if (bossMaxHpBars !== undefined) {
            const bossHpBars = Math.floor(bossMaxHpBars * (parseFloat(value) / 100));
            value = bossHpBars + "x (" + value + ")";
          }
          overlays.push(`${p.marker}${format.encodeHTML(label)} &nbsp;${value}`);
        }
      });
      casts.sort((a, b) => a.timestamp - b.timestamp);
      return `<div class="flex justify-between gap-4 text-xs">
        <span class="font-mono font-semibold">${format.encodeHTML(params[0].name)}</span>
        <span class="text-right text-zinc-300">${overlays.join("<br/>")}</span>
      </div>${casts.map((cast) => cast.html).join("")}`;
    }
  };
}

export function getBasicSkillLogChart(
  player: Entity,
  lastCombatPacket: number,
  fightStart: number,
  chartBosses: any[] = [],
  entities?: Record<string, Entity>
) {
  const sortedSkills = Object.values(player.skills)
    .filter((skill) => skill.castLog.length > 0)
    .sort((a, b) => a.totalDamage - b.totalDamage);
  const skills = sortedSkills.map((skill) => skill.name);

  return {
    ...defaultOptions,
    grid: {
      left: "2%",
      right: "5%",
      bottom: 70,
      top: "10%",
      outerBoundsMode: "same",
      outerBoundsContain: "axisLabel"
    },
    dataZoom: [
      {
        type: "slider",
        fillerColor: "rgba(80,80,80,.5)",
        borderColor: "rgba(80,80,80,.5)",
        handleStyle: {
          color: "rgba(80,80,80,.5)"
        },
        moveHandleStyle: {
          color: "rgba(136,136,136)"
        }
      },
      {
        type: "inside",
        xAxisIndex: [0],
        throttle: 50
      },
      {
        type: "inside",
        yAxisIndex: [0],
        throttle: 50,
        zoomOnMouseWheel: false
      }
    ],
    tooltip: getSkillTimelineTooltip(sortedSkills, "castLog", entities),
    legend: {
      top: 0,
      bottom: "auto",
      data: [...skills].reverse(),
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
      itemWidth: 20,
      itemHeight: 20,
      selector: true
    },
    xAxis: {
      type: "category",
      splitLine: {
        show: false
      },
      data: Array.from(
        {
          length: (lastCombatPacket - fightStart) / 1000
        },
        (_, i) => secondsToMinutesAndSeconds(i)
      ),
      boundaryGap: false,
      axisLabel: {
        color: "white"
      }
    },
    yAxis: [
      {
        type: "category",
        splitLine: {
          show: true,
          lineStyle: {
            color: "#333"
          }
        },
        axisLabel: {
          show: false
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
    series: [
      ...sortedSkills.map((skill) => {
        return {
          name: skill.name,
          type: "scatter",
          symbol: "image://" + getSkillIcon(skill.icon),
          symbolSize: [20, 20],
          symbolKeepAspect: true,
          yAxisIndex: 0,
          data: skill.castLog.map((cast) => [timestampToMinutesAndSeconds(cast), skill.name])
        };
      }),
      ...chartBosses
    ]
  };
}

export function getOpenerSkills(skills: Skill[], x: number): OpenerSkill[] {
  const comparator = (a: MiniSkill, b: MiniSkill) => a.castLog[0] - b.castLog[0];

  const minHeap = new Heap(comparator);
  for (const skill of skills) {
    minHeap.push({
      name: skill.name,
      icon: skill.icon,
      castLog: skill.castLog.slice()
    });
  }

  const result: OpenerSkill[] = [];

  while (result.length < x && minHeap.size() > 0) {
    // Pop the object with the smallest cast_log[0]
    const skill = minHeap.pop();
    if (skill === undefined) {
      break;
    }

    // Push the object's name to the result array
    result.push(new OpenerSkill(skill.name, skill.icon));

    // Remove the first element from the object's cast_log
    skill.castLog.shift();

    // If the object's cast_log still has elements, re-insert it into the heap
    if (skill.castLog.length > 0) {
      minHeap.push(skill);
    }
  }

  // Return the first x names
  return result.slice(0, x);
}

function generateTooltip(
  param: any,
  bossTooltips: string[],
  totalDps: { value: number },
  playerTooltips: { dps: number; html: string }[],
  deathInfo: Record<string, DeathInfo[]>,
  time: string,
  chartablePlayersLength: number,
  entities?: Record<string, Entity>
) {
  const label = param.seriesName;
  let value = param.value;
  if (param.seriesIndex >= chartablePlayersLength) {
    value = value[1] + "%";
    const bossMaxHpBars = entities?.[label]?.hpBars ?? (Object.hasOwn(bossHpMap, label) ? bossHpMap[label] : undefined);
    if (bossMaxHpBars !== undefined) {
      const bossHpBars = Math.floor(bossMaxHpBars * (parseFloat(value) / 100));
      value = bossHpBars + "x (" + value + ")";
    }
    bossTooltips.push(
      `<div style="display:flex; justify-content: space-between;"><div style="padding-right: 1rem;font-weight: 600;">${label}</div><div style="font-weight: 600;">${value}</div></div>`
    );
  } else {
    const playerDeathInfo = deathInfo[label];
    const currentTimeMs = timeToSeconds(time) * 1000;
    const isDead =
      playerDeathInfo?.some(({ deathTime, deadFor }) => {
        if (deadFor === null || deadFor === undefined) {
          return currentTimeMs >= deathTime;
        }
        const deathEnd = deathTime + deadFor;
        return currentTimeMs >= deathTime && currentTimeMs <= deathEnd;
      }) ?? false;
    const labelWithStatus = isDead ? "💀 " + label : label;
    const dps = Number(value);
    totalDps.value += dps;
    value = abbreviateNumber(value);
    const coloredLabel =
      `<span style="display:inline-block;margin-right:5px;border-radius:10px;width:10px;height:10px;background-color:${param.color}"></span>` +
      labelWithStatus;
    playerTooltips.push({
      dps,
      html: `<div style="display:flex; justify-content: space-between;"><div style="padding-right: 1rem">${coloredLabel}</div><div style="">${value}</div></div>`
    });
  }
}

function secondsToMinutesAndSeconds(seconds: number): string {
  seconds = Math.round(seconds);
  const minutes = Math.floor(seconds / 60);
  const remainingSeconds = seconds % 60;
  return `${minutes.toString().padStart(1, "0")}:${remainingSeconds.toString().padStart(2, "0")}`;
}

export function getPlayerIncapSeries(player: Entity, fightStart: number, lastCombatPacket: number): any[] {
  const incaps = player.damageStats.incapacitations;
  if (!incaps || incaps.length === 0) return [];

  const durationSec = Math.ceil((lastCombatPacket - fightStart) / 1000);
  const knockdownData = new Array(durationSec).fill(0);
  const paralysisData = new Array(durationSec).fill(0);
  const ccData = new Array(durationSec).fill(0);
  const grabData = new Array(durationSec).fill(0);

  for (const event of incaps) {
    if (event.duration <= 0) continue;
    const startMs = event.timestamp - fightStart;
    const endMs = startMs + event.duration - 1;
    if (endMs < 0) continue;
    const startSec = Math.max(0, Math.floor(startMs / 1000));
    const endSec = Math.min(durationSec - 1, Math.floor(endMs / 1000));
    if (startSec > endSec) continue;
    const arr =
      event.type === IncapacitationEventType.GRAB
        ? grabData
        : event.type === IncapacitationEventType.FALL_DOWN
          ? knockdownData
          : event.type === IncapacitationEventType.PARALYSIS
            ? paralysisData
            : ccData;
    for (let i = startSec; i <= endSec; i++) {
      arr[i] = 100;
    }
  }

  const series: any[] = [];
  if (knockdownData.some((v) => v > 0)) {
    series.push({
      name: "Knockdown",
      type: "line",
      data: knockdownData,
      showSymbol: false,
      step: "end",
      lineStyle: { opacity: 0 },
      areaStyle: { color: "rgba(255, 165, 0, 0.2)" },
      yAxisIndex: 1,
      z: 1
    });
  }
  if (paralysisData.some((v) => v > 0)) {
    series.push({
      name: "Paralysis",
      type: "line",
      data: paralysisData,
      showSymbol: false,
      step: "end",
      lineStyle: { opacity: 0 },
      areaStyle: { color: "rgba(250, 204, 21, 0.22)" },
      yAxisIndex: 1,
      z: 1
    });
  }
  if (ccData.some((v) => v > 0)) {
    series.push({
      name: "Crowd Control",
      type: "line",
      data: ccData,
      showSymbol: false,
      step: "end",
      lineStyle: { opacity: 0 },
      areaStyle: { color: "rgba(147, 51, 234, 0.2)" },
      yAxisIndex: 1,
      z: 1
    });
  }
  if (grabData.some((v) => v > 0)) {
    series.push({
      name: "Grabbed",
      type: "line",
      data: grabData,
      showSymbol: false,
      step: "end",
      lineStyle: { opacity: 0 },
      areaStyle: { color: "rgba(236, 72, 153, 0.2)" },
      yAxisIndex: 1,
      z: 1
    });
  }
  return series;
}

export function timeStringToSeconds(time: string): number {
  const split = time.split(":");
  const minutes = +split[0];
  const seconds = +split[1];
  return minutes * 60 + seconds;
}

function getRelativeDeathInfo(entity: Entity, fightStart?: number): DeathInfo[] {
  if (entity.damageStats.deathInfo) {
    return entity.damageStats.deathInfo.map((death) => {
      return {
        deathTime: death.deathTime - (fightStart || 0),
        deadFor: death.deadFor
      };
    });
  }

  return [{ deathTime: entity.damageStats.deathTime - (fightStart || 0) }];
}
