import type { CustomSeriesOption } from "echarts/charts";
import { format } from "echarts/core";
import Heap from "heap-js";

/* eslint-disable @typescript-eslint/no-explicit-any */
import { bossHpMap } from "#lib/constants/encounters.ts";
import { settings } from "#lib/stores.svelte.ts";
import {
  BossHpLog,
  IncapacitationEventType,
  MiniSkill,
  OpenerSkill,
  type Encounter,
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

import { chartTooltipTheme, defaultOptions } from "../charts";

const colors = ["#cc338b", "#A020F0", "#FFA500", "#800000"];

function withDpsCurves(player: Entity, encounter: Encounter, averageInterval: number): Entity {
  const buckets = player.damageStats.damagePerSecond;
  if (!buckets?.length) return player;

  const { fightStart, lastCombatPacket } = encounter;
  const { intermissionStart, intermissionEnd } = encounter.encounterDamageStats.misc ?? {};
  const totals = [0];
  for (const damage of buckets) totals.push(totals[totals.length - 1] + damage);

  const dpsAverage = [];
  const lastSecond = Math.floor((lastCombatPacket - fightStart) / 1000);
  for (let t = 0; t < buckets.length && t <= lastSecond; t += averageInterval) {
    // The recorded total includes damage in the final partial second.
    if (t === lastSecond && player.damageStats.dps != null) {
      dpsAverage.push(player.damageStats.dps);
      continue;
    }
    const paused =
      intermissionStart != null && intermissionEnd != null
        ? Math.max(0, Math.min(fightStart + t * 1000, intermissionEnd) - Math.max(fightStart, intermissionStart))
        : 0;
    const elapsed = Math.max(1, Math.trunc((t * 1000 - paused) / 1000));
    dpsAverage.push(Math.trunc(totals[t + 1] / elapsed));
  }

  // Bucket zero contains opening hits, then each bucket covers (t - 1, t].
  const dpsRolling10sAvg = Array.from({ length: buckets.length - 1 }, (_, t) => {
    const start = t <= 5 ? 0 : t - 4;
    const end = Math.min(t + 6, buckets.length);
    return Math.trunc((totals[end] - totals[start]) / 10);
  });

  return { ...player, damageStats: { ...player.damageStats, dpsAverage, dpsRolling10sAvg } };
}

export function getDpsRoster(players: Entity[], encounter: Encounter) {
  const hasCurves = ({ damageStats }: Entity) =>
    !!damageStats.dpsAverage?.length && !!damageStats.dpsRolling10sAvg?.length;
  const averageInterval = players.some((player) => !player.damageStats.damagePerSecond?.length && hasCurves(player))
    ? 5
    : 1;
  return {
    averageInterval,
    players: players.map((player) => withDpsCurves(player, encounter, averageInterval)).filter(hasCurves)
  };
}

function getLegendNames(players: Entity[]) {
  if (!settings.app.general.showNames) {
    return players.map((player, i) => `${player.class} #${i + 1}`);
  }

  return players.map((player) => (isNameValid(player.name) ? player.name : player.class));
}

export function getDpsChart(
  players: Entity[],
  bossHpLogs: [string, BossHpLog[]][],
  fightStart: number,
  lastCombatPacket: number,
  field: "dpsAverage" | "dpsRolling10sAvg",
  entities: Record<string, Entity>,
  averageInterval: number
) {
  const interval = field === "dpsAverage" ? averageInterval : 1;
  const length = players[0]?.damageStats[field]?.length ?? 0;
  const times = Array.from({ length }, (_, i) => i * interval);
  const lastTick = times[length - 1];
  const endTime = Math.floor((lastCombatPacket - fightStart) / 1000);
  const useFinalDps = interval === 5 && Math.abs(endTime - lastTick) < interval;
  if (useFinalDps) {
    // Older averages may round the final tick up to the next second.
    if (endTime > lastTick) times.push(endTime);
    else times[length - 1] = endTime;
  }
  const legendNames = getLegendNames(players);
  const deathInfo = getRelativeDeathInfo(players, fightStart, lastCombatPacket);
  const deathSeries: CustomSeriesOption[] = [];
  const chartPlayers = players.map((player, i) => {
    const values = player.damageStats[field] ?? [];
    const data =
      useFinalDps && values.length >= times.length - 1 && player.damageStats.dps != null
        ? [...values.slice(0, times.length - 1), player.damageStats.dps]
        : values;
    const markPoints = [];
    for (const { start } of deathInfo[i]) {
      const index = times.findIndex((time) => time >= start);
      if (index < 0 || index >= data.length) continue;
      markPoints.push({ name: "Death", value: "💀", coord: [index, data[index]] });
    }
    const line = {
      name: legendNames[i],
      color: settings.classColors[player.class] || "gray",
      type: "line",
      data,
      showSymbol: false,
      smooth: 0.1,
      markPoint: {
        data: markPoints
      },
      yAxisIndex: 0
    };
    const segmented = getDeathSeries(deathInfo[i], line, times, interval);
    if (!segmented) return line;
    deathSeries.push(segmented);
    // Keep the original samples for the axis tooltip and markers, drawing the stroke only once.
    return { ...line, lineStyle: { opacity: 0 } };
  });
  const chartBosses = getBossHpSeries(bossHpLogs, times.length, interval, times.at(-1));
  return {
    ...defaultOptions,
    legend: {
      top: 0,
      bottom: "auto",
      data: [...legendNames, ...chartBosses.map((boss) => boss.name)],
      lineStyle: { opacity: 1 },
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
    tooltip: getDpsTooltip(deathInfo, entities),
    xAxis: {
      type: "category",
      splitLine: {
        show: false
      },
      data: times.map(secondsToMinutesAndSeconds),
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
    series: [...chartPlayers, ...chartBosses, ...deathSeries]
  };
}

function getDeathSeries(
  deaths: ChartDeath[],
  line: { name: string; color: string; data: number[]; smooth: number },
  times: number[],
  interval: number
): CustomSeriesOption | undefined {
  const last = Math.min(line.data.length, times.length) - 1;
  if (!deaths.length || last < 1) return;
  const segments: { start: number; end: number; dead: boolean }[] = [];
  let cursor = 0;
  for (const { start, end } of deaths.toSorted((a, b) => a.start - b.start)) {
    if (end == null || start >= times[last] || end <= cursor) continue;
    if (cursor < start) segments.push({ start: cursor, end: start, dead: false });
    segments.push({ start: Math.max(cursor, start), end, dead: true });
    cursor = end;
  }
  if (!segments.length) return;
  if (cursor < times[last]) segments.push({ start: cursor, end: times[last], dead: false });

  return {
    name: line.name,
    type: "custom",
    silent: true,
    animation: false,
    clip: true,
    tooltip: { trigger: "none" },
    encode: { x: -1, y: -1 },
    data: segments.map(({ start }) => start),
    renderItem({ dataIndex }, api) {
      const { start, end, dead } = segments[dataIndex];
      // Interpolate death and revival between DPS samples, including the shorter final interval.
      const pointAt = (time: number) => {
        const i = Math.min(Math.floor(time / interval), last - 1);
        const fraction = Math.min(1, (time - times[i]) / (times[i + 1] - times[i]));
        const [x, y] = api.coord([i, line.data[i]]);
        const [nextX, nextY] = api.coord([i + 1, line.data[i + 1]]);
        return [x + fraction * (nextX - x), y + fraction * (nextY - y)];
      };
      const points = [pointAt(start)];
      const final = pointAt(end);
      if (points[0][0] === final[0]) return;
      for (let i = Math.floor(start / interval) + 1; i < last && times[i] < end; i++) {
        points.push(api.coord([i, line.data[i]]));
      }
      points.push(final);
      return {
        type: "polyline",
        shape: { points, smooth: line.smooth },
        style: { fill: "none", stroke: line.color, lineWidth: 2, lineCap: "round", lineDash: dead ? [1, 8] : false },
        emphasis: { style: { lineWidth: 3 } }
      };
    }
  };
}

export function getBossHpSeries(bosses: [string, BossHpLog[]][], len: number, interval: number, endTimeSec?: number) {
  return bosses
    .filter((e) => e[1].length > 1)
    .sort((a, b) => {
      return a[1][0].time - b[1][0].time;
    })
    .map((entry, i) => {
      const max = Math.max(...entry[1].slice(0, 5).map((e) => e.p));
      // if boss starts off with more than 100% hp (e.g. mordum g3 hm 0x phase), we normalize the hp percent to 0-1
      // boss hp bar x will be inaccurate
      const log = max > 1 ? entry[1].map((e) => new BossHpLog(e.time, e.hp, normalize(e.p, 0, max))) : entry[1];
      const resample = resampleData(log, interval, len, endTimeSec);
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

export function getSkillLogChart(
  player: Entity,
  lastCombatPacket: number,
  fightStart: number,
  log: "skillCastLog" | "castLog",
  bossHpLogs: [string, BossHpLog[]][],
  entities: Record<string, Entity>
) {
  const detailed = log === "skillCastLog";
  const sortedSkills = Object.values(player.skills)
    .filter((skill) => skill[log]?.length)
    .sort((a, b) => a.totalDamage - b.totalDamage);
  const skills = sortedSkills.map((skill) => skill.name);
  const length = Math.floor((lastCombatPacket - fightStart) / 1000) + 1;
  const overlays = [
    ...getBossHpSeries(bossHpLogs, length, 1),
    ...getPlayerIncapSeries(player, fightStart, lastCombatPacket)
  ].map((series) => ({ ...series, silent: true }));
  const hasOverlays = detailed && overlays.length > 0;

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
    tooltip: getSkillTimelineTooltip(sortedSkills, log, entities),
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
              data: overlays.map((series) => series.name),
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
      data: Array.from({ length }, (_, i) => secondsToMinutesAndSeconds(i)),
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
        data: detailed ? skills : undefined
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
          id: detailed ? String(skill.id) : undefined,
          name: skill.name,
          type: "scatter",
          symbol: "image://" + getSkillIcon(skill.icon),
          symbolSize: [20, 20],
          symbolKeepAspect: true,
          yAxisIndex: 0,
          data: skill[log].map((cast) => [
            timestampToMinutesAndSeconds(typeof cast === "number" ? cast : cast.timestamp),
            skill.name
          ])
        };
      }),
      ...overlays
    ]
  };
}

function getSkillTimelineTooltip(skills: Skill[], log: "skillCastLog" | "castLog", entities?: Record<string, Entity>) {
  return {
    ...chartTooltipTheme,
    trigger: "axis",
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
          overlays.push(getBossHpTooltip(p, entities));
        }
      });
      casts.sort((a, b) => a.timestamp - b.timestamp);
      return getTimelineHeader(params[0].name, overlays) + casts.map((cast) => cast.html).join("");
    }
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

