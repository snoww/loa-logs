import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { relaunch } from "@tauri-apps/plugin-process";

import type { AppSettings, OverlayGeometry } from "./settings";
import type {
  Encounter,
  CharacterStatistics,
  EncounterDbInfo,
  EncounterEvent,
  EncountersOverview,
  IdentityEvent,
  NinevehEvent,
  PersonalBest,
  RaidProgressionRange,
  RaidProgressionStatistics,
  PartyEvent,
  ZoneChangeEvent
} from "./types";

export const BETA_MODAL_KEY = "betaPopupShown";

export const NINEVEH_MIGRATION_MODAL_KEY = "ninevehMigrationModalShown";

export const getAppVersion = async (): Promise<string> => `v${await getVersion()}`;

export const openUrl = (url: string): Promise<void> => invoke("open_url", { url });

export enum Window {
  Logs,
  Meter
}

export const toggleWindow = (window: Window): Promise<void> => {
  if (window === Window.Logs) {
    return invoke("toggle_logs_window");
  }

  return invoke("toggle_meter_window");
};

export const setMeterMode = (mini: boolean): Promise<void> => invoke("set_meter_mode", { mini });

export const showMeterWithoutFocus = (): Promise<void> => invoke("show_meter_without_focus");

export const meterShowRevision = (): Promise<number> => invoke("meter_show_revision");

export const autoHideMeter = (revision: number): Promise<void> => invoke("auto_hide_meter", { revision });

export const openMostRecentEncounter = (): Promise<void> => invoke("open_most_recent_encounter");

export const checkStartOnBoot = (): Promise<boolean> => invoke("check_start_on_boot");

export const checkLoaRunning = (): Promise<boolean> => invoke("check_loa_running");

export const toggleEncounterFavorite = (id: number): Promise<boolean> => invoke("toggle_encounter_favorite", { id });

export const setClickthrough = (set: boolean): Promise<void> => invoke("set_clickthrough", { set });

export const isMiniOverlayActive = (): Promise<boolean> => invoke("is_mini_overlay_active");

export const configureMiniOverlay = (edit: boolean, geometry: OverlayGeometry): Promise<void> =>
  invoke("configure_mini_overlay", { edit, geometry });

export const saveSettings = (settings: AppSettings): Promise<void> => invoke("save_settings", { settings });

export const getSettings = (): Promise<AppSettings> => invoke("get_settings");

export const getDbInfo = (minDuration: number): Promise<EncounterDbInfo> => invoke("get_db_info", { minDuration });

export const openDbPath = (): Promise<void> => invoke("open_db_path");

export const setStartOnBoot = (set: boolean): Promise<void> => invoke("set_start_on_boot", { set });

export const setAlwaysOnTop = (enabled: boolean): Promise<void> => {
  if (enabled) {
    return invoke("enable_aot");
  }

  return invoke("disable_aot");
};

export const writeLog = (message: string): Promise<void> => invoke("write_log", { message });

export const checkBetaUpdate = (): Promise<{ version: string; body?: string } | null> => invoke("check_beta_update");

export const installBetaUpdate = (): Promise<void> => invoke("install_beta_update");

export const installStableUpdate = (): Promise<void> => invoke("install_stable_update");

export const optimizeDatabase = (): Promise<void> => invoke("optimize_database");

export const startLoaProcess = (): Promise<void> => invoke("start_loa_process");

export const checkNinevehRunning = (): Promise<boolean> => invoke("check_nineveh_running");

export const stopNineveh = (): Promise<void> => invoke("stop_nineveh");

interface LoadEncountersCriteria {
  page: number;
  pageSize: number;
  search: string;
  filter: {
    minDuration?: number;
    bosses?: string[];
    cleared?: boolean;
    favorite?: boolean;
    difficulty?: string;
    sort?: string;
    order?: "asc" | "desc";
    raidsOnly?: boolean;
    localPlayer?: string;
  };
}

