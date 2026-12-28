import type { BossTrack, LiveBoss, PersonalBest } from "../types.ts";

export const BOSS_ACTIVITY_WINDOW_MS = 3000;
const MAX_HP_GAP_MS = 8000;
const LARGE_ADVANCE_MS = 30000;

export interface PersonalBestMatch {
  timeSeconds: number;
  bossHpPercent: number;
  hpBars: number;
  shieldPercent?: number;
}

// Index each new low with its actual preceding sample. Interpolating between
// successive lows instead would spread damage across heals and downtime.
interface Crossing {
  time: number;
  ratio: number;
  fromTime: number;
  fromRatio: number;
  otherParty: boolean;
}

interface Phase {
  maxHp: number;
  previous: number;
  curve: Crossing[];
  casts: Set<number>;
  rise?: { time: number; from: number; amount: number };
}

interface Track {
  owned: boolean;
  end: number;
  phases: Phase[];
  gaps: [number, number][];
  shields: { effectId: number; applied: number; end: number; curve: Crossing[] }[];
}

interface Binding {
  track: Track;
  scale: number;
  phase: number;
  floor: number;
  riseTime: number;
  matchedRise?: number;
  shield: number;
  applied?: number;
  shieldDamage?: number;
}

const clamp = (p: number) => Math.min(1, Math.max(0, p));
const sameSize = (a: number, b: number) => Math.abs(a - b) <= b * 0.02;
const resetShape = (from: number, to: number) => from <= 0.1 && to >= 0.5 && to <= 1.02;

function crossing(curve: Crossing[], ratio: number, after = 0): number | null {
  let lo = 0;
  let hi = curve.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (curve[mid].ratio > ratio + 1e-7) lo = mid + 1;
    else hi = mid;
  }
  const edge = curve[lo];
  if (!edge || edge.otherParty || edge.time < after) return null;
  if (Math.abs(ratio - edge.ratio) < 1e-7) return edge.time;
  if (lo === 0) return edge.time === 0 ? 0 : null;
  const start = Math.max(edge.fromTime, after);
  const gap = edge.time - start;
  if (gap > MAX_HP_GAP_MS) return null;
  return start + ((edge.fromRatio - ratio) / (edge.fromRatio - edge.ratio)) * gap;
}

