<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { tick } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { Tween } from "svelte/motion";

  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { estherNameToIcon } from "#lib/constants/esthers.ts";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { EntityState } from "#lib/entity.svelte.js";
  import { IconExternalLink, IconFileClock } from "#lib/icons.ts";
  import { screenshot, settings } from "#lib/stores.svelte.js";
  import { EntityType, type Entity } from "#lib/types.ts";
  import { getClassIcon, isNameValid, LOA_BIBLE_URL } from "#lib/utils.ts";

  import { logColumns } from "./DamageMeterColumns.svelte";
  import PersonalBestIndicator from "./PersonalBestIndicator.svelte";
  import ArkPassiveTooltip from "./tooltips/ArkPassiveTooltip.svelte";
  import ClassTooltip from "./tooltips/ClassTooltip.svelte";

  interface Props {
    enc: EncounterState;
    entity: Entity;
    width: number;
    shadow?: boolean;
    sortable?: boolean;
  }

  let { enc, entity, width, shadow = false, sortable = true }: Props = $props();

  let entityState = new EntityState(entity, enc);
  $effect(() => {
    entityState.entity = entity;
    entityState.encounter = enc;
  });
  let hovering = $state(false);

  let tweenedValue = new Tween(enc.live ? 0 : width, {
    duration: 400,
    easing: cubicOut
  });
  $effect(() => {
    tweenedValue.set(width ?? 0);
  });

  let alpha = $derived(enc.live && !settings.app.meter.showClassColors ? 0 : 0.6);
</script>

<td class="pl-1">
  {#if settings.app.general.showEsther && entity.entityType === EntityType.ESTHER}
    <QuickTooltip tooltip={entityState.name}>
      <img class="table-cell size-5" src={getClassIcon(estherNameToIcon[entityState.name])} alt={entityState.name} />
    </QuickTooltip>
  {:else if entity.entityType === EntityType.DARK_GRENADE}
    <QuickTooltip tooltip={entityState.name}>
      <img class="table-cell size-5" src="/images/skills/battle_item_01_47.png" alt={entityState.name} />
    </QuickTooltip>
  {:else if entity.entityType === EntityType.ATROPINE}
    <QuickTooltip tooltip={entityState.name}>
      <img class="table-cell size-5" src="https://cdn.ags.lol/icon/battle_item_01_72.png" alt={entityState.name} />
    </QuickTooltip>
  {:else if entity.entityType === EntityType.NPC_BONUS}
    <QuickTooltip tooltip="NPC encounter bonuses">
      <img class="table-cell size-5" src="/images/icons/boss.png" alt="NPC encounter bonuses" />
    </QuickTooltip>
  {:else}
    <ClassTooltip {entity} />
  {/if}
</td>

<td colspan="2" onmouseenter={() => (hovering = true)} onmouseleave={() => (hovering = false)}>
  <div class="flex items-center justify-between gap-1.5">
    <div class="flex min-w-0 items-center gap-1">
      <div class="truncate">
        {#if [EntityType.DARK_GRENADE, EntityType.NPC_BONUS, EntityType.ATROPINE].includes(entity.entityType)}
          {entityState.name}
        {:else}
          <ArkPassiveTooltip state={entityState} />
        {/if}
      </div>
      {#if
        !screenshot.state &&
        entity.entityType === EntityType.PLAYER &&
        ((enc.live && settings.app.meter.profileShortcut) ||
          (!enc.live &&
            isNameValid(entityState.entity.name) &&
            hovering &&
            entityState.entity.entityType === EntityType.PLAYER))
      }
        <button
          class="shrink-0"
          title="View Character Profile"
          onclick={(e) => {
            e.stopPropagation();
            openUrl(LOA_BIBLE_URL + "/character/" + enc.region + "/" + entityState.entity.name);
          }}
        >
          <IconExternalLink class="size-3" />
        </button>
      {/if}
      {#if !screenshot.state && entityState.entity.loadoutHash && hovering}
        <button
          class="shrink-0 tracking-tighter hover:underline"
          title="View Loadout Snapshot"
          onclick={(e) => {
            e.stopPropagation();
            openUrl(LOA_BIBLE_URL + `/character/snapshot/${entityState.entity.loadoutHash}`);
          }}
        >
          <IconFileClock class="size-3" />
        </button>
      {/if}
    </div>
    {#if
      enc.live &&
      settings.app.meter.personalBest &&
      entity.entityType === EntityType.PLAYER &&
      entity.name === enc.localPlayer &&
      enc.personalBest
    }
      <PersonalBestIndicator {enc} />
    {/if}
  </div>
</td>

{#each logColumns as columnDef (columnDef.headerText)}
  {#if columnDef.show(enc)}
    {const isActiveSort = $derived(
      sortable &&
        ((enc.playerSort === "dps" && columnDef.headerText === "DPS") ||
          (enc.playerSort === "ndps" && columnDef.headerText === "nDPS") ||
          (enc.playerSort === "rdps" && columnDef.headerText === "rDPS") ||
          (enc.playerSort === "stagger" && columnDef.headerText === "STAG"))
    )}
    {const isEncounterSource = $derived(
      [EntityType.DARK_GRENADE, EntityType.NPC_BONUS, EntityType.ATROPINE].includes(entity.entityType)
    )}
    <td class="cursor-default px-1 text-center {isActiveSort ? 'bg-white/3' : ''}">
      {#snippet tooltip()}
        {#if columnDef.valueTooltip}
          {@render columnDef.valueTooltip(entityState)}
        {/if}
      {/snippet}

      {#if isEncounterSource && columnDef.headerText !== "rDPS"}
        -
      {:else}
        <QuickTooltip tooltip={columnDef.valueTooltip ? tooltip : null}>
          {@render columnDef.value(entityState)}
        </QuickTooltip>
      {/if}
    </td>
  {/if}
{/each}

<td
  class={["absolute left-0 -z-10 h-7 px-2 py-1", shadow && "shadow-md"]}
  style="background-color: rgb(from {entityState.color} r g b / {alpha}); width: {tweenedValue.current}%"
></td>
