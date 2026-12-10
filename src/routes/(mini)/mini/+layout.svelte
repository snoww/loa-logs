<script lang="ts">
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { onMount } from "svelte";

  import { configureMiniOverlay, isMiniOverlayActive } from "#lib/api.ts";
  import type { OverlayGeometry } from "#lib/settings.ts";
  import { settings } from "#lib/stores.svelte.ts";
  import { setup } from "#lib/utils/setup.ts";

  let { children }: { children?: import("svelte").Snippet } = $props();

  const MIN_WIDTH = 1280;
  const MIN_HEIGHT = 200;

  // whether this window is a wayland layer-shell overlay, null until known
  let overlay = $state<boolean | null>(null);
  // meter box while dragging, saved to settings on release
  let draft = $state<OverlayGeometry | null>(null);
  let viewportWidth = $state(0);
  let viewportHeight = $state(0);

  const clamp = (value: number, min: number, max: number) => Math.max(min, Math.min(value, max));

  // keep the box on screen (e.g. saved on a larger monitor) and at least its minimum size
  function fit({ x, y, width, height }: OverlayGeometry): OverlayGeometry {
    width = clamp(width, MIN_WIDTH, viewportWidth);
    height = clamp(height, MIN_HEIGHT, viewportHeight);
    return { x: clamp(x, 0, viewportWidth - width), y: clamp(y, 0, viewportHeight - height), width, height };
  }

  let placed = $derived(fit(settings.app.general.miniOverlayGeometry));
  let box = $derived(draft ?? placed);

  onMount(() => {
    setup();
    isMiniOverlayActive().then(
      (active) => (overlay = active),
      () => (overlay = false)
    );
  });

  $effect(() => {
    const edit = settings.app.general.miniEdit;
    if (overlay) {
      // only the meter box takes input while editing, everything clicks through otherwise
      configureMiniOverlay(edit, placed);
    } else if (overlay === false) {
      getCurrentWebviewWindow().setIgnoreCursorEvents(!edit);
    }
  });

  // the compositor places layer-shell surfaces, so the box is moved/resized inside the overlay
  function drag(e: PointerEvent, resize: boolean) {
    if (e.button !== 0) return;
    // also keeps data-tauri-drag-region from trying to move the window
    e.preventDefault();
    e.stopPropagation();
    const start = placed;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    el.onpointermove = (ev) => {
      const dx = ev.clientX - e.clientX;
      const dy = ev.clientY - e.clientY;
      draft = resize
        ? fit({
            ...start,
            width: Math.min(start.width + dx, viewportWidth - start.x),
            height: Math.min(start.height + dy, viewportHeight - start.y)
          })
        : fit({ ...start, x: start.x + dx, y: start.y + dy });
    };
    el.onpointerup = el.onpointercancel = () => {
      el.onpointermove = el.onpointerup = el.onpointercancel = null;
      if (draft) settings.app.general.miniOverlayGeometry = draft;
      draft = null;
    };
  }
</script>

<svelte:window bind:innerWidth={viewportWidth} bind:innerHeight={viewportHeight} />

{#snippet meter(height: string)}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    oncontextmenu={(e) => e.preventDefault()}
    class="flex {height} w-full flex-col gap-2 overflow-hidden select-none {settings.app.general.miniEdit
      ? 'rounded border-2 border-red-500 '
      : ''}"
  >
    {@render children?.()}
  </div>
{/snippet}

{#if overlay}
  {@const edit = settings.app.general.miniEdit}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="absolute {edit ? 'cursor-move' : ''}"
    style="left: {box.x}px; top: {box.y}px; width: {box.width}px; height: {box.height}px;"
    onpointerdown={edit ? (e) => drag(e, false) : undefined}
  >
    {@render meter("h-full")}
    {#if edit}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="absolute right-0 bottom-0 size-4 cursor-nwse-resize border-r-4 border-b-4 border-red-500"
        onpointerdown={(e) => drag(e, true)}
      ></div>
    {/if}
  </div>
{:else if overlay === false}
  {@render meter("h-screen")}
{/if}
