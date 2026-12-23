export interface EncounterEvent {
  event: string;
  payload: Encounter;
}

export interface PartyEvent {
  event: string;
  payload?: string[][];
}

export interface ZoneChangeEvent {
  event: string;
  payload?: string;
}

export interface NinevehEvent {
  event: string;
  payload: NinevehConnectionInfo[];
}

export interface NinevehConnectionInfo {
  id: string;
  remote_addr: string;
  remote_port: number;
}

export interface Encounter {
  lastCombatPacket: number;
  fightStart: number;
  localPlayer: string;
  entities: Record<string, Entity>;
  currentBossName: string;
  currentBoss: Entity | null;
  encounterDamageStats: EncounterDamageStats;
  duration: number;
  reset: boolean;
  difficulty?: string;
  favorite: boolean;
  cleared: boolean;
  bossOnlyDamage: boolean;
  sync?: string;
  region?: string;
  localSupportBuffs?: SupportBuffSummary;
}

export interface SupportBuffSummary {
  ap: number;
  brand: number;
  identity: number;
  hyper: number;
}

export interface EncountersOverview {
  encounters: Array<EncounterPreview>;
  totalEncounters: number;
}

export interface EncounterPreview {
  id: number;
  fightStart: number;
  bossName: string;
  duration: number;
  classes: Array<number>;
  names: Array<string>;
  difficulty?: string;
  localPlayer: string;
  myDps: number;
  favorite: boolean;
  cleared: boolean;
  spec?: string;
  supportAp?: number;
  supportBrand?: number;
  supportIdentity?: number;
  supportHyper?: number;
  udps?: number;
  myRdps?: number;
  myNdps?: number;
}

export interface PersonalBest {
  id: number;
  fightStart: number;
  difficulty?: string;
  isSupport: boolean;
  ndpsAverage?: number[];
  dpsAverage?: number[];
  curveEndSeconds?: number;
  bossHpLog?: Record<string, Array<BossHpLog>>;
  buffPerformance?: number;
  bossTimeline?: BossTimeline;
  finalDps?: number;
}

export interface BossTimeline {
  version: number;
  bosses: BossTrack[];
  interrupted: boolean;
  invalid: boolean;
  transitions: [number, number][];
}

export interface BossTrack {
  npcId: number;
  maxHp: number;
  hpBars: number;
  ownerIndex: number | null;
  firstSeen: number;
  lastSeen: number;
  death: number | null;
  removal: number | null;
  hp: [number, number, number][];
  maxHpChanges: [number, number][];
  casts: [number, number][];
  shields: BossShield[];
  shieldDamage?: [number, number][];
}

export interface BossShield {
  effectId: number;
  applied: number;
  initial: number | null;
  updates: [number, number][];
  removed: number | null;
  reason: number | null;
}

export interface LiveBoss {
  index: number;
  npcId: number;
  guardian?: boolean;
  name: string;
  hpBars: number;
  firstSeen: number;
  ownerIndex?: number;
  maxHp: number;
  hp: [number, number, number][];
  death?: number;
  rise?: [number, number, number];
  casts?: [number, number][];
  shields?: { effectId: number; applied: number; initial?: number; balance?: number }[];
  lastShieldDamage?: number;
}

export interface CharacterStatistics {
  character: StatisticsCharacter;
  summary: CharacterStatisticsSummary;
  trends: CharacterStatisticsTrend[];
  raids: RaidStatisticsRow[];
  recentBests: RecentBestEncounter[];
  unavailable: CharacterStatisticsUnavailable;
}

export interface StatisticsCharacter {
  name: string;
  classId: number;
  maxGearScore: number;
  spec?: string;
}

export interface CharacterStatisticsSummary {
  attempts: number;
  clears: number;
  wipes: number;
  clearRate: number;
  bestDps?: number;
  bestRdps?: number;
  bestNdps?: number;
  medianDps?: number;
  p75Dps?: number;
  p75Rdps?: number;
  p75Ndps?: number;
  medianRdps?: number;
  medianNdps?: number;
  medianUdps?: number;
  medianDuration?: number;
  support?: SupportStatisticsSummary;
}

export interface SupportStatisticsSummary {
  logs: number;
  ap?: number;
  brand?: number;
  identity?: number;
  hyper?: number;
  medianContribution?: number;
  bestContribution?: number;
}

export interface CharacterStatisticsTrend {
  startTime: number;
  attempts: number;
  clears: number;
  medianDps?: number;
  bestDps?: number;
  support?: SupportStatisticsSummary;
}

