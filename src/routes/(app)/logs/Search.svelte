<script lang="ts">
  import { createDialog, createDropdownMenu } from "@melt-ui/svelte";
  import type { FormEventHandler } from "svelte/elements";
  import { SvelteSet } from "svelte/reactivity";
  import { fade, fly } from "svelte/transition";

  import { deleteEncounters, getLocalCharacters, type CharacterInfo } from "#lib/api.ts";
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { classList, classNameToClassId } from "#lib/constants/classes.ts";
  import { bossList, difficultyMap, encounterMap } from "#lib/constants/encounters.ts";
  import { IconFilter, IconTrash, IconX } from "#lib/icons.ts";
  import { encounterFilter, settings } from "#lib/stores.svelte.ts";
  import { getClassIcon } from "#lib/utils.ts";
  import { melt } from "#lib/utils/melt.ts";

  let {
    selectMode = $bindable(),
    selected = $bindable(),
    refresh = $bindable()
  }: { selectMode: boolean; selected: SvelteSet<number>; refresh: boolean } = $props();

  const {
    elements: { menu, trigger },
    states: { open }
  } = createDropdownMenu({
    escapeBehavior: "close",
    preventScroll: false,
    positioning: {
      placement: "bottom-end",
      gutter: 16
    }
  });

  const {
    elements: { trigger: dialogTrigger, portalled, overlay, content, title, description, close },
    states: { open: dialogOpen }
  } = createDialog();

  let currentTab = $state("Encounters");
  let search = $state(encounterFilter.search || "");
  let characters: CharacterInfo[] = $state([]);
  let active = $derived(
    encounterFilter.encounters.size > 0 ||
      encounterFilter.bosses.size > 0 ||
      encounterFilter.cleared ||
      encounterFilter.favorite ||
      encounterFilter.difficulty !== "" ||
      encounterFilter.localPlayer !== "" ||
      search.length >= 1
  );

  async function loadCharacters() {
    characters = await getLocalCharacters();
  }

  $effect(() => {
    if ($open) {
      loadCharacters();
    }
  });

  function debounce(fn: FormEventHandler<HTMLInputElement>, milliseconds: number) {
    let timer: number | undefined;

    return (evt: Event & { currentTarget: EventTarget & HTMLInputElement }) => {
      clearTimeout(timer);
      const timeout = search.length >= 1 ? milliseconds : 0;
      timer = setTimeout(() => fn(evt), timeout);
      // currentTarget is null because the event expires
    };
  }

  const handleSearchInput = debounce(() => {
    encounterFilter.search = search.length >= 1 ? search : "";
  }, 300);
</script>

