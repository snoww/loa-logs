import { autoHideMeter, meterShowRevision, showMeterWithoutFocus } from "#lib/api.ts";
import type { EncounterState } from "#lib/encounter.svelte.ts";
import { misc, settings } from "#lib/stores.svelte.ts";

export function trackMeterVisibility(enc: EncounterState, mini: boolean) {
  const general = $derived(settings.app.general);
  const enabled = $derived(general.mini === mini && general.autoShow && !(mini && general.miniEdit));
  const hideDelay = $derived(general.autoHideDelay * 1000);
  const active = $derived(!!misc.raidInProgress && !!enc.encounter);
  const hasBoss = $derived(active && !!enc.encounter?.currentBossName);
  let shown = false;
  let restartHideTimer: (() => void) | undefined;

  function zoneResetDelay(fallback: number) {
    // Keep the last result on screen until auto-hide. A real raid start cancels this fallback.
    return enabled && enc.encounter?.currentBossName ? Math.max(fallback, hideDelay) : fallback;
  }

  $effect(() => {
    if (!enabled) {
      shown = false;
      return;
    }

    // Once shown, a boss handoff or manual hide should not reopen the meter mid-fight.
    if (shown && active) return;
    shown = hasBoss;
    if (shown) {
      showMeterWithoutFocus().catch(console.error);
      return;
    }

    const revision = meterShowRevision().catch(console.error);
    let cancelled = false;
    const delay = hideDelay;
    async function hide() {
      restartHideTimer = undefined;
      const expected = await revision;
      if (!cancelled && expected !== undefined) autoHideMeter(expected).catch(console.error);
    }
    let timer = setTimeout(hide, delay);
    restartHideTimer = () => {
      clearTimeout(timer);
      timer = setTimeout(hide, delay);
    };
    return () => {
      cancelled = true;
      restartHideTimer = undefined;
      clearTimeout(timer);
    };
  });

  // Give a repull time to deliver its first boss update without undoing a manual show.
  return { zoneResetDelay, onRaidStart: () => restartHideTimer?.() };
}