export interface RaidStatisticsRow {
  bossName: string;
  difficulty?: string;
  attempts: number;
  clears: number;
  clearRate: number;
  medianDps?: number;
  bestDps?: number;
  medianRdps?: number;
  bestRdps?: number;
  medianNdps?: number;
  bestNdps?: number;
  medianDuration?: number;
  lastClear?: number;
  support?: SupportStatisticsSummary;
}

export interface RecentBestEncounter {
  id: number;
  fightStart: number;
  bossName: string;
  duration: number;
  difficulty?: string;
  myDps: number;
  myRdps?: number;
  myNdps?: number;
  supportContribution?: number;
}

export interface CharacterStatisticsUnavailable {
  rdpsLogs: number;
  supportLogs: number;
}

export interface RaidProgressionStatistics {
  summary: RaidProgressionSummary;
  gates: RaidProgressionGate[];
  pulls: RaidProgressionPull[];
  players: RaidProgressionPlayer[];
  groups: RaidProgressionGroup[];
}

export interface RaidProgressionGroup {
  key: string;
  parties: RaidProgressionGroupParty[];
  pulls: number;
}

export interface RaidProgressionGroupParty {
  number: number;
  members: RaidProgressionGroupMember[];
}

export interface RaidProgressionGroupMember {
  name: string;
  classId: number;
}

export interface RaidProgressionRange {
  firstPull?: number;
  firstClear?: number;
}

export interface RaidProgressionSummary {
  attempts: number;
  clears: number;
  wipes: number;
  clearRate: number;
  firstPull?: number;
  lastPull?: number;
  firstClear?: number;
  firstClearDuration?: number;
  totalDuration: number;
  averageDuration?: number;
  averageTeamDps?: number;
  averageDamageTaken?: number;
  averageDeaths?: number;
  bestProgressBars?: number;
  bestProgressPercent?: number;
  bestProgressBossName?: string;
}

export interface RaidProgressionGate {
  gate: string;
  attempts: number;
  clears: number;
  clearRate: number;
  bestProgressBars?: number;
  bestProgressPercent?: number;
  bestProgressBossName?: string;
  medianDuration?: number;
  fastestClear?: number;
  firstClear?: number;
  averageTeamDps?: number;
  averageDeaths?: number;
}

export interface RaidProgressionPull {
  id: number;
  fightStart: number;
  gate: string;
  bossName: string;
  difficulty?: string;
  duration: number;
  cleared: boolean;
  teamDps: number;
  damageTaken: number;
  deaths: number;
  progressBars?: number;
  progressPercent?: number;
  localPlayer: string;
  playerCount: number;
}

export interface RaidProgressionPlayer {
  name: string;
  classId: number;
  class: string;
  spec?: string;
  isSupport: boolean;
  pulls: number;
  clears: number;
  clearRate: number;
  averageDps?: number;
  bestDps?: number;
  averageRdps?: number;
  averageNdps?: number;
  averageDamageTaken?: number;
  totalDeaths: number;
  deathsPerPull: number;
  totalCounters: number;
  countersPerPull: number;
  averageDamageReduced?: number;
  totalDamageShielded: number;
  averageSupportAp?: number;
  averageSupportContribution?: number | null;
  averageSupportBrand?: number;
  averageSupportIdentity?: number;
  averageSupportHyper?: number;
  lastSeen: number;
}

export interface EncounterDamageStats {
  totalDamageDealt: number;
  topDamageDealt: number;
  totalDamageTaken: number;
  topDamageTaken: number;
  dps: number;
  mostDamageTakenEntity: MostDamageTakenEntity;
  buffs: { [key: number]: StatusEffect };
  debuffs: { [key: number]: StatusEffect };
  totalShielding: number;
  totalEffectiveShielding: number;
  appliedShieldBuffs: { [key: number]: StatusEffect };
  misc?: EncounterMisc;
  bossHpLog: { [key: string]: Array<BossHpLog> };
  staggerStats?: StaggerStats;
}

export interface EncounterMisc {
  bossProgress?: LiveBoss[];
  staggerStats?: StaggerStats;
  bossHpLog?: { [key: string]: Array<BossHpLog> };
  partyInfo?: PartyInfo;
  rdpsValid?: boolean;
  rdpsMessage?: string;
  region?: string;
  intermissionStart?: number;
  intermissionEnd?: number;
  contributionSplits?: ContributionSplit[];
}

export interface NpcWindowDamageMetrics {
  domination: StatDamageContribution;
  brokenBone: StatDamageContribution;
  npcDamageTaken: StatDamageContribution;
  staggerCombatEffect: StatDamageContribution;
  trackedHits: number;
  incompleteHits: number;
  missingStaggerHits: number;
  missingDominationHits: number;
  missingWeaknessHits: number;
}