export const loadEncountersPreview = (criteria: LoadEncountersCriteria): Promise<EncountersOverview> =>
  invoke("load_encounters_preview", { ...criteria });

export interface CharacterInfo {
  name: string;
  classId: number;
  maxGearScore: number;
  spec?: string;
}

export const getLocalCharacters = (): Promise<CharacterInfo[]> => invoke("get_local_characters");

export interface CharacterStatisticsCriteria {
  character: CharacterInfo;
  range: "current_week" | "previous_week" | "last4_weeks" | "last8_weeks" | "all";
  mode: "damage" | "support";
  damageType?: "dps" | "ndps" | "rdps";
  bossToRaid?: Record<string, string>;
  startTime?: number;
  endTime?: number;
  bosses?: string[];
  excludedBosses?: string[];
  includedSpecs?: string[];
  excludedSpecs?: string[];
  difficulty?: string;
  minDuration?: number;
}

export const getCharacterStatistics = (criteria: CharacterStatisticsCriteria): Promise<CharacterStatistics> =>
  invoke("get_character_statistics", { criteria });

export interface RaidProgressionCriteria {
  range: CharacterStatisticsCriteria["range"];
  bossToRaid?: Record<string, string>;
  bossOrder?: Record<string, number>;
  startTime?: number;
  endTime?: number;
  bosses?: string[];
  lastGateBosses?: string[];
  difficulty?: string;
  minDuration?: number;
  groupKeys?: string[];
}

export interface RaidProgressionRangeCriteria {
  bosses?: string[];
  lastGateBosses?: string[];
  difficulty?: string;
  minDuration?: number;
}

export const getRaidProgressionRange = (criteria: RaidProgressionRangeCriteria): Promise<RaidProgressionRange> =>
  invoke("get_raid_progression_range", { criteria });

export const getRaidProgressionStatistics = (criteria: RaidProgressionCriteria): Promise<RaidProgressionStatistics> =>
  invoke("get_raid_progression_statistics", { criteria });

export interface PersonalBestCriteria {
  localPlayer: string;
  bosses: string[];
  bossNpcId: number;
  difficulty: string;
  isSupport: boolean;
  bossOnlyDamage: boolean;
  bossMaxHpMin?: number;
  bossMaxHpMax?: number;
}

export const getPersonalBest = (criteria: PersonalBestCriteria): Promise<PersonalBest | null> =>
  invoke("get_personal_best", { criteria });

type UploadLogResult =
  | { status: "uploaded"; id: string }
  | { status: "skipped" | "rejected"; message: string }
  | { status: "unauthorized" | "failed" };

export const uploadLog = (id: number, accessToken: string, refreshSupportedBosses: boolean): Promise<UploadLogResult> =>
  invoke("upload_log", { id, accessToken, refreshSupportedBosses });

export const checkAccessToken = (accessToken: string): Promise<boolean> =>
  invoke("check_access_token", { accessToken });

export type DeleteEncountersArgs =
  | {
      type: "all";
      keepFavorites: boolean;
    }
  | {
      type: "ids";
      ids: number[];
    }
  | {
      type: "uncleared";
      keepFavorites: boolean;
    }
  | {
      type: "duration";
      keepFavorites: boolean;
      minDuration: number;
    }
  | {
      type: "before";
      keepFavorites: boolean;
      before: number;
    };

export const deleteEncounters = (args: DeleteEncountersArgs): Promise<void> => {
  switch (args.type) {
    case "all":
      return invoke("delete_all_encounters", args);
    case "ids":
      return invoke("delete_encounters", args);
    case "uncleared":
      return invoke("delete_all_uncleared_encounters", args);
    case "duration":
      return invoke("delete_encounters_below_min_duration", args);
    case "before":
      return invoke("delete_encounters_before", args);
  }

  return Promise.resolve();
};

export const deleteEncounter = (id: string): Promise<void> => invoke("delete_encounter", { id });

