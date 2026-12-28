<script lang="ts">
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount } from "svelte";

  import {
    ninevehStateRequest,
    onEncounterUpdate,
    listenToMeterEvents,
    onNinevehUpdate,
    onPhaseTransition,
    onRaidStart,
    onZoneChange
  } from "#lib/api.ts";
  import { EncounterState } from "#lib/encounter.svelte.ts";
  import { misc, nineveh, settings } from "#lib/stores.svelte.ts";
  import type { EncounterEvent } from "#lib/types.ts";
  import { trackMeterVisibility } from "#lib/utils/meterVisibility.svelte.ts";
  import { trackPersonalBest } from "#lib/utils/personalBest.svelte.ts";
  import { zoneChange } from "#lib/utils/toasts.ts";

  import MiniEncounterInfo from "./MiniEncounterInfo.svelte";
  import MiniPlayers from "./MiniPlayers.svelte";
  import { createPreviewEncounter } from "./preview";

  const enc = new EncounterState(undefined, true);
  let displayEnc = $derived(
    settings.app.general.miniEdit
      ? new EncounterState(createPreviewEncounter(settings.app.mini.previewPlayers), true)
      : enc
  );
  let time = $state(+Date.now());
  let zoneTimeout: ReturnType<typeof setTimeout> | undefined;

  let disposed = false;
  const visibility = trackMeterVisibility(enc, true);
  trackPersonalBest(enc, () => settings.app.general.mini && !settings.app.general.miniEdit);

  onMount(() => {
    const interval = setInterval(() => {
      if (misc.raidInProgress) {
        time = +Date.now();
      }
    }, 1000);

    const unsubscribe = listenEvents();

    return () => {
      disposed = true;
      unsubscribe();
      clearInterval(interval);
      clearTimeout(zoneTimeout);
    };
  });

  function startRaid() {
    clearTimeout(zoneTimeout);
    if (!misc.raidInProgress) enc.reset();
    misc.raidInProgress = true;
  }

  function listenEvents() {
    return listenToMeterEvents([
      onEncounterUpdate((event) => {
        if (settings.app.general.mini) {
          misc.raidInProgress ??= !!event.payload.fightStart && !event.payload.cleared;
          enc.encounter = event.payload;
        }
      }),
      onRaidStart(() => {
        visibility.onRaidStart();
        startRaid();
      }),
      onZoneChange((event) => {
        if (disposed) return;
        clearTimeout(zoneTimeout);
        misc.raidInProgress = false;
        misc.missingInfo = false;
        if (!event.payload) {
          ninevehStateRequest();
        }
        zoneTimeout = setTimeout(startRaid, visibility.zoneResetDelay(8000));
      }),
      onPhaseTransition((_) => {
        clearTimeout(zoneTimeout);
        misc.raidInProgress = false;
      }),
      onNinevehUpdate((event) => {
        nineveh.connections = event.payload;
      })
    ]);
  }

  $effect(() => {
    if (settings.app.general.mini && settings.app.general.miniEdit) {
      getCurrentWebviewWindow().show();
    }
  });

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

<MiniPlayers enc={displayEnc} />
<MiniEncounterInfo enc={displayEnc} />
