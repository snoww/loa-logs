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
import { EntityType } from "#lib/types.ts";
import { isNameValid } from "#lib/utils.ts";
import { buildPersonalBestCacheKey, PersonalBestLookupController, resolveGateMatch } from "#lib/utils/personalBest.ts";

export function trackPersonalBest(enc: EncounterState, active: () => boolean) {
  let revision = $state(0);
  const controller = new PersonalBestLookupController<PersonalBestCriteria>(
    getPersonalBest,
    (pb) => {
      enc.personalBest = pb;
    },
    (error) => {
      void writeLog(`failed to load personal best: ${error}`).catch(console.error);
    }
  );

  const request = $derived.by(() => {
    if (!active() || !settings.app.meter.personalBest) return null;
    const encounter = enc.encounter;
    if (!encounter) return null;

    const localPlayer = encounter.localPlayer;
    if (!localPlayer || localPlayer === "You" || !isNameValid(localPlayer)) return null;

    const localEntity = encounter.entities[localPlayer];
    if (!localEntity || localEntity.entityType !== EntityType.PLAYER) return null;

    const role = resolveLocalPlayerRole(localEntity);
    if (!role) return null;

    const bossName = encounter.currentBoss?.name || encounter.currentBossName;
    if (!bossName) return null;

    const gate = resolveGateMatch(bossName, encounter.currentBoss?.maxHp);
    if (!gate) return null;

    const difficulty = encounter.difficulty ?? "";
    const isSupport = role === "support";
    const bossOnlyDamage = encounter.bossOnlyDamage;
    const key = buildPersonalBestCacheKey({
      localPlayer,
      gateKey: gate.gateKey,
      difficulty,
      isSupport,
      bossOnlyDamage
    });

    return {
      key,
      criteria: {
        localPlayer,
        bosses: gate.bosses,
        difficulty,
        isSupport,
        bossOnlyDamage,
        bossMaxHpMin: gate.bossMaxHpMin,
        bossMaxHpMax: gate.bossMaxHpMax
      }
    };
  });

  $effect(() => {
    void revision;
    controller.sync(request);
  });

  onMount(() => {
    const listeners = [
      onClearEncounter(() => controller.invalidate()),
      onEncountersDeleted(() => {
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
