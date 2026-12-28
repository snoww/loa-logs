import { encounterMap, raidGates } from "#lib/constants/encounters.ts";
import { resolveLocalPlayerRole, supportBuffPerformance } from "#lib/constants/support.ts";
import type { Entity, PersonalBest, SupportBuffSummary } from "#lib/types.ts";
import type { PersonalBestMatch } from "#lib/utils/personalBestMatcher.ts";

export const UNICODE_MINUS = "\u2212";
const DPS_CURVE_STEP_SECONDS = 5;
export const BRELSHAZA_G6_MAX_HP_THRESHOLD = 100_000_000_000;

const AMBIGUOUS_BRELSHAZA_BOSS = "Phantom Legion Commander Brelshaza";

const gateBossesByGate: Record<string, string[]> = {};
for (const raid of Object.values(encounterMap)) {
  for (const [gate, bosses] of Object.entries(raid)) {
    gateBossesByGate[gate] = bosses;
  }
}

export interface GateMatch {
  gateKey: string;
  bosses: string[];
  bossMaxHpMin?: number;
  bossMaxHpMax?: number;
}

export interface PersonalBestCacheKeyInput {
  localPlayer: string;
  gateKey: string;
  bossNpcId: number;
  difficulty: string;
  isSupport: boolean;
  bossOnlyDamage: boolean;
}

export interface DpsPersonalBestComparison {
  kind: "dps";
  metric: "DPS" | "nDPS";
  liveDps: number;
  pbDps: number;
  deltaDps: number;
  deltaPercent: number;
  match: PersonalBestMatch | null;
  held?: boolean;
  logId: number;
  fightStart: number;
}

export interface SupportPersonalBestComparison {
  kind: "support";
  liveScore: number;
  pbScore: number;
  deltaScore: number;
  liveAp: number;
  liveBrand: number;
  liveIdentity: number;
  logId: number;
  fightStart: number;
}

export type PersonalBestComparison = DpsPersonalBestComparison | SupportPersonalBestComparison;

// Keep synchronized with normalize_boss_name in src-tauri/src/utils.rs.
export function normalizeBossName(bossName: string): string {
  switch (bossName) {
    case "Chaos Lightning Dragon Jade":
      return "Argeos";
    case "Vicious Argeos":
    case "Ruthless Lakadroff":
    case "Untrue Crimson Yoho":
    case "Despicable Skolakia":
      return "Behemoth, the Storm Commander";
    case "Krathios's Tail":
      return "Krathios";
    default:
      return bossName;
  }
}

export function resolveGateMatch(bossName: string, bossMaxHp?: number): GateMatch | null {
  if (!bossName) return null;

  const normalized = normalizeBossName(bossName);
  let gate: string | undefined;
  let bossMaxHpMin: number | undefined;
  let bossMaxHpMax: number | undefined;

  if (normalized === AMBIGUOUS_BRELSHAZA_BOSS) {
    if (bossMaxHp === undefined || bossMaxHp <= 0) {
      return null;
    }
    if (bossMaxHp <= BRELSHAZA_G6_MAX_HP_THRESHOLD) {
      gate = "Brelshaza G6";
      bossMaxHpMax = BRELSHAZA_G6_MAX_HP_THRESHOLD;
    } else {
      gate = "Act 2: Brelshaza G2";
      bossMaxHpMin = BRELSHAZA_G6_MAX_HP_THRESHOLD + 1;
    }
  } else {
    gate = raidGates[normalized] ?? raidGates[bossName];
    if (gate === "Act 2: Brelshaza G2") {
      bossMaxHpMin = BRELSHAZA_G6_MAX_HP_THRESHOLD + 1;
    }
  }

  const baseBosses = gate && gateBossesByGate[gate] ? gateBossesByGate[gate] : [];
  const bosses = new Set([...baseBosses, normalized, bossName]);
  if (normalized === "Krathios") bosses.add("Krathios's Tail");
  const match: GateMatch = {
    gateKey: gate && gateBossesByGate[gate] ? gate : normalized,
    bosses: Array.from(bosses).sort()
  };
  if (bossMaxHpMin !== undefined) {
    match.bossMaxHpMin = bossMaxHpMin;
  }
  if (bossMaxHpMax !== undefined) {
    match.bossMaxHpMax = bossMaxHpMax;
  }
  return match;
}