export const setBlur = (enabled: boolean): Promise<void> => {
  if (enabled) {
    return invoke("enable_blur");
  }

  return invoke("disable_blur");
};

export const relaunchApp = async () => {
  await invoke("unload_driver");
  await invoke("remove_driver");
  await relaunch();
};

export const getSyncCandidates = (forceResync: boolean): Promise<number[]> =>
  invoke("get_sync_candidates", { forceResync });

export const loadEncounter = (id: string): Promise<Encounter> => invoke("load_encounter", { id });

export const getLastEncounterVersion = (): Promise<string | null> => invoke("get_last_encounter_version");

export const toggleMeterPause = (): Promise<void> => emit("toggle-meter-pause");

export const saveRequest = (): Promise<void> => emit("save-request");

export const resetRequest = (): Promise<void> => emit("reset-request");

export const emitDetailsRequest = (): Promise<void> => emit("emit-details-request");

export const ninevehStateRequest = (): Promise<void> => emit("nineveh-update-request");

export const setBossOnlyDamage = (enabled: boolean): Promise<void> => emit("boss-only-damage-request", enabled);

export const onLatestEncounter = (handler: (event: any) => void) => listen("show-latest-encounter", handler);

export const onRedirectUrl = (handler: (event: any) => void) => listen("redirect-url", handler);

export function listenToMeterEvents(registrations: Promise<UnlistenFn>[]) {
  const handles: UnlistenFn[] = [];
  let disposed = false;
  for (const registration of registrations) {
    registration.then((unlisten) => {
      if (disposed) unlisten();
      else handles.push(unlisten);
    }, console.error);
  }
  return () => {
    disposed = true;
    for (const unlisten of handles) unlisten();
  };
}

export const onIdentityUpdate = (handler: (event: IdentityEvent) => void) =>
  listen<IdentityEvent>("identity-update", (event) =>
    handler({
      ...event.payload,
      timestamp: +Date.now()
    })
  );

export const onEncounterUpdate = async (handler: (event: EncounterEvent) => void) => {
  const webview = (
    window as typeof window & {
      chrome?: {
        webview?: {
          addEventListener(type: "message", handler: (event: MessageEvent<EncounterEvent>) => void): void;
          removeEventListener(type: "message", handler: (event: MessageEvent<EncounterEvent>) => void): void;
        };
      };
    }
  ).chrome?.webview;

  if (!webview) return listen<Encounter>("encounter-update", handler);

  const listener = (event: MessageEvent<EncounterEvent>) => {
    if (event.data?.event === "encounter-update") handler(event.data);
  };
  webview.addEventListener("message", listener);
  return () => webview.removeEventListener("message", listener);
};

export const onPartyUpdate = (handler: (event: PartyEvent) => void) => listen("party-update", handler);

export const onInvalidDamage = (handler: () => void) => listen("invalid-damage", handler);

export const onZoneChange = (handler: (event: ZoneChangeEvent) => void) => listen("zone-change", handler);

export const onRaidStart = (handler: () => void) => listen("raid-start", handler);

export const onResetEncounter = (handler: () => void) => listen("reset-encounter", handler);

export const onToggleMeterPause = (handler: () => void) => listen("toggle-meter-pause", handler);

export const onSaveEncounter = (handler: () => void) => listen("save-encounter", handler);

export const onPhaseTransition = (handler: (event: { payload: number }) => void) => listen("phase-transition", handler);

export const onAdmin = (handler: () => void) => listen("admin", handler);

export const onClearEncounter = (handler: (event: { payload: number }) => void) => listen("clear-encounter", handler);

export const onEncountersDeleted = (handler: () => void) => listen("encounters-deleted", handler);

export const onNinevehUpdate = (handler: (event: NinevehEvent) => void) => listen("nineveh-update", handler);

export const onBannedEvent = (handler: () => void) => listen("banned-event", handler);
