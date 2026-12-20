<script lang="ts">
  import { onMount } from "svelte";

  import { getSyncCandidates, writeLog } from "#lib/api.ts";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { addToast } from "#lib/components/Toaster.svelte";
  import { settings, syncProgress } from "#lib/stores.svelte.ts";
  import { LOA_BIBLE_URL } from "#lib/utils.ts";
  import { uploadLog, validateUploadToken } from "#lib/utils/sync.ts";
  import { uploadSuccess, uploadTokenError } from "#lib/utils/toasts.ts";

  import Header from "../Header.svelte";

  let token: string = $state(settings.sync.accessToken || "");
  let timer: number | undefined;

  function saveToken() {
    timer = undefined;
    settings.sync.accessToken = token;
    void validateUploadToken();
  }

  function editToken(value: string) {
    clearTimeout(timer);
    token = value;
    settings.sync.accessToken = "";
    settings.sync.validToken = false;
    timer = setTimeout(saveToken, 750);
  }

  onMount(() => {
    void validateUploadToken();
    return () => {
      if (timer !== undefined) {
        clearTimeout(timer);
        saveToken();
      }
    };
  });

  async function syncPastLogs(force = false) {
    const accessToken = settings.sync.accessToken;
    if (!accessToken || !settings.sync.validToken) {
      addToast(uploadTokenError);
      return;
    }

    if (syncProgress.syncing) {
      return;
    }

    syncProgress.syncing = true;
    syncProgress.stop = false;
    syncProgress.uploaded = 0;

    try {
      const ids = await getSyncCandidates(force);
      syncProgress.total = ids.length;

      let failures = 0;
      for (let i = 0; i < ids.length; i++) {
        if (syncProgress.stop || settings.sync.accessToken !== accessToken || !settings.sync.validToken) break;
        syncProgress.message = "Processing logs... (" + (i + 1) + "/" + ids.length + ")";
        const result = await uploadLog(ids[i], true, true, force && i === 0);
        if (result.status === "unauthorized") break;
        if (result.status === "skipped") continue;
        if (result.status === "failed") {
          // Allow an isolated bad log without retrying an outage for the whole batch.
          if (++failures >= 3) {
            syncProgress.message = "Stopped after 3 consecutive upload failures.";
            return;
          }
          continue;
        }
        failures = 0;
        if (result.status === "uploaded") {
          syncProgress.uploaded++;
          addToast(uploadSuccess);
        }
      }
      if (syncProgress.uploaded > 0) {
        syncProgress.message = "Uploaded " + syncProgress.uploaded + " logs.";
      } else {
        syncProgress.message = "No new logs were uploaded.";
      }
    } catch (error) {
      void writeLog(`couldn't process bulk upload: ${error}`).catch(() => {});
      syncProgress.message = "Could not process past logs.";
    } finally {
      syncProgress.syncing = false;
      if (syncProgress.stop) {
        syncProgress.uploaded = 0;
        syncProgress.total = 0;
        syncProgress.stop = false;
      }
    }
  }
</script>

{#snippet settingOption(setting: string, name: string, description: string)}
  {@const syncSettings = settings.sync as any}
  <div class="w-fit">
    <label class="flex items-center gap-2">
      <input
        type="checkbox"
        bind:checked={syncSettings[setting]}
        class="form-checkbox size-5 rounded-sm border-0 bg-neutral-700 checked:text-accent-600/80 focus:ring-0"
      />
      <div class="ml-5">
        <div class="text-sm">{name}</div>
        <div class="text-xs text-neutral-300">{description}</div>
      </div>
    </label>
  </div>
{/snippet}

<Header title="Uploading" />
<div class="mx-auto flex max-w-[180rem] flex-col gap-4 px-12 py-4">
  <div class="flex flex-col gap-2 rounded">
    <div class="flex items-center gap-4">
      <p class="text-base font-semibold">Upload Token</p>
      {#if !settings.sync.validToken}
        <a
          href={LOA_BIBLE_URL + "/me/upload"}
          target="_blank"
          class="w-fit rounded-md border border-neutral-700 bg-accent-500/80 p-1 text-xs hover:bg-accent-500/70"
        >
          Get Token
        </a>
      {/if}
    </div>
    <input
      type="password"
      bind:value={() => token, editToken}
      class="block w-80 rounded-lg border border-neutral-600 bg-neutral-700 text-xs text-neutral-300 placeholder-neutral-400 focus:border-accent-500 focus:ring-0"
      placeholder="paste access token"
    />
    {#if !settings.sync.validToken && settings.sync.accessToken}
      <p class="text-red-500">Invalid token, please generate a new one</p>
    {:else if settings.sync.validToken && settings.sync.accessToken}
      <p class="text-green-500">Valid token</p>
    {/if}
  </div>
  <div class="flex flex-col gap-1">
    <p class="text-base font-semibold">Visibility Settings</p>
    <p class="text-sm text-neutral-300">
      All uploaded logs have names <span class="text-accent-500">hidden</span> by default.
    </p>
    <p class="text-sm text-neutral-300">
      Visibility settings are character specific and can be changed once you link your roster on <a
        href="{LOA_BIBLE_URL}/me/rosters"
        target="_blank"
        class="text-accent-500 underline">lostark.bible</a
      >
    </p>
  </div>
  {@render settingOption(
    "auto",
    "Auto Upload",
    "Automatically uploads logs when cleared (end game relevant raids, hell modes, with boss only damage on)"
  )}
  <div class="flex flex-col gap-2">
    <p class="text-base font-semibold">Past Logs</p>
    <div class="flex items-center gap-2">
      {#if !syncProgress.syncing}
        <button
          class="rounded-md border border-neutral-700 bg-neutral-800/80 px-2 py-1 hover:bg-neutral-700/80"
          onclick={() => syncPastLogs()}
        >
          <QuickTooltip tooltip="Upload all eligible logs in the database">Upload</QuickTooltip>
        </button>
        <button
          class="rounded-md border border-neutral-700 bg-neutral-800/80 px-2 py-1 hover:bg-neutral-700/80"
          onclick={() => syncPastLogs(true)}
        >
          <QuickTooltip tooltip="Retry uploading of all logs">Force Re-upload</QuickTooltip>
        </button>
      {:else}
        <button
          class="rounded-md border border-neutral-700 bg-neutral-800/80 px-2 py-1 hover:bg-neutral-700/80"
          onclick={() => (syncProgress.stop = true)}
        >
          Stop Sync
        </button>
      {/if}
    </div>
    {#if syncProgress.message}
      <p class="text-neutral-200">{syncProgress.message}</p>
    {/if}
  </div>
</div>
