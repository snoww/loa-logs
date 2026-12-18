import { uploadLog as invokeUploadLog, writeLog } from "#lib/api.ts";
import { addToast } from "#lib/components/Toaster.svelte";
import { settings } from "#lib/stores.svelte.ts";

import { uploadError, uploadTokenError } from "./toasts";

export async function uploadLog(id: number, showToast = true, bulk = false, refreshSupportedBosses = false) {
  try {
    const result = await invokeUploadLog(id, settings.sync.accessToken, refreshSupportedBosses);
    switch (result.status) {
      case "uploaded":
        return result.id;
      case "skipped":
        if (showToast && !bulk) addToast(uploadError(result.message, id));
        break;
      case "rejected":
        if (showToast && (!bulk || !result.message.includes("Boss not supported"))) {
          addToast(uploadError(result.message, id));
        }
        break;
      case "unauthorized":
        if (showToast) addToast(uploadTokenError);
        break;
      case "failed":
        if (showToast) addToast(uploadError("server bwonk", id));
        break;
    }
  } catch (error) {
    void writeLog(`couldn't invoke upload for encounter ${id}: ${error}`).catch(() => {});
    if (showToast) addToast(uploadError("Could not upload log", id));
  }
}
