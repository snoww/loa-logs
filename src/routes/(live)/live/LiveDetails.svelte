<script lang="ts">
  import { emitDetailsRequest, onIdentityUpdate } from "#lib/api.ts";
  import { customRound } from "#lib/utils.ts";
  import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onDestroy, onMount } from "svelte";

  interface IdentityEvent {
    timestamp: number;
    gauge1: number;
    gauge2: number;
    gauge3: number;
  }

  let { compact }: { compact: boolean } = $props();
  let identityEvents = $state<IdentityEvent[]>([]);
  let startTime: number | undefined = $state(undefined);

  onMount(() => {
    let events: Array<UnlistenFn> = [];
    (async () => {
      await emitDetailsRequest();
      let identityEvent = await onIdentityUpdate((event) => {
        if (!startTime) {
          startTime = event.timestamp;
        }
        identityEvents.push(event);
      });
      events.push(identityEvent);
    })();

    return () => {
      events.forEach((unlisten) => unlisten());
    };
  });

  onDestroy(() => {
    emitDetailsRequest();
  });
</script>

<div
  class={compact
    ? "text-[clamp(11px,.8125rem,14px)] text-meter-row"
    : "h-full overflow-hidden bg-neutral-800/80 px-3 py-1"}
>
  <div
    class="flex items-center gap-2 {compact
      ? 'justify-between border-b border-meter-divider px-[.45em] leading-[1.75em]'
      : ''}"
  >
    <div class={compact ? "font-semibold text-meter-text" : "text-medium font-bold"}>Identity Details</div>
    <button
      class={compact ? "text-meter-accent capitalize hover:underline" : "text-neutral-300 hover:text-neutral-200"}
      onclick={() => {
        identityEvents = [];
        startTime = undefined;
      }}>reset</button
    >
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
        {#each { length: identityEvents.length } as _, i (i)}
          {@const event = identityEvents[identityEvents.length - 1 - i]}
          <div
            class={compact
              ? "grid h-[1.75em] grid-cols-4 items-center border-b border-meter-divider px-[.45em] hover:bg-meter-hover"
              : "contents"}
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
