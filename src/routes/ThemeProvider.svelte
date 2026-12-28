<script lang="ts">
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

  import type { FontScale } from "#lib/settings.ts";
  import { settings } from "#lib/stores.svelte.ts";

  const currentWindow = getCurrentWebviewWindow();
  const scaleMap: Record<FontScale, string> = {
    "0": "small",
    "1": "medium",
    "2": "large",
    "3": "x-large"
  };

  $effect(() => {
    const documentElement = document.documentElement;
    const general = settings.app.general;

    if (currentWindow.label === "logs") {
      const fontSize = scaleMap[general.logScale] ?? "medium";
      documentElement.style.setProperty("--font-size", fontSize);
    } else {
      const fontSize = scaleMap[general.scale] ?? "medium";
      documentElement.style.setProperty("--font-size", fontSize);
    }

    documentElement.dataset.theme = general.accentColor.split("-")[1];
    documentElement.dataset.view = currentWindow.label;
    if (navigator.platform.startsWith("Linux")) documentElement.dataset.platform = "linux";
  });
</script>
