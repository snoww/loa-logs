<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { createDialog, createDropdownMenu } from "@melt-ui/svelte";
  import { on } from "svelte/events";
  import { fade, fly } from "svelte/transition";

  import { deleteEncounter } from "#lib/api.ts";
  import { IconChevronDown, IconTrash } from "#lib/icons.ts";
  import { settings } from "#lib/stores.svelte.js";
  import { melt } from "#lib/utils/melt.ts";

  const {
    elements: { menu, item, trigger, arrow, separator },
    states: { open }
  } = createDropdownMenu({
    preventScroll: false
  });

  const {
    elements: { trigger: dialogTrigger, portalled, overlay, content, title, description, close },
    states: { open: dialogOpen }
  } = createDialog();

  function keepMenuOpen(node: HTMLElement) {
    return on(node, "m-click", (event) => event.preventDefault());
  }
</script>

{#snippet toggle()}
  <div
    class="peer h-5 w-9 rounded-full border-neutral-600 bg-neutral-800 peer-checked:bg-accent-500/80 peer-focus:outline-hidden after:absolute after:top-[2px] after:left-[2px] after:h-4 after:w-4 after:rounded-full after:border after:border-neutral-300 after:bg-white after:transition-all after:content-[''] peer-checked:after:translate-x-full peer-checked:after:border-white"
  ></div>
{/snippet}

<button
  {...$trigger}
  {@attach melt(trigger)}
  class="flex flex-row items-center rounded-r-lg border-l-1 border-neutral-900/80 px-2 py-1 text-sm text-nowrap text-white transition focus:outline-hidden {$open &&
  'bg-accent-600/60'}"
>
  Settings
  <IconChevronDown class="mt-0.5 ml-0.5 size-4 transform transition-all duration-300 {$open ? '-rotate-180' : ''}" />
</button>

{#if $open}
  <div
    {...$menu}
    {@attach melt(menu)}
    class="flex flex-col rounded-md bg-neutral-700 pt-2 shadow-lg {settings.app.general.accentColor} text-white"
    transition:fly={{ duration: 150, y: -10 }}
  >
    <div
      {...$item}
      {@attach melt(item)}
      {@attach keepMenuOpen}
      class="mx-2 mb-2 flex items-center justify-between gap-2"
    >
      <span class="cursor-default text-sm">Show Names</span>
      <label class="relative inline-flex cursor-pointer items-center">
        <input type="checkbox" class="peer sr-only" bind:checked={settings.app.general.showNames} />
        {@render toggle()}
      </label>
    </div>

    <div
      {...$item}
      {@attach melt(item)}
      {@attach keepMenuOpen}
      class="mx-2 mb-2 flex items-center justify-between gap-2"
    >
      <span class="cursor-default text-sm">Split Party Damage</span>
      <label class="relative inline-flex cursor-pointer items-center">
        <input type="checkbox" class="peer sr-only" bind:checked={settings.app.logs.splitPartyDamage} />
        {@render toggle()}
      </label>
    </div>

    <div
      {...$item}
      {@attach melt(item)}
      {@attach keepMenuOpen}
      class="mx-2 mb-2 flex items-center justify-between gap-2"
    >
      <span class="cursor-default text-sm">Show Esther</span>
      <label class="relative inline-flex cursor-pointer items-center">
        <input type="checkbox" class="peer sr-only" bind:checked={settings.app.general.showEsther} />
        {@render toggle()}
      </label>
    </div>

    <div
      {...$item}
      {@attach melt(item)}
      {@attach keepMenuOpen}
      class="mx-2 mb-2 flex items-center justify-between gap-2"
    >
      <span class="cursor-default text-sm">Positional Damage %</span>
      <label class="relative inline-flex cursor-pointer items-center">
        <input type="checkbox" class="peer sr-only" bind:checked={settings.app.logs.positionalDmgPercent} />
        {@render toggle()}
      </label>
    </div>

    <div
      {...$item}
      {@attach melt(item)}
      {@attach keepMenuOpen}
      class="mx-2 mb-2 flex items-center justify-between gap-2"
    >
      <span class="cursor-default text-sm">Offensive Buffs Only</span>
      <label class="relative inline-flex cursor-pointer items-center">
        <input type="checkbox" class="peer sr-only" bind:checked={settings.app.buffs.default} />
        {@render toggle()}
      </label>
    </div>

    <div {...$separator} {@attach melt(separator)} class="mt-1 h-px bg-neutral-600"></div>
    <button
      {...$dialogTrigger}
      {@attach melt(dialogTrigger)}
      class="flex items-center gap-2 px-2 py-1 text-left text-sm transition hover:bg-accent-600/40"
    >
      Delete Log
      <IconTrash />
    </button>
    <a
      {...$item}
      {@attach melt(item)}
      href="/settings"
      class="rounded-b-md px-2 py-1 transition hover:bg-accent-600/40"
    >
      <span class="text-sm">All Settings</span>
    </a>

    <div {...$arrow} {@attach melt(arrow)}></div>
  </div>
{/if}

{#if $dialogOpen}
  <div {...$portalled} {@attach melt(portalled)}>
    <div
      {...$overlay}
      {@attach melt(overlay)}
      class="fixed inset-0 z-50 bg-black/50"
      transition:fade={{ duration: 150 }}
    ></div>
    <div
      class="fixed top-1/2 left-1/2 z-50 max-h-[85vh] w-[90vw] max-w-[450px] -translate-x-1/2 -translate-y-1/2 rounded-xl bg-neutral-800 p-4 shadow-lg
      {settings.app.general.accentColor} flex flex-col items-center gap-4 text-white"
      {...$content}
      {@attach melt(content)}
    >
      <h2 {...$title} {@attach melt(title)} class="font-semibold">Delete Encounter</h2>
      <p {...$description} {@attach melt(description)} class="text-center">
        Are you sure you want to delete this encounter? This action is irreversible.
      </p>
      <div class="flex items-center gap-28 pt-5">
        <button {...$close} {@attach melt(close)} class="rounded-md bg-neutral-700 p-1 hover:bg-neutral-700/80">
          Close
        </button>
        <button
          {...$close}
          {@attach melt(close)}
          class="rounded-md bg-red-500/70 p-1 hover:bg-red-500/60"
          onclick={async () => {
            await deleteEncounter(page.params.id!);
            goto("/logs");
          }}
        >
          Confirm
        </button>
      </div>
    </div>
  </div>
{/if}
