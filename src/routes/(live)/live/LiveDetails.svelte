<script lang="ts">
  import { onMount } from "svelte";

  import { emitDetailsRequest, onIdentityUpdate, writeLog } from "#lib/api.ts";
  import type { IdentityEvent } from "#lib/types.ts";
  import { customRound } from "#lib/utils.ts";

  let { compact }: { compact: boolean } = $props();
  let identityEvents = $state<IdentityEvent[]>([]);
  const startTime = $derived(identityEvents[0]?.timestamp);

  onMount(() => {
    const listener = onIdentityUpdate((event) => identityEvents.push(event)).catch((error) => {
      void writeLog(`failed to register identity listener: ${error}`).catch(console.error);
      return undefined;
    });
    void emitDetailsRequest();

    return () => {
      void emitDetailsRequest();
      void listener.then((unlisten) => unlisten?.());
    };
  });
</script>

<div
  class={
    compact ? "text-[clamp(11px,.8125rem,14px)] text-meter-row" : "h-full overflow-hidden bg-neutral-800/80 px-3 py-1"
  }
>
  <div
    class="flex items-center gap-2 {compact
      ? 'justify-between border-b border-meter-divider px-[.45em] leading-[1.75em]'
      : ''}"
  >
    <div class={compact ? "font-semibold text-meter-text" : "text-medium font-bold"}>Identity Details</div>
    <button
      class={compact ? "text-meter-accent capitalize hover:underline" : "text-neutral-300 hover:text-neutral-200"}
      onclick={() => (identityEvents = [])}
    >
      reset
    </button>
  </div>
  <div class={compact ? "top-0 bg-meter-surface [@media(height>=14rem)]:sticky" : ""}>
    <div
      class="relative grid select-text {compact
        ? 'grid-cols-4 px-[.5em] text-[.9em] leading-[1.72em] text-meter-muted *:font-medium'
        : 'grid-cols-[6rem_6rem_6rem_6rem] gap-x-2 py-1'}"
    >
      <b>Timestamp</b>
      <b class="text-right">Gauge 1</b>
      <b class="text-right">Gauge 2</b>
      <b class="text-right">Gauge 3</b>
    </div>
  </div>

  {#if startTime}
    <div class={compact ? "" : "h-[calc(100%-3rem)] overflow-y-auto"}>
      <div class="select-text {compact ? '' : 'grid grid-cols-[6rem_6rem_6rem_6rem] gap-x-2 gap-y-1 font-mono'}">
        {#each identityEvents.toReversed() as event (event)}
          <div
            class={
              compact
                ? "grid h-[1.75em] grid-cols-4 items-center border-b border-meter-divider px-[.45em] hover:bg-meter-hover"
                : "contents"
            }
          >
            <p>+{customRound((event.timestamp - startTime) / 1000, 2)}s</p>
            <p class="text-right">{event.gauge1.toLocaleString()}</p>
            <p class="text-right">{event.gauge2.toLocaleString()}</p>
            <p class="text-right">{event.gauge3.toLocaleString()}</p>
          </div>
        {/each}
      </div>
    </div>
  {/if}
</div>