export function buildPersonalBestCacheKey(input: PersonalBestCacheKeyInput): string {
  const { localPlayer, gateKey, bossNpcId, difficulty, isSupport, bossOnlyDamage } = input;
  const npcId = gateBossesByGate[gateKey] ? 0 : bossNpcId;
  return JSON.stringify([localPlayer, gateKey, npcId, difficulty, isSupport, bossOnlyDamage]);
}

export interface PersonalBestLookupRequest<TCriteria> {
  key: string;
  criteria: TCriteria;
}

export class PersonalBestLookupController<TCriteria> {
  private cached?: { key: string; pb: PersonalBest | null };
  private readonly fetchPersonalBest: (criteria: TCriteria) => Promise<PersonalBest | null>;
  private readonly onResult: (pb: PersonalBest | null) => void;
  private readonly onError: (err: unknown) => void;
  private activeKey = "";
  private requestId = 0;

  constructor(
    fetchPersonalBest: (criteria: TCriteria) => Promise<PersonalBest | null>,
    onResult: (pb: PersonalBest | null) => void,
    onError: (err: unknown) => void
  ) {
    this.fetchPersonalBest = fetchPersonalBest;
    this.onResult = onResult;
    this.onError = onError;
  }

  sync(req: PersonalBestLookupRequest<TCriteria> | null, preserve = false): void {
    if (!req) {
      this.activeKey = "";
      this.requestId++;
      this.onResult(null);
      return;
    }

    if (this.activeKey === req.key) {
      return;
    }

    this.activeKey = req.key;
    const requestId = ++this.requestId;
    if (this.cached?.key === req.key) {
      this.onResult(this.cached.pb);
      return;
    }

    if (!preserve) this.onResult(null);
    this.fetchPersonalBest(req.criteria)
      .then((pb) => {
        if (requestId !== this.requestId) return;
        this.cached = { key: req.key, pb };
        this.onResult(pb);
      })
      .catch(this.onError);
  }

  invalidate(): void {
    this.cached = undefined;
    this.activeKey = "";
    this.requestId++;
  }
}

export function getActiveFightDurationMs(
  durationMs: number,
  fightStart?: number,
  intermissionStart?: number,
  intermissionEnd?: number
): number {
  if (durationMs <= 0) {
    return 0;
  }
  if (fightStart === undefined || fightStart <= 0 || intermissionStart === undefined) {
    return durationMs;
  }
  const nowMs = fightStart + durationMs;
  const pauseStart = Math.max(intermissionStart, fightStart);
  const pauseEnd = intermissionEnd !== undefined ? Math.min(nowMs, intermissionEnd) : nowMs;
  const pausedMs = pauseEnd > pauseStart ? pauseEnd - pauseStart : 0;
  return Math.max(durationMs - pausedMs, 0);
}

export function interpolateCurveAtTime(
  curve: ReadonlyArray<number>,
  timeSeconds: number,
  stepSeconds = DPS_CURVE_STEP_SECONDS,
  curveEndSeconds?: number
): number | null {
  if (curve.length === 0 || !Number.isFinite(timeSeconds) || stepSeconds <= 0) {
    return null;
  }
  if (timeSeconds <= 0 || curve.length === 1) {
    return curve[0];
  }

  const hasTailSample =
    curveEndSeconds !== undefined &&
    Number.isFinite(curveEndSeconds) &&
    curve.length >= 2 &&
    curveEndSeconds > (curve.length - 2) * stepSeconds &&
    curveEndSeconds < (curve.length - 1) * stepSeconds;

  if (hasTailSample) {
    const lastRegularIndex = curve.length - 2;
    const lastRegularTime = lastRegularIndex * stepSeconds;
    if (timeSeconds >= curveEndSeconds) {
      return curve[curve.length - 1];
    }
    if (timeSeconds > lastRegularTime) {
      const frac = (timeSeconds - lastRegularTime) / (curveEndSeconds - lastRegularTime);
      return curve[lastRegularIndex] + frac * (curve[curve.length - 1] - curve[lastRegularIndex]);
    }
  }

  const maxRegularIndex = hasTailSample ? curve.length - 2 : curve.length - 1;
  const position = timeSeconds / stepSeconds;
  if (position >= maxRegularIndex) {
    return curve[maxRegularIndex];
  }
  const index = Math.floor(position);
  const frac = position - index;
  return curve[index] + frac * (curve[index + 1] - curve[index]);
}

