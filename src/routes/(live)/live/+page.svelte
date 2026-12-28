<script lang="ts">
  import { onMount } from "svelte";

  import {
    onEncounterUpdate,
    onPartyUpdate,
    onInvalidDamage,
    onZoneChange,
    onRaidStart,
    listenToMeterEvents,
    onResetEncounter,
    onSaveEncounter,
    onToggleMeterPause,
    onPhaseTransition,
    onAdmin,
    onBannedEvent,
    onNinevehUpdate,
    ninevehStateRequest
  } from "#lib/api.ts";
  import { addToast, removeToast } from "#lib/components/Toaster.svelte";
  import { EncounterState } from "#lib/encounter.svelte.ts";
  import { misc, nineveh, settings } from "#lib/stores.svelte.ts";
  import { trackMeterVisibility } from "#lib/utils/meterVisibility.svelte.ts";
  import { trackPersonalBest } from "#lib/utils/personalBest.svelte.ts";
  import {
    adminAlert,
    bannedEvent,
    bossDead,
    manualSave,
    pausing,
    raidClear,
    raidWipe,
    resetting,
    resuming,
    zoneChange
  } from "#lib/utils/toasts.ts";

  import LiveDamageMeter from "./LiveDamageMeter.svelte";

  let enc = new EncounterState(undefined, true);
  let time = $state(+Date.now());
  let latestEncounter = enc.encounter;
  let latestPartyInfo = enc.partyInfo;
  let saveTimeout: ReturnType<typeof setTimeout> | undefined;
  let zoneTimeout: ReturnType<typeof setTimeout> | undefined;
  let bannedToastId: string | undefined;

  let disposed = false;
  const visibility = trackMeterVisibility(enc, false);
  trackPersonalBest(enc, () => !settings.app.general.mini);

  function resetEncounter() {
    clearTimeout(saveTimeout);
    saveTimeout = undefined;
    latestEncounter = undefined;
    latestPartyInfo = undefined;
    enc.reset();
    misc.reset = !misc.reset;
  }

  onMount(() => {
    const interval = setInterval(() => {
      if (misc.raidInProgress && !misc.paused) {
        time = +Date.now();
      }
    }, 1000);

    const unsubscribe = listenEvents();

    return () => {
      disposed = true;
      unsubscribe();
      clearInterval(interval);
      clearTimeout(zoneTimeout);
      clearTimeout(saveTimeout);
    };
  });

  function startRaid() {
    clearTimeout(zoneTimeout);
    if (!misc.raidInProgress || saveTimeout !== undefined) resetEncounter();
    misc.raidInProgress = true;
  }

  function listenEvents() {
    return listenToMeterEvents([
      onEncounterUpdate((event) => {
        if (!settings.app.general.mini) {
          misc.raidInProgress ??= !!event.payload.fightStart && !event.payload.cleared;
          latestEncounter = event.payload;
          if (!misc.paused) {
            enc.encounter = latestEncounter;
          }
        }
      }),
      onPartyUpdate((event) => {
        if (event.payload) {
          latestPartyInfo = event.payload;
          if (!misc.paused) {
            enc.partyInfo = latestPartyInfo;
          }
        }
      }),
      onInvalidDamage(() => {
        misc.missingInfo = true;
      }),
      onZoneChange((event) => {
        if (disposed) return;
        clearTimeout(zoneTimeout);
        misc.raidInProgress = false;
        misc.missingInfo = false;
        if (!event.payload) {
          ninevehStateRequest();
          addToast(zoneChange);
          if (bannedToastId) {
            removeToast(bannedToastId);
            bannedToastId = undefined;
          }
        }
        zoneTimeout = setTimeout(startRaid, visibility.zoneResetDelay(6000));
      }),
      onRaidStart(() => {
        visibility.onRaidStart();
        startRaid();
      }),
      onResetEncounter(() => {
        resetEncounter();
        addToast(resetting);
      }),
      onToggleMeterPause(() => {
        misc.paused = !misc.paused;
        if (misc.paused) {
          addToast(pausing);
        } else {
          enc.encounter = latestEncounter;
          enc.partyInfo = latestPartyInfo;
          time = misc.raidInProgress ? +Date.now() : (latestEncounter?.lastCombatPacket ?? time);
          addToast(resuming);
        }
      }),
      onSaveEncounter(() => {
        if (disposed) return;
        addToast(manualSave);
        clearTimeout(saveTimeout);
        saveTimeout = setTimeout(resetEncounter, 1000);
      }),
      onPhaseTransition((event) => {
        clearTimeout(zoneTimeout);
        let phaseCode = event.payload;

        if (phaseCode === 1) {
          addToast(bossDead);
        } else if (phaseCode === 2 && misc.raidInProgress) {
          addToast(raidClear);
        } else if (phaseCode === 4 && misc.raidInProgress) {
          addToast(raidWipe);
        }
        misc.raidInProgress = false;
      }),
      onAdmin(() => {
        addToast(adminAlert);
      }),
      onBannedEvent(() => {
        bannedToastId = addToast(bannedEvent).id;
      }),
      onNinevehUpdate((event) => {
        nineveh.connections = event.payload;
      })
    ]);
  }

  $effect(() => {
    if (nineveh.connections.length === 0) {
      const id = setInterval(() => ninevehStateRequest(), 3000);
      return () => clearInterval(id);
    }
  });

  $effect(() => {
    if (enc.encounter && enc.encounter.fightStart) {
      enc.duration = time - enc.encounter.fightStart;
    } else {
      enc.duration = 0;
    }
  });
</script>

<LiveDamageMeter {enc} />