function prepare(
  track: Pick<BossTrack, "hp" | "maxHp" | "maxHpChanges" | "casts" | "shields" | "ownerIndex">,
  legacy = false
): Track {
  const phases: Phase[] = [];
  const gaps: Track["gaps"] = [];
  let maxHp = track.maxHp;
  let change = 0;
  let fromTime = 0;
  let fromRatio = 1;
  let local = -Infinity;
  for (const [time, hp, activity] of track.hp) {
    while (track.maxHpChanges[change]?.[0] <= time) maxHp = track.maxHpChanges[change++][1];
    if (!(maxHp > 0)) continue;
    // Spawn HP can scale before the first hit, even at the same millisecond.
    if (!phases.length && !activity) continue;
    const ratio = clamp(hp / maxHp);
    let phase = phases.at(-1);
    if (phase && time - fromTime >= LARGE_ADVANCE_MS) gaps.push([fromTime, time]);
    if (!phase || !sameSize(maxHp, phase.maxHp) || resetShape(fromRatio, ratio)) {
      phase = { maxHp, previous: fromRatio, curve: [], casts: new Set() };
      phases.push(phase);
    } else if (legacy && ratio - fromRatio >= (phase.rise?.amount ?? 0.03)) {
      // Legacy HP folds shields into health. In the one-clear replay a 3-point
      // minimum ignored small reversals, and comparing rise sizes within 25%
      // allowed for damage between the two one-second samples.
      phase.rise = { time, from: fromRatio, amount: ratio - fromRatio };
    }
    // Activity bits 0-2 mean self or teammates. Bit 3 alone is the other party.
    if (activity & 7) local = time;
    const otherParty = !!(activity & 8) && time - local > BOSS_ACTIVITY_WINDOW_MS;
    if (!phase.curve.length || ratio < phase.curve.at(-1)!.ratio) {
      phase.curve.push({ time, ratio, fromTime, fromRatio, otherParty });
    }
    fromTime = time;
    fromRatio = ratio;
  }

  if (phases.length > 1) {
    const counts = new Map<number, number>();
    for (const [, id] of track.casts) counts.set(id, (counts.get(id) ?? 0) + 1);
    for (const phase of phases.slice(1)) {
      const start = phase.curve[0].time;
      for (const [time, id] of track.casts) {
        if (time > start) break;
        if (start - time <= 15000 && counts.get(id)! <= 3) phase.casts.add(id);
      }
    }
  }
  let sample = 0;
  const shields = track.shields.map(({ effectId, applied, initial, updates, removed, reason }, i, all) => {
    const curve: Crossing[] = [];
    const end = removed ?? updates.at(-1)?.[0] ?? applied;
    while (sample < track.hp.length && track.hp[sample][0] < applied) sample++;
    let activity = 0;
    for (let j = sample; j < track.hp.length && track.hp[j][0] <= end; j++) activity |= track.hp[j][2];
    const remote = activity & 8 && !(activity & 7);
    const overlap = (all[i - 1]?.removed ?? 0) > applied || all[i + 1]?.applied < end;
    if (!remote && !overlap && initial && initial > 0) {
      curve.push({ time: applied, ratio: 1, fromTime: applied, fromRatio: 1, otherParty: false });
      const balances = reason === 4 ? [...updates, [end, 0]] : updates;
      for (const [time, value] of balances) {
        const last = curve.at(-1)!;
        const ratio = value / initial;
        // A recharge makes the remaining fraction ambiguous.
        if (ratio > last.ratio) {
          curve.length = 0;
          break;
        }
        if (ratio < last.ratio) {
          curve.push({ time, ratio, fromTime: last.time, fromRatio: last.ratio, otherParty: false });
        }
      }
    }
    return { effectId, applied, end, curve };
  });
  const end = Math.max(track.hp.at(-1)?.[0] ?? 0, shields.at(-1)?.end ?? 0);
  return { owned: track.ownerIndex != null, end, phases, gaps, shields };
}

function references(pb: PersonalBest) {
  const tracks = new Map<string | number, Track[]>();
  if (pb.bossTimeline) {
    for (const boss of pb.bossTimeline.bosses) {
      const track = prepare(boss);
      if (!track.phases.length) continue;
      const group = tracks.get(boss.npcId) ?? [];
      group.push(track);
      tracks.set(boss.npcId, group);
    }
  } else {
    for (const [name, samples] of Object.entries(pb.bossHpLog ?? {})) {
      const sizes = samples
        .filter((s) => s.p > 0 && s.hp > 0)
        .map((s) => s.hp / s.p)
        .sort((a, b) => a - b);
      if (!sizes.length) continue;
      const maxHp = sizes[Math.floor(sizes.length / 2)];
      // Effective HP includes shields. Only trust ordinary HP on the dominant size.
      const hp: BossTrack["hp"] = [];
      for (const s of samples) {
        // Dark Greatsword and Aegir's Heart can publish 1 or 0 HP just before
        // their first full bar. Keep later near-death samples for real resets.
        if (s === samples[0] && s.hp <= 1 && samples[1]?.p >= 0.95) continue;
        if (s.p === 0 || (s.p > 0 && s.p <= 1 && sameSize(s.hp / s.p, maxHp))) {
          hp.push([s.time * 1000, s.p * maxHp, 1]);
        }
      }
      const track = prepare({ hp, maxHp, maxHpChanges: [], casts: [], shields: [], ownerIndex: null }, true);
      if (track.phases.length) tracks.set(name, [track]);
    }
  }
  // A gap in one target's HP can be another target's turn (e.g. Dark Greatsword).
  // Preserve ordinary downtime when no other boss was being fought.
  const all = [...tracks.values()].flat();
  for (const track of all) {
    track.gaps = track.gaps.filter(([start, end]) =>
      all.some(
        (other) => other !== track && other.phases.some((p) => p.curve.some((c) => c.time > start && c.time < end))
      )
    );
  }
  return tracks;
}

