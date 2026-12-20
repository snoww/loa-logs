import { checkAccessToken, uploadLog as invokeUploadLog, writeLog } from "#lib/api.ts";
import { addToast } from "#lib/components/Toaster.svelte";
import { settings } from "#lib/stores.svelte.ts";

import { uploadError, uploadTokenError } from "./toasts";

export async function validateUploadToken() {
  const accessToken = settings.sync.accessToken;
  const validToken = !!accessToken && (await checkAccessToken(accessToken).catch(() => null));
  if (validToken !== null && settings.sync.accessToken === accessToken) settings.sync.validToken = validToken;
}

export async function uploadLog(id: number, showToast = true, bulk = false, refreshSupportedBosses = false) {
  const accessToken = settings.sync.accessToken;
  try {
    const result = await invokeUploadLog(id, accessToken, refreshSupportedBosses);
    switch (result.status) {
      case "skipped":
        if (showToast && !bulk) addToast(uploadError(result.message, id));
        break;
      case "rejected":
        if (showToast && (!bulk || !result.message.includes("Boss not supported"))) {
          addToast(uploadError(result.message, id));
        }
        break;
      case "unauthorized":
        if (settings.sync.accessToken === accessToken) settings.sync.validToken = false;
        if (showToast) addToast(uploadTokenError);
        break;
      case "failed":
        if (showToast) addToast(uploadError("server bwonk", id));
        break;
    }
    return result;
  } catch (error) {
    void writeLog(`couldn't invoke upload for encounter ${id}: ${error}`).catch(() => {});
    if (showToast) addToast(uploadError("Could not upload log", id));
    return { status: "failed" } as const;
  }
}
