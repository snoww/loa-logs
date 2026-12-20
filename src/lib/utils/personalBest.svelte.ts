import { onMount } from "svelte";

import {
  getPersonalBest,
  onClearEncounter,
  onEncountersDeleted,
  writeLog,
  type PersonalBestCriteria
} from "#lib/api.ts";
import { resolveLocalPlayerRole } from "#lib/constants/support.ts";
import type { EncounterState } from "#lib/encounter.svelte.ts";
import { settings } from "#lib/stores.svelte.ts";
import { EntityType, type PersonalBest } from "#lib/types.ts";
import { isNameValid } from "#lib/utils.ts";
import {
  buildPersonalBestCacheKey,
  type GateMatch,
  normalizeBossName,
  PersonalBestLookupController,
  resolveGateMatch
} from "#lib/utils/personalBest.ts";
import { PersonalBestMatcher, selectPersonalBestBoss } from "#lib/utils/personalBestMatcher.ts";

export function trackPersonalBest(enc: EncounterState, active: () => boolean) {
  let revision = $state(0);
  let fightStart = 0;
  let clearedStart = 0;
  let selectedKey = "";
  let target: { gate: GateMatch; bossNpcId: number } | undefined;
  let confirmed = false;
  const controller = new PersonalBestLookupController<PersonalBestCriteria>(
    getPersonalBest,
    (pb) => {
      // For targets without a gate or guardian marker, wait for the backend's NPC grade check.
      if (pb) confirmed = true;
      enc.personalBest = pb?.fightStart === fightStart ? null : pb;
    },
    (error) => {
      void writeLog(`failed to load personal best: ${error}`).catch(console.error);
    }
  );

  function lookupRequest() {
    if (!active() || !settings.app.meter.personalBest) return null;
    const encounter = enc.encounter;
    if (!encounter?.fightStart) return null;
    if (fightStart !== encounter.fightStart) {
      fightStart = encounter.fightStart;
      confirmed = false;
      target = undefined;
      selectedKey = "";
    }

    const localPlayer = encounter.localPlayer;
    if (!localPlayer || localPlayer === "You" || !isNameValid(localPlayer)) return null;

    const localEntity = encounter.entities[localPlayer];
    if (!localEntity || localEntity.entityType !== EntityType.PLAYER) return null;

    const role = resolveLocalPlayerRole(localEntity);
    if (!role) return null;

    if (!confirmed) {
      const bosses = encounter.encounterDamageStats.misc?.bossProgress;
      const live = bosses && selectPersonalBestBoss(bosses, -1, encounter.lastCombatPacket - fightStart);
      if (live?.ownerIndex != null) return null;
      const boss = live ?? (role === "support" && !encounter.currentBoss?.isDead ? encounter.currentBoss : null);
      if (!boss) return null;
      const gate = resolveGateMatch(boss.name, boss.maxHp);
      if (!gate) return null;
      target = { gate, bossNpcId: boss.npcId ?? 0 };
      confirmed = gate.gateKey !== normalizeBossName(boss.name) || (!!live?.guardian && target.bossNpcId > 0);
    }
    if (!target) return null;
    const { gate, bossNpcId } = target;
    const difficulty = encounter.difficulty ?? "";
    const isSupport = role === "support";
    const bossOnlyDamage = encounter.bossOnlyDamage;
    const key = buildPersonalBestCacheKey({
      localPlayer,
      gateKey: gate.gateKey,
      bossNpcId,
      difficulty,
      isSupport,
      bossOnlyDamage
    });

    return {
      key,
      criteria: {
        localPlayer,
        bosses: gate.bosses,
        bossNpcId,
        difficulty,
        isSupport,
        bossOnlyDamage,
        bossMaxHpMin: gate.bossMaxHpMin,
        bossMaxHpMax: gate.bossMaxHpMax
      }
    };
  }

  $effect(() => {
    void revision;
    const request = lookupRequest();
    // The save event can arrive before the final snapshot. Keep comparing to the pre-pull PB.
    if (request && (enc.encounter?.cleared || clearedStart === fightStart)) {
      if (selectedKey !== request.key) controller.sync(null);
      return;
    }
    selectedKey = request?.key ?? "";
    controller.sync(request);
  });

  const prepared = new WeakMap<PersonalBest, PersonalBestMatcher>();
  let matcher: PersonalBestMatcher | undefined;
  let matchedStart = 0;
  $effect(() => {
    const pb = enc.personalBest;
    const encounter = enc.encounter;
    if (!pb || pb.isSupport || !encounter?.fightStart) {
      matcher = undefined;
      enc.personalBestMatch = null;
      return;
    }
    let next = prepared.get(pb);
    if (!next) {
      next = new PersonalBestMatcher(pb);
      prepared.set(pb, next);
    }
    if (matcher !== next || matchedStart !== encounter.fightStart) {
      matcher = next;
      matchedStart = encounter.fightStart;
      matcher.reset();
    }
    const bosses = encounter.encounterDamageStats.misc?.bossProgress ?? [];
    enc.personalBestMatch = matcher.match(bosses, encounter.lastCombatPacket - matchedStart, encounter.cleared);
  });

  onMount(() => {
    const listeners = [
      onClearEncounter(() => {
        clearedStart = enc.encounter?.fightStart ?? 0;
        controller.invalidate();
      }),
      onEncountersDeleted(() => {
        selectedKey = "";
        controller.invalidate();
        revision++;
      })
    ].map((listener) =>
      listener.catch((error) => {
        void writeLog(`failed to register personal best listener: ${error}`).catch(console.error);
        return undefined;
      })
    );

    return () => {
      controller.invalidate();
      for (const listener of listeners) {
        void listener.then((unlisten) => unlisten?.());
      }
    };
  });
}