// Two separate hits after the old target stopped taking damage distinguish
// sustained engagement from one splash. Legacy replays have unknown party.
function sustainedAfter(boss: LiveBoss, after: number) {
  let first = -1;
  for (const [time, , activity] of boss.hp) {
    if (time <= after || (!(activity & 7) && activity !== 16)) continue;
    if (first >= 0 && time > first) return true;
    first = time;
  }
  return false;
}

// Prefer our party's current target. A visible but incompatible local target
// must never cause us to show the other party's comparison.
export function selectPersonalBestBoss(bosses: readonly LiveBoss[], active: number, now: number) {
  const activeHit =
    active >= 0 && bosses.length > 1
      ? bosses.find((b) => b.index === active)?.hp.findLast((p) => p[2])?.[0]
      : undefined;
  let best: LiveBoss | undefined;
  let tied = false;
  let score = 0;
  let self = 0;
  for (const boss of bosses) {
    if (boss.death != null || !(boss.maxHp > 0)) continue;
    let hits = 0;
    for (const [time, , activity] of boss.hp) if (now - time <= BOSS_ACTIVITY_WINDOW_MS) hits |= activity;
    if (!hits || (!(hits & 7) && hits & 8)) continue;
    const moved = activeHit != null && boss.index !== active && sustainedAfter(boss, activeHit);
    const rank =
      (hits & 7 ? 8 : 0) + (boss.ownerIndex == null ? 4 : 0) + (moved ? 2 : 0) + (boss.index === active ? 1 : 0);
    const direct = hits & 1;
    const equal = best && rank === score && sameSize(boss.maxHp, best.maxHp);
    if (equal && self === direct) {
      tied = true;
    } else if (!best || rank > score || (rank === score && (equal ? direct > self : boss.maxHp > best.maxHp))) {
      best = boss;
      score = rank;
      self = direct;
      tied = false;
    }
  }
  // An ambiguous target (null) is unsafe. No recent local activity (undefined) is a pause.
  return tied ? null : best;
}

function matchPhase(binding: Binding, boss: LiveBoss, ratio: number, now: number, replacement: boolean) {
  const { phases } = binding.track;
  const phase = phases[binding.phase];
  const next = phases[binding.phase + 1];
  const rise =
    boss.rise ??
    (replacement && resetShape(binding.floor, boss.hp[0][1] / boss.maxHp)
      ? [boss.hp[0][0], binding.floor * boss.maxHp, boss.hp[0][1]]
      : null);
  if (!sameSize(boss.maxHp, phase.maxHp * binding.scale)) {
    if (!next || !sameSize(boss.maxHp, next.maxHp * binding.scale)) return null;
    binding.phase++;
    binding.floor = 1;
    binding.riseTime = now;
  } else if (rise && rise[0] > binding.riseTime) {
    const [time, before, after] = rise;
    const from = clamp(before / boss.maxHp);
    const to = after / boss.maxHp;
    binding.floor = Math.min(binding.floor, from);
    if (phase.rise && Math.abs(to - from - phase.rise.amount) <= phase.rise.amount * 0.25) {
      binding.matchedRise = phase.rise.time;
    }
    if (
      next &&
      sameSize(boss.maxHp, next.maxHp * binding.scale) &&
      resetShape(from, to) &&
      Math.abs(next.previous - from) <= 0.05
    ) {
      const error = Math.abs(next.curve[0].ratio - to);
      const cast = boss.casts?.some(([t, id]) => t <= time && time - t <= 15000 && next.casts.has(id));
      if (error > 0.1 || (!cast && (error > 0.04 || now - time < 2000 || ratio >= to))) return null;
      binding.phase++;
      binding.floor = 1;
    }
    binding.riseTime = time;
  }
  // An unmatched heal or retry can only rejoin below the old low.
  if (ratio > binding.floor + 0.001) return null;
  binding.floor = Math.min(binding.floor, ratio);
  return phases[binding.phase];
}

