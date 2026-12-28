import { register, unregisterAll } from "@tauri-apps/plugin-global-shortcut";

import {
  openMostRecentEncounter,
  resetRequest,
  saveRequest,
  setClickthrough,
  toggleMeterPause,
  toggleWindow,
  Window
} from "#lib/api.ts";
import { misc, settings } from "#lib/stores.svelte.ts";

export type Shortcut = {
  name: string;
  action: () => void | Promise<void>;
};
export const shortcuts: Record<string, Shortcut> = {
  hideMeter: {
    name: "Hide Meter",
    action: () => toggleWindow(Window.Meter)
  },
  showLogs: {
    name: "Show Logs",
    action: () => toggleWindow(Window.Logs)
  },
  showLatestEncounter: {
    name: "Show Latest Encounter",
    action: () => openMostRecentEncounter()
  },
  resetSession: {
    name: "Reset Session",
    action: () => resetRequest()
  },
  pauseSession: {
    name: "Pause Session",
    action: () => toggleMeterPause()
  },
  manualSave: {
    name: "Manual Save",
    action: () => saveRequest()
  },
  disableClickthrough: {
    name: "Toggle Clickthrough",
    action: async () => {
      await setClickthrough(!misc.clickthrough);
      misc.clickthrough = !misc.clickthrough;
    }
  }
};

export async function registerShortcuts() {
  if (misc.modifyingShortcuts) return;
  try {
    await unregisterAll();
    for (const sc of Object.entries(shortcuts)) {
      const shortcut = settings.app.shortcuts[sc[0] as keyof typeof settings.app.shortcuts];
      if (shortcut) {
        await register(shortcut, (event) => {
          if (event.state === "Pressed") {
            sc[1].action();
          }
        });
      }
    }
  } catch {}
}