// Keep bit values synchronized with live/npc_windows.rs.
export enum NpcDamageAttribution {
  None = 0,
  BrokenBone = 1 << 0,
  Domination = 1 << 1,
  DamageTaken = 1 << 2,
  CombatEffects = 1 << 3
}

export interface ContributionSplit {
  npcWindows?: NpcWindowDamageMetrics;
  atropineDamageBonus?: StatDamageContribution;
  attributeAtropineAttackPowerToPotion?: boolean;
  npcDamageAttribution?: NpcDamageAttribution;
  name: string;
  partyNumber?: number;
  damageSplitByName: Record<string, number>;
  damageDoneByEntitySkillGroup: Record<string, Record<string, number>>;
  damageIncreaseByEntitySkillGroup: Record<string, Record<string, number>>;
  damageDoneWithoutUltimateAwakening: number;
  hyperAwakeningDamage: number;
  damageDoneWithoutCrits: number;
  damageDoneWithAllCrits: number;
  damageDoneWithAverageCrits: number;
  damageDoneFromCrits?: number;
  damageDoneVariance?: number;
  criticalHitRateAdjustedDamageRaw: number;
  criticalHitRateAdjustedDamageRawCapped: number;
  additionalDamage1percentDamage?: StatDamageContribution;
  criticalHitRate1percentDamage?: StatDamageContribution;
  criticalDamageRate1percentDamage?: StatDamageContribution;
  evoDamage1percentDamage?: StatDamageContribution;
  weaponPower1000Damage?: StatDamageContribution;
  weaponPower1percentDamage?: StatDamageContribution;
  attackPower1000Damage?: StatDamageContribution;
  attackPower1percentDamage?: StatDamageContribution;
  mainStat1000Damage?: StatDamageContribution;
  raidCaptainEfficiency?: StatDamageContribution;
  bluntThornEfficiency?: StatDamageContribution;
  bluntThornDamageGain?: StatDamageContribution;
  supersonicBreakthroughEfficiency?: StatDamageContribution;
  standingStrikerEfficiency?: StatDamageContribution;
  standingStrikerDamageGain?: StatDamageContribution;
}

export interface StatDamageContribution {
  damageDoneByStat: number;
  damageDoneByStatPlusValue: number;
}

export interface PartyInfo {
  [key: string]: Array<string>;
}

export class BossHpLog {
  time: number;
  hp: number;
  p: number;

  constructor(time: number, hp: number, p: number) {
    this.time = time;
    this.hp = hp;
    this.p = p;
  }
}

export interface StaggerStats {
  log: Array<[number, number]>;
  average: number;
  staggersPerMin: number;
}

export interface MostDamageTakenEntity {
  name: string;
  damageTaken: number;
}

export interface Entity {
  lastUpdate: number;
  id: number;
  npcId: number;
  hpBars?: number;
  name: string;
  characterId: string;
  entityType: EntityType;
  classId: number;
  class: string;
  gearScore: number;
  currentHp: number;
  maxHp: number;
  currentShield: number;
  isDead: boolean;
  skills: Record<number, Skill>;
  damageStats: DamageStats;
  skillStats: SkillStats;
  engravingData?: Array<string>;
  arkPassiveActive?: boolean;
  arkPassiveData?: ArkPassiveData;
  spec?: string;
  loadoutHash?: string;
  combatPower?: number;
}

export interface ArkPassiveData {
  evolution?: Array<ArkPassiveNode>;
  enlightenment?: Array<ArkPassiveNode>;
  leap?: Array<ArkPassiveNode>;
  arkGridOrder?: ArkGridOrder;
}

export interface ArkGridOrder {
  sun?: number;
  moon?: number;
  star?: number;
}

export interface ArkPassiveNode {
  id: number;
  lv: number;
}