{#snippet tab(tab: string)}
  <button
    class="p-2 first:rounded-tl hover:text-accent-500 {currentTab === tab ? 'bg-neutral-800' : ''}"
    onclick={() => (currentTab = tab)}
  >
    {tab}
  </button>
{/snippet}

<div class="flex items-center justify-between py-1">
  <div class="relative flex items-center gap-2">
    <button class="absolute left-2.5 hover:text-accent-500" {...$trigger} {@attach melt(trigger)}>
      <QuickTooltip tooltip="Filter encounters" placement="top">
        <IconFilter class={active ? "text-accent-500" : ""} />
      </QuickTooltip>
    </button>
    <input
      type="text"
      maxlength="128"
      bind:value={search}
      class="block w-96 rounded-lg border border-neutral-600 bg-neutral-800 px-8 text-sm text-neutral-300 placeholder-neutral-500 focus:border-accent-500 focus:ring-0"
      placeholder="Search encounters, names, or class:name pairs"
      oninput={handleSearchInput}
    />
    <button
      class={["absolute inset-y-0 right-0 flex items-center pr-2", { hidden: search.length === 0 && !active }]}
      onclick={() => {
        search = "";
        encounterFilter.search = "";
        encounterFilter.reset();
      }}
    >
      <IconX />
    </button>
  </div>
  <div class="flex items-center gap-4">
    {#if selectMode && selected.size > 0}
      <button class="group rounded-md border border-neutral-700 p-1" {...$dialogTrigger} {@attach melt(dialogTrigger)}>
        <QuickTooltip tooltip="Delete selected encounters">
          <IconTrash class="text-neutral-300 group-hover:text-red-500/70" />
        </QuickTooltip>
      </button>
    {/if}
    <button
      class="mr-2 rounded-md border border-neutral-700 px-1 py-0.5 {selectMode
        ? 'bg-accent-500/80'
        : 'bg-neutral-800/80 hover:bg-neutral-700/70'}"
      onclick={() => {
        selectMode = !selectMode;
        if (!selectMode) {
          selected.clear();
        }
      }}
    >
      select
    </button>
  </div>
</div>

{#if $open}
  <div
    {...$menu}
    {@attach melt(menu)}
    class="z-20 flex max-h-96 w-96 flex-col rounded-md border border-neutral-600 bg-neutral-800/80 text-sm text-neutral-200 shadow-lg backdrop-blur-lg {settings
      .app.general.accentColor}"
    transition:fly={{ duration: 150, y: -10 }}
  >
    <div class="sticky top-0 flex items-center justify-between gap-2 rounded-t bg-neutral-900">
      <div class="flex items-center">
        {@render tab("Encounters")}
        {@render tab("Bosses")}
        {@render tab("Classes")}
        {@render tab("Characters")}
      </div>
      <button
        class="px-2 hover:text-accent-500 {active ? 'text-accent-500' : ''}"
        onclick={() => {
          search = "";
          encounterFilter.reset();
        }}
      >
        reset
      </button>
    </div>
    {#if currentTab === "Encounters"}
      <div class="flex flex-col gap-1 overflow-x-hidden overflow-y-auto py-1 text-xs">
        <div class="flex items-center space-x-4 px-3 py-1">
          <label class="flex items-center">
            <div class="mr-2">Raid Cleared</div>
            <input
              type="checkbox"
              bind:checked={encounterFilter.cleared}
              class="form-checkbox size-4 rounded-sm bg-neutral-700 checked:text-accent-500 focus:ring-0 focus:ring-offset-0"
            />
          </label>
          <label class="flex items-center">
            <div class="mr-2">Favorites</div>
            <input
              type="checkbox"
              bind:checked={encounterFilter.favorite}
              class="form-checkbox size-4 rounded-sm bg-neutral-700 checked:text-accent-500 focus:ring-0 focus:ring-offset-0"
            />
          </label>
        </div>
        <div class="flex flex-wrap px-1">
          {#each difficultyMap as difficulty}
            <button
              class="m-1 rounded border border-neutral-700 px-1 {encounterFilter.difficulty === difficulty
                ? 'bg-neutral-700'
                : 'bg-neutral-800/80 hover:bg-neutral-700/80'}"
              onclick={() => {
                encounterFilter.difficulty = encounterFilter.difficulty === difficulty ? "" : difficulty;
              }}
            >
              {difficulty}
            </button>
          {/each}
        </div>
        <div class="mx-2 h-px bg-neutral-600">&nbsp</div>
        <div class="flex flex-col px-1">
          {#each Object.entries(encounterMap).reverse() as raid}
            <div class="flex flex-wrap">
              {#each Object.keys(raid[1]) as encounter}
                <button
                  class="m-1 rounded border border-neutral-700 p-1 {encounterFilter.encounters.has(encounter)
                    ? 'bg-neutral-700'
                    : 'bg-neutral-800/80 hover:bg-neutral-700/80'}"
                  onclick={() => {
                    encounterFilter.encounters.has(encounter)
                      ? encounterFilter.encounters.delete(encounter)
                      : encounterFilter.encounters.add(encounter);
                  }}
                >
                  {encounter}
                </button>
              {/each}
            </div>
          {/each}
        </div>
      </div>
    {:else if currentTab === "Bosses"}
      <div class="flex flex-wrap px-1 py-2 text-xs">
        {#each bossList as boss}
          <button
            class="m-1 rounded border border-neutral-700 p-1 {encounterFilter.bosses.has(boss)
              ? 'bg-neutral-700'
              : 'bg-neutral-800/80 hover:bg-neutral-700/80'}"
            onclick={() => {
              encounterFilter.bosses.has(boss) ? encounterFilter.bosses.delete(boss) : encounterFilter.bosses.add(boss);
            }}
          >
            {boss}
          </button>
        {/each}
      </div>
    {:else if currentTab === "Classes"}
      <div class="flex flex-wrap overflow-y-auto px-1 py-2 text-xs">
        {#each classList.sort() as className (className)}
          <button
            class="m-1 flex items-center gap-1 rounded border border-neutral-700 p-1"
            onclick={() => {
              search += ` ${className.toLowerCase()}:`;
              encounterFilter.search = search;
            }}
          >
            <img src={getClassIcon(classNameToClassId[className])} alt="" class="size-5" />
            {className}
          </button>
        {/each}
      </div>
    {:else if currentTab === "Characters"}
      <div class="flex flex-col gap-1 overflow-y-auto px-1 py-2 text-xs">
        {#each characters as character (character.name)}
          <button
            class="flex items-center justify-between rounded border border-neutral-700 px-2 py-1 {encounterFilter.localPlayer ===
            character.name
              ? 'bg-neutral-700'
              : 'bg-neutral-800/80 hover:bg-neutral-700/80'}"
            onclick={() => {
              encounterFilter.localPlayer = encounterFilter.localPlayer === character.name ? "" : character.name;
            }}
          >
            <span class="flex items-center gap-1">
              {#if character.classId}
                <img src={getClassIcon(character.classId)} alt="" class="size-5" />
              {/if}
              {character.name}
            </span>
            {#if character.maxGearScore > 0}
              <span class="text-neutral-400">{Math.round(character.maxGearScore)}</span>
            {/if}
          </button>
        {/each}
        {#if characters.length === 0}
          <p class="px-2 text-neutral-400">No characters found.</p>
        {/if}
      </div>
    {/if}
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
      <h2 {...$title} {@attach melt(title)} class="font-semibold">Delete Encounters</h2>
      <p {...$description} {@attach melt(description)} class="text-center">
        Are you sure you want to delete the {selected.size} selected encounter(s)? This action is irreversible.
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
            await deleteEncounters({
              type: "ids",
              ids: [...selected]
            });
            selected.clear();
            selectMode = false;
            refresh = !refresh;
          }}
        >
          Confirm
        </button>
      </div>
    </div>
  </div>
{/if}
