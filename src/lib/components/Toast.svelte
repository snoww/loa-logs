<script lang="ts">
  import { page } from "$app/state";
  import { type Toast, type ToastsElements } from "@melt-ui/svelte";
  import { fly } from "svelte/transition";

  import { IconX } from "#lib/icons.ts";
  import { melt } from "#lib/utils/melt.ts";

  import type { ToastData } from "./Toaster.svelte";

  let {
    elements,
    toast
  }: {
    elements: ToastsElements;
    toast: Toast<ToastData>;
  } = $props();

  const { content, title, description, close } = $derived(elements);
  const { id, data } = $derived(toast);

  const live = $derived(page.route.id === "/(live)/live");
</script>

<div
  {...$content(id)}
  {@attach melt(content)}
  in:fly={{ duration: 150, x: live ? "" : "100%", y: live ? "100%" : "" }}
  out:fly={{ duration: 150, x: live ? "" : "100%", y: live ? "100%" : "" }}
  class="relative rounded-lg border bg-neutral-800/80 text-white shadow-md drop-shadow-xl backdrop-blur-xl {data.color
    ? data.color
    : 'border-accent-500/20'}"
>
  <div
    class="relative flex max-w-[calc(100vw-2rem)] items-center justify-between gap-4 p-2 px-4 {live
      ? 'w-fit'
      : 'w-[24rem]'}
  "
  >
    <div class="flex flex-col">
      {#if data.title}
        <h3 {...$title(id)} {@attach melt(title)} class="flex items-center gap-2 font-semibold">
          {data.title}
        </h3>
      {/if}
      <div class="{live ? 'pr-6' : ''} pb-0.5 text-sm/snug" {...$description(id)} {@attach melt(description)}>
        {data.description}
      </div>
    </div>
    <button {...$close(id)} {@attach melt(close)} class="group absolute top-1.5 right-2 grid size-6 place-items-center">
      <IconX class="size-4 group-hover:opacity-70" />
    </button>
  </div>
</div>