export interface Skill {
  id: number;
  name: string;
  icon: string;
  totalDamage: number;
  maxDamage: number;
  maxDamageCast: number;
  buffedBy: { [key: number]: number };
  debuffedBy: { [key: number]: number };
  buffedBySupport: number;
  buffedByIdentity: number;
  buffedByHat: number;
  debuffedBySupport: number;
  casts: number;
  interrupts?: SkillInterrupts;
  hits: number;
  crits: number;
  critTiers?: [hits: number, damage: number][];
  adjustedCrit?: number;
  critDamage: number;
  backAttacks: number;
  frontAttacks: number;
  backAttackDamage: number;
  frontAttackDamage: number;
  dps: number;
  castLog: Array<number>;
  tripodIndex?: Tripod;
  tripodLevel?: Tripod;
  gemCooldown?: number;
  gemDamage?: number;
  gemTier?: number;
  gemTierDmg?: number;
  skillCastLog: Array<SkillCast>;
  isHyperAwakening?: boolean;
  special?: boolean; // if special, this skill is not modifiable by buffs or crits
  timeAvailable?: number; // the total time in milliseconds this skill was off cooldown during the encounter
  stagger: number;
  rdpsReceived: Record<number, Record<number, number>>; // legacy bdps type -> buffedBy skill -> damage
  rdpsContributed: Record<number, number>; // legacy udps type -> amount
  rdpsDamageReceived: number; // total rdps received from party members
  rdpsDamageReceivedSupport: number; // rdps received from support buffs
}

export interface SkillCast {
  timestamp: number;
  last: number;
  hits: SkillHit[];
}

export interface SkillHit {
  timestamp: number;
  damage: number;
  unbuffedDamage?: number;
  stagger?: number;
  crit: boolean;
  criticalTier?: number;
  backAttack: boolean;
  frontAttack: boolean;
  buffedBy: number[];
  debuffedBy: number[];
  rdpsDamageReceived: number;
  rdpsDamageReceivedSupport: number;
}

export interface Tripod {
  first: number;
  second: number;
  third: number;
}

export interface DamageStats {
  npcWindowIncompleteHits?: number;
  npcWindowTrackedHits?: number;
  rdpsDamageReceivedNpc?: number;
  rdpsDamageReceivedAtropine?: number;
  damageDealt: number;
  damageTaken: number;
  hyperAwakeningDamage?: number;
  buffedBy: { [key: number]: number };
  debuffedBy: { [key: number]: number };
  buffedBySupport: number;
  buffedByIdentity: number;
  buffedByHat?: number;
  debuffedBySupport: number;
  backAttackDamage: number;
  frontAttackDamage: number;
  critDamage: number;
  shieldsGiven: number;
  shieldsReceived: number;
  damageAbsorbed: number;
  damageAbsorbedOnOthers: number;
  shieldsGivenBy: { [key: number]: number };
  shieldsReceivedBy: { [key: number]: number };
  damageAbsorbedBy: { [key: number]: number };
  damageAbsorbedOnOthersBy: { [key: number]: number };
  deaths: number;
  deathTime: number;
  deathInfo?: DeathInfo[];
  dps: number;
  damagePerSecond?: number[];
  dpsAverage?: number[];
  ndpsAverage?: number[];
  dpsRolling10sAvg?: number[];
  rdpsDamageReceived: number;
  rdpsDamageReceivedSupport: number;
  rdpsDamageGiven: number;
  incapacitations: IncapacitatedEvent[];
  stagger: number;
  unbuffedDamage: number;
  unbuffedDps: number;

  [key: string]: any;
}

export interface DeathInfo {
  deathTime: number;
  deadFor?: number;
}

export interface SkillInterrupts {
  paralysis: number;
  push: number;
  crowdControl: number;
  grab: number;
  other: number;
}

export interface SkillStats {
  casts: number;
  interrupts?: SkillInterrupts;
  hits: number;
  crits: number;
  backAttacks: number;
  frontAttacks: number;
  counters: number;
  identityStats?: string;
}

export type IdentityLogTypeValue = number | [number, number] | [number, number, number];
export type IdentityLogType = Array<[number, IdentityLogTypeValue]>;

export interface IdentityStats {
  log: IdentityLogType;
  average: number;
  cardDraws?: { [key: number]: number };
}

export interface StatusEffect {
  [x: string]: any;

  target: StatusEffectTarget;
  category: string;
  buffCategory: string;
  buffType: number;
  uniqueGroup: number;
  source: StatusEffectSource;
}

export interface StatusEffectWithId {
  id: number;
  statusEffect: StatusEffect;
}

export interface SkillChartSupportDamage {
  buff: number;
  brand: number;
  identity: number;
}

export interface SkillCastInfo {
  skillId: number;
  cast: number;
}

export enum StatusEffectTarget {
  OTHER = "OTHER",
  SELF = "SELF",
  PARTY = "PARTY"
}

export interface StatusEffectSource {
  name: string;
  desc: string;
  icon: string;
  skill: SkillData | null;
  setName: string | null;
}

export interface SkillData {
  id: number;
  name: string;
  desc: string;
  classId: number;
  icon: string;
  summonIds: Array<number> | null;
  summonSourceSkill: Array<number> | null;
  sourceSkill: number | null;
}