export const contributionPieTooltip = {
  ...chartTooltipTheme,
  trigger: "item",
  formatter: ({ marker, name, value, percent }: any) =>
    `<div class="font-semibold">${marker}${format.encodeHTML(name)}</div>
    <div class="mt-1.5 flex justify-between gap-4 border-t border-zinc-700 pt-1.5 font-mono">
      <span class="text-zinc-300">${percent}%</span>
      <span class="font-semibold">${abbreviateNumber(value)}</span>
    </div>`
};

export function getTimelineHeader(time: string, overlays: string[]) {
  return `<div class="flex justify-between gap-4 text-xs">
    <span class="font-mono font-semibold">${format.encodeHTML(time)}</span>
    <span class="text-right text-zinc-300">${overlays.join("<br/>")}</span>
  </div>`;
}

export function getBossHpTooltip(param: any, entities?: Record<string, Entity>) {
  const label = param.seriesName;
  const percent = param.value[1];
  const maxBars = entities?.[label]?.hpBars ?? (Object.hasOwn(bossHpMap, label) ? bossHpMap[label] : undefined);
  const value = maxBars === undefined ? `${percent}%` : `${Math.floor(maxBars * (percent / 100))}x (${percent}%)`;
  return `${param.marker}${format.encodeHTML(label)} &nbsp;${format.encodeHTML(value)}`;
}