export class PersonalBestMatcher {
  paused = false;
  private readonly tracks;
  private readonly legacy: boolean;
  private readonly end: number;
  private readonly bindings = new Map<number, Binding>();
  private readonly claimed = new Map<Track, number>();
  private active = -1;
  private lastPhase?: Phase;
  private cursor = 0;
  private seen = 0;
  private shown = 0;
  private anchor = 0;
  private advanced = 0;
  private lastCandidate = 0;

  constructor(pb: PersonalBest) {
    this.tracks = references(pb);
    this.legacy = !pb.bossTimeline;
    this.end = pb.curveEndSeconds ?? Math.max(0, (pb.ndpsAverage?.length || pb.dpsAverage?.length || 1) - 1) * 5;
  }

  reset() {
    this.paused = false;
    this.bindings.clear();
    this.claimed.clear();
    this.active = -1;
    this.lastPhase = undefined;
    this.cursor = this.seen = this.shown = 0;
    this.anchor = this.advanced = this.lastCandidate = 0;
  }

  private bind(boss: LiveBoss, bosses: readonly LiveBoss[]): Binding | null {
    const tracks = this.tracks.get(this.legacy ? boss.name : boss.npcId);
    if (!tracks) return null;
    for (const other of bosses) {
      if (other.index === boss.index || other.death != null || other.ownerIndex != null) continue;
      const same = this.legacy ? boss.name === other.name : boss.npcId === other.npcId;
      if (same && (other.maxHp > boss.maxHp || sameSize(other.maxHp, boss.maxHp))) return null;
    }
    // Order disjoint lifetimes by their first observation. Overlapping identical
    // candidates cannot be distinguished by their array index across pulls.
    let track: Track | undefined;
    for (const candidate of tracks) {
      if (candidate.end < this.cursor || (!this.legacy && candidate.owned !== (boss.ownerIndex != null))) continue;
      if (tracks.length > 1 && !sameSize(boss.maxHp, candidate.phases[0].maxHp)) continue;
      if (track) {
        if (candidate.phases[0].curve[0].time <= track.end) return null;
        const actor = this.claimed.get(track);
        if (actor == null || this.bindings.get(actor)!.floor > 0.1 || boss.hp[0][1] < boss.maxHp * 0.5) break;
      }
      track = candidate;
    }
    if (!track) return null;
    const previous = this.claimed.get(track);
    if (previous != null) {
      // A single splash hit on an identically named add is not a handoff.
      if (boss.hp.filter((p) => p[2]).length < 2 || bosses.some((b) => b.index === previous && b.death == null))
        return null;
      return { ...this.bindings.get(previous)! };
    }
    // Guardian scaling varies between pulls. Lock the multiplier only after
    // disambiguating instances, then compare changes within each pull.
    const scale = boss.maxHp / track.phases[0].maxHp;
    if (!boss.guardian && (scale < 0.5 || scale > 2)) return null;
    return { track, scale, phase: 0, floor: 1, riseTime: -1, shield: 0 };
  }