export interface IdentityEvent {
  gauge1: number;
  gauge2: number;
  gauge3: number;
  timestamp: number;
}

export interface StaggerEvent {
  current: number;
  max: number;
}

export interface IncapacitatedEvent {
  type: IncapacitationEventType;
  timestamp: number;
  duration: number;
}

export enum IncapacitationEventType {
  FALL_DOWN = "FALL_DOWN",
  CROWD_CONTROL = "CROWD_CONTROL",
  GRAB = "GRAB",
  PARALYSIS = "PARALYSIS"
}

export enum EntityType {
  UNKNOWN = "UNKNOWN",
  MONSTER = "MONSTER",
  BOSS = "BOSS",
  GUARDIAN = "GUARDIAN",
  PLAYER = "PLAYER",
  NPC = "NPC",
  ESTHER = "ESTHER",
  NPC_BONUS = "NPC_BONUS",
  DARK_GRENADE = "DARK_GRENADE",
  ATROPINE = "ATROPINE"
}

export interface ClassColors {
  [key: string]: {
    color: string;
    defaultColor: string;
  };
}

export interface BossMap {
  [key: string]: number;
}

export enum MeterState {
  PARTY,
  PLAYER
}

export enum MeterTab {
  DAMAGE,
  RDPS,
  TANK,
  PARTY_BUFFS,
  SELF_BUFFS,
  IDENTITY,
  STAGGER,
  DETAILS,
  BOSS,
  SHIELDS
}

export enum ChartType {
  AVERAGE_DPS,
  ROLLING_DPS,
  SKILL_LOG,
  IDENTITY,
  STAGGER,
  BRAND_BUFF,
  AP_BUFF,
  IDENTITY_BUFF,
  HYPER_BUFF
}

export enum ShieldTab {
  GIVEN,
  RECEIVED,
  E_GIVEN,
  E_RECEIVED
}

export interface ClassMap {
  [key: number]: string;
}

export enum StatusEffectBuffTypeFlags {
  NONE = 0,
  DMG = 1,
  CRIT = 2,
  ATKSPEED = 4,
  MOVESPEED = 8,
  HP = 16,
  DEFENSE = 32,
  RESOURCE = 64,
  COOLDOWN = 128,
  STAGGER = 256,
  SHIELD = 512,
  ANY = 262144
}

export class BuffDetails {
  percentage: string;
  buffs: Array<Buff>;
  id: string;

  constructor() {
    this.percentage = "";
    this.buffs = [];
    this.id = "";
  }
}

export class Buff {
  icon: string;
  sourceIcon?: string;
  percentage: string;
  bonus?: number;

  constructor(icon: string, percentage: string, sourceIcon?: string) {
    this.icon = icon;
    this.sourceIcon = sourceIcon;
    this.percentage = percentage;
  }
}

export class ShieldDetails {
  total: number;
  buffs: Array<Shield>;
  id: string;

  constructor() {
    this.total = 0;
    this.buffs = [];
    this.id = "";
  }
}

export class Shield {
  id: number;
  icon: string;
  value: number;

  constructor(id: number, icon: string, value: number) {
    this.id = id;
    this.icon = icon;
    this.value = value;
  }
}

export class MiniSkill {
  name: string;
  icon: string;
  castLog: Array<number>;

  constructor(name: string, icon: string, castLog: Array<number>) {
    this.name = name;
    this.icon = icon;
    this.castLog = castLog;
  }
}

export class OpenerSkill {
  name: string;
  icon: string;

  constructor(name: string, icon: string) {
    this.name = name;
    this.icon = icon;
  }
}

export interface EncounterDbInfo {
  size: string;
  totalEncounters: number;
  totalEncountersFiltered: number;
}

export class SearchFilter {
  bosses: Set<string>;
  encounters: Set<string>;
  minDuration: number;
  favorite: boolean;
  cleared: boolean;
  difficulty: string;
  bossOnlyDamage: boolean;
  sort: string;
  order: number;

  constructor(minDuration = -1) {
    this.bosses = new Set();
    this.encounters = new Set();
    this.minDuration = minDuration;
    this.favorite = false;
    this.cleared = false;
    this.difficulty = "";
    this.bossOnlyDamage = false;
    this.sort = "id";
    this.order = 2;
  }
}

export interface PartyBuffs {
  parties: Array<Array<Entity>>;
  partyGroupedSynergies: Map<string, Set<string>>;
  partyPercentages: Array<number[]>;
  partyBuffs: Map<string, Map<string, Array<BuffDetails>>>;
}