type ChartDeath = { start: number; end?: number; ongoing?: boolean };

function getDpsTooltip(deathInfo: ChartDeath[][], entities?: Record<string, Entity>) {
  return {
    ...chartTooltipTheme,
    trigger: "axis",
    formatter(params: any[]) {
      const time = params[0].name;
      const currentTime = timeToSeconds(time);
      const bosses: string[] = [];
      const players: { dps: number; html: string }[] = [];
      let totalDps = 0;
      for (const param of params) {
        if (param.seriesIndex >= deathInfo.length) {
          bosses.push(getBossHpTooltip(param, entities));
          continue;
        }
        const label = param.seriesName;
        const isDead = deathInfo[param.seriesIndex].some(
          ({ start, end, ongoing }) =>
            currentTime >= start && (ongoing || (end == null ? currentTime === start : currentTime < end))
        );
        const dps = Number(param.value);
        totalDps += dps;
        const html = `<div class="flex items-center justify-between gap-4 leading-5">
          <span class="font-semibold">${param.marker}${isDead ? "💀 " : ""}${format.encodeHTML(label)}</span>
          <span class="font-mono text-zinc-300">${abbreviateNumber(dps)}</span>
        </div>`;
        players.push({ dps, html });
      }
      players.sort((a, b) => b.dps - a.dps);
      return `${getTimelineHeader(time, bosses)}
        <div class="mt-1.5 flex justify-between gap-4 border-y border-zinc-700 py-1.5 font-semibold">
          <span>Total DPS</span>
          <span class="font-mono">${abbreviateNumber(totalDps, 2)}</span>
        </div>
        <div class="mt-1 ${players.length > 8 ? "columns-2 gap-5" : ""}">${players.map((player) => player.html).join("")}</div>`;
    }
  };
}

function secondsToMinutesAndSeconds(seconds: number): string {
  return timestampToMinutesAndSeconds(Math.round(seconds) * 1000);
}

function getPlayerIncapSeries(player: Entity, fightStart: number, lastCombatPacket: number): any[] {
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

function getRelativeDeathInfo(players: Entity[], fightStart: number, lastCombatPacket: number): ChartDeath[][] {
  return players.map((player) => {
    const { deathInfo, deathTime } = player.damageStats;
    const deaths = deathInfo?.length ? deathInfo : player.isDead ? [{ deathTime }] : [];
    const result: ChartDeath[] = [];
    for (const death of deaths) {
      if (death.deathTime < fightStart || death.deathTime >= lastCombatPacket) continue;
      const start = (death.deathTime - fightStart) / 1000;
      if (death.deadFor != null) {
        if (death.deadFor <= 0) continue;
        result.push({ start, end: (death.deathTime + death.deadFor - fightStart) / 1000 });
      } else if (player.isDead && death === deathInfo?.at(-1)) {
        result.push({ start, end: (lastCombatPacket - fightStart) / 1000, ongoing: true });
      } else {
        result.push({ start });
      }
    }
    return result;
  });
}