  match(bosses: readonly LiveBoss[], elapsedMs: number, cleared: boolean): PersonalBestMatch | null {
    this.paused = false;
    if (cleared) return { timeSeconds: this.end, bossHpPercent: 0, hpBars: 0 };
    const boss = selectPersonalBestBoss(bosses, this.active, elapsedMs);
    if (!boss) {
      this.paused = boss === undefined;
      return null;
    }
    const binding = this.bindings.get(boss.index) ?? this.bind(boss, bosses);
    if (!binding) return null;
    const previous = this.claimed.get(binding.track);
    const replacement = previous != null && previous !== boss.index;

    const [observed, hp] = boss.hp.at(-1)!;
    const ratio = clamp(hp / boss.maxHp);
    const phase = matchPhase(binding, boss, ratio, observed, replacement);
    if (!phase) return null;
    const live = boss.shields?.[0];
    if (binding.applied != null && binding.applied !== live?.applied) {
      binding.shield++;
      binding.applied = undefined;
      binding.shieldDamage = boss.lastShieldDamage;
    }
    const shields = binding.track.shields;
    const shield = shields[binding.shield];
    let time: number | null;
    let shieldPercent: number | undefined;
    if (live) {
      if (boss.shields!.length !== 1 || !shield || live.effectId !== shield.effectId) return null;
      binding.applied = live.applied;
      if (!live.initial || live.balance == null || live.balance > live.initial) return null;
      const fraction = clamp(live.balance / live.initial);
      time = crossing(shield.curve, fraction);
      shieldPercent = fraction * 100;
    } else {
      if (boss.lastShieldDamage != null && elapsedMs - boss.lastShieldDamage < 1000) return null;
      time = crossing(phase.curve, binding.floor, shields[binding.shield - 1]?.end);
      const rise = phase.rise;
      if (time != null && rise && Math.abs(ratio - rise.from) <= rise.amount) {
        const observedRise = binding.matchedRise === rise.time || boss.lastShieldDamage != null;
        const referenceRose = time >= rise.time;
        if (observedRise !== referenceRose) return null;
      }
      // When live HP falls farther before the shield appears, don't skip the
      // reference shield and then have to rewind when it finally applies.
      if (time != null && shield && time >= shield.applied) {
        const missed = (boss.lastShieldDamage ?? -1) > (binding.shieldDamage ?? -1);
        const passed = missed || this.cursor > shield.end || phase.curve[0].time > shield.end;
        if (time <= shield.end || (!passed && shield.curve.length > 1)) return null;
        binding.shield++;
        binding.shieldDamage = boss.lastShieldDamage;
        if (shields[binding.shield]?.applied <= time) return null;
      }
    }
    if (time == null || time < this.cursor) return null;
    const samePhase = !live && this.active === boss.index && this.lastPhase === phase;
    if (this.active !== -1 && time - this.cursor >= LARGE_ADVANCE_MS) {
      const handoff = binding.track.gaps.some(([start, end]) => this.cursor <= start && end <= time);
      if (observed - this.seen < LARGE_ADVANCE_MS && handoff) return null;
      // The last displayed result may have reused an older HP observation.
      if (elapsedMs - this.shown <= 2000 || observed - this.seen <= 2000) {
        // The last hit before a cutscene can land just past the PB's downtime.
        this.paused = samePhase && !handoff;
        return null;
      }
      const prior = this.bindings.get(this.active)!.track;
      // Overlapping objectives can reach the same HP in a different order.
      // Waiting alone cannot turn an incidental hit into a phase handoff.
      if (
        prior !== binding.track &&
        binding.track.phases[0].curve[0].time <= prior.end &&
        (previous == null || observed - this.seen < LARGE_ADVANCE_MS) &&
        !sustainedAfter(boss, this.seen)
      )
        return null;
    }
    // During a mechanic, two nearly flat HP bars can sit a fraction apart.
    // Pause when fresh observations move the PB by under 100ms in 8s.
    // Once paused, require a full sample's progress before resuming.
    const idle = observed - this.lastCandidate > MAX_HP_GAP_MS;
    const paused = this.lastCandidate - this.advanced > MAX_HP_GAP_MS;
    this.lastCandidate = observed;
    if (this.active !== boss.index || live || idle || time - this.anchor >= (paused ? 1000 : 100)) {
      this.anchor = time;
      this.advanced = observed;
    } else if (observed - this.advanced > MAX_HP_GAP_MS) {
      this.paused = true;
      return null;
    }
    if (replacement) this.bindings.delete(previous);
    if (previous !== boss.index) {
      this.claimed.set(binding.track, boss.index);
      this.bindings.set(boss.index, binding);
    }
    // Other combat packets can advance the clock without a new boss observation.
    this.paused = samePhase && observed === this.seen && time === this.cursor && elapsedMs > observed;
    this.active = boss.index;
    this.lastPhase = live ? undefined : phase;
    this.cursor = time;
    this.seen = observed;
    this.shown = elapsedMs;
    return { timeSeconds: time / 1000, bossHpPercent: ratio * 100, hpBars: boss.hpBars, shieldPercent };
  }
}
