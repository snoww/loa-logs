<script lang="ts">
  import { goto } from "$app/navigation";
  import { getVersion } from "@tauri-apps/api/app";
  import { type UnlistenFn } from "@tauri-apps/api/event";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount } from "svelte";

  import { getSettings, onClearEncounter, onLatestEncounter, onRedirectUrl, writeLog } from "#lib/api.ts";
  // import BetaWelcome from "#lib/components/BetaWelcome.svelte";
  import NinevehWelcome from "#lib/components/NinevehWelcome.svelte";
  import Toaster from "#lib/components/Toaster.svelte";
  import UpdateAvailable from "#lib/components/UpdateAvailable.svelte";
  import { mergeWithDefaultSettings } from "#lib/settings.ts";
  import { settings } from "#lib/stores.svelte.ts";
  import { checkForUpdate } from "#lib/utils.ts";
  import { registerShortcuts } from "#lib/utils/shortcuts.ts";
  import { uploadLog, validateUploadToken } from "#lib/utils/sync.ts";

  let { children }: { children?: import("svelte").Snippet } = $props();

  $effect.pre(() => {
    settings.app.shortcuts.hideMeter;
    settings.app.shortcuts.showLogs;
    settings.app.shortcuts.showLatestEncounter;
    settings.app.shortcuts.resetSession;
    settings.app.shortcuts.pauseSession;
    settings.app.shortcuts.manualSave;
    settings.app.shortcuts.disableClickthrough;

    (async () => {
      await registerShortcuts();
    })();
  });

  onMount(() => {
    if (settings.sync.auto && settings.sync.accessToken && !settings.sync.validToken) {
      void validateUploadToken();
    }

    const events: UnlistenFn[] = [];
    let destroyed = false;
    function trackEvent(unlisten: UnlistenFn) {
      if (destroyed) unlisten();
      else events.push(unlisten);
    }

    (async () => {
      await writeLog("loading app settings");
      let data = await getSettings();
      if (destroyed) return;
      if (data) {
        settings.app = mergeWithDefaultSettings(data);
      }
      await writeLog("finished app settings setup");

      if (destroyed) return;
      await Promise.all([
        onClearEncounter(async (event) => {
          if (settings.sync.auto && settings.sync.accessToken && settings.sync.validToken) {
            await uploadLog(event.payload, false);
          }
        }).then(trackEvent),
        onLatestEncounter(async (event) => {
          await goto("/logs/" + event.payload);
          await showWindow();
        }).then(trackEvent),
        onRedirectUrl(async (event) => {
          await goto("/" + event.payload);
          await showWindow();
        }).then(trackEvent)
      ]);

      let version = await getVersion();
      if (destroyed) return;
      settings.app.general.betaChannel = version.toLowerCase().includes("beta");
      if (settings.version !== version) {
        settings.version = version;
        goto("/changelog");
        await showWindow();
      }
    })();

    // check for app updates
    const interval = setInterval(() => checkForUpdate(settings.app.general.betaChannel), 60 * 15 * 1000);
    return () => {
      destroyed = true;
      events.forEach((unlisten) => unlisten());
      clearInterval(interval);
    };
  });

  async function showWindow() {
    const appWindow = getCurrentWebviewWindow();
    await appWindow.show();
    await appWindow.unminimize();
    await appWindow.setFocus();
  }
</script>

<UpdateAvailable />
<!--{#if settings.app.general.betaChannel}-->
<!--  <BetaWelcome />-->
<!--{/if}-->
<NinevehWelcome />
<Toaster />
<div class="min-h-screen bg-neutral-900 select-none">
  {@render children?.()}
</div>