export function evaluatePersonalBest(input: {
  pb: PersonalBest;
  entity: Pick<Entity, "name" | "classId" | "spec">;
  damageDealt: number;
  baseDamage: number;
  durationMs: number;
  fightStart?: number;
  intermissionStart?: number;
  intermissionEnd?: number;
  rdpsValid?: boolean;
  match: PersonalBestMatch | null;
  pausedComparison?: PersonalBestComparison | null;
  cleared: boolean;
  localSupportBuffs?: SupportBuffSummary | null;
}): PersonalBestComparison | null {
  const {
    pb,
    entity,
    damageDealt,
    baseDamage,
    durationMs,
    fightStart,
    intermissionStart,
    intermissionEnd,
    rdpsValid,
    match,
    pausedComparison,
    cleared,
    localSupportBuffs
  } = input;

  const liveRole = resolveLocalPlayerRole(entity);
  if (!liveRole || pb.isSupport !== (liveRole === "support")) {
    return null;
  }

  if (pb.isSupport) {
    if (pb.buffPerformance === undefined || pb.buffPerformance <= 0 || !localSupportBuffs) {
      return null;
    }
    const liveScore =
      supportBuffPerformance(localSupportBuffs.ap, localSupportBuffs.brand, localSupportBuffs.identity) * 100;
    const pbScore = pb.buffPerformance * 100;
    const deltaScore = liveScore - pbScore;
    return {
      kind: "support",
      liveScore,
      pbScore,
      deltaScore,
      liveAp: localSupportBuffs.ap * 100,
      liveBrand: localSupportBuffs.brand * 100,
      liveIdentity: localSupportBuffs.identity * 100,
      logId: pb.id,
      fightStart: pb.fightStart
    };
  }

  const useNdps = !!pb.ndpsAverage?.length;
  if (useNdps && rdpsValid === false) {
    return null;
  }

  // Keep the damage, duration and PB position from the same observation.
  if (!cleared && pausedComparison?.kind === "dps" && pausedComparison.match) {
    return match || pausedComparison.held ? pausedComparison : { ...pausedComparison, held: true };
  }

  const damage = useNdps ? baseDamage : damageDealt;
  let liveDps: number;
  let pbDps: number;
  if (cleared) {
    if (!pb.finalDps || pb.finalDps <= 0 || durationMs <= 0) return null;
    // Match saved ranking, which subtracts completed intermissions and divides by whole seconds.
    const pause = intermissionStart != null && intermissionEnd != null ? intermissionEnd - intermissionStart : 0;
    liveDps = Math.trunc(damage / Math.max(1, Math.floor((durationMs - pause) / 1000)));
    pbDps = pb.finalDps;
  } else {
    const activeDurationMs = getActiveFightDurationMs(durationMs, fightStart, intermissionStart, intermissionEnd);
    const curve = useNdps ? pb.ndpsAverage : pb.dpsAverage;
    if (!match || !curve || activeDurationMs <= 0) return null;
    const value = interpolateCurveAtTime(curve, match.timeSeconds, DPS_CURVE_STEP_SECONDS, pb.curveEndSeconds);
    if (value === null || value <= 0) return null;
    liveDps = Math.round(damage / (activeDurationMs / 1000));
    pbDps = value;
  }
  const deltaDps = liveDps - pbDps;
  const deltaPercent = (deltaDps / pbDps) * 100;

  return {
    kind: "dps",
    metric: useNdps ? "nDPS" : "DPS",
    liveDps,
    pbDps,
    deltaDps,
    deltaPercent,
    match: cleared ? null : match,
    logId: pb.id,
    fightStart: pb.fightStart
  };
}

export function formatSignedFixed(value: number, digits = 1, suffix = ""): string {
  const sign = value < 0 ? UNICODE_MINUS : "+";
  return `${sign}${Math.abs(value).toFixed(digits)}${suffix}`;
}

export function formatSignedAbbreviated(value: number, abbreviate: (n: number) => string): string {
  const sign = value < 0 ? UNICODE_MINUS : "+";
  return `${sign}${abbreviate(Math.abs(value))}`;
}

export function formatPbLogMeta(logId: number, fightStart: number): string {
  const parts = [`PB #${logId}`];
  if (fightStart > 0) {
    const dayMs = 24 * 60 * 60 * 1000;
    const days = Math.max(0, Math.floor((Date.now() - fightStart) / dayMs));
    parts.push(days === 0 ? "<1 day ago" : `${days} ${days === 1 ? "day" : "days"} ago`);
  }
  return parts.join(" \u00b7 ");
}
