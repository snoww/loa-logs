<script lang="ts">
  import type { LogColumn } from "#lib/column.ts";
  import type { EntityState } from "#lib/entity.svelte.js";
  import type { SkillState } from "#lib/skill.svelte.js";
  import { settings } from "#lib/stores.svelte.js";

  import Back from "./Back.svelte";
  import { getSortedBreakdownColumns } from "./PlayerBreakdownColumns.svelte";
  import QuickTooltip from "./QuickTooltip.svelte";

  let {
    entityState,
    handleRightClick,
    compact
  }: { entityState: EntityState; handleRightClick: () => void; compact: boolean } = $props();
  let columns = $derived(getSortedBreakdownColumns(entityState.isSupport));

  function isActiveSort(columnDef: LogColumn<EntityState, SkillState>): boolean {
    if (entityState.skillSort === "stagger") return columnDef.headerText === "STAG";
    if (entityState.skillSort === "buffed" && entityState.isSupport) return columnDef.headerText === "bDMG";
    return columnDef.headerText === "DMG";
  }

  function handleClick(columnDef: LogColumn<EntityState, SkillState>): void {
    if (isActiveSort(columnDef)) return;
    const isStaggerCol = columnDef.headerText === "STAG" && entityState.anyStagger;
    const isDmgCol = columnDef.headerText === "DMG" || columnDef.headerText === "bDMG";
    if (isStaggerCol) {
      entityState.skillSort = "stagger";
    } else if (isDmgCol && entityState.skillSort === "stagger") {
      entityState.skillSort = "damage";
    } else if (isDmgCol && entityState.isSupport) {
      entityState.skillSort = entityState.skillSort === "buffed" ? "damage" : "buffed";
    }
  }

  function isToggleable(columnDef: LogColumn<EntityState, SkillState>): boolean {
    return (
      (columnDef.headerText === "STAG" && entityState.anyStagger) ||
      columnDef.headerText === "DMG" ||
      columnDef.headerText === "bDMG"
    );
  }
</script>

<th class="px-2 font-normal {compact ? 'w-[14.8em]' : 'w-7'}">
  <Back {handleRightClick} />
</th>
{#if !compact}
  <th class="w-14 px-2 text-left font-normal"></th>
  <th class="w-full"></th>
{/if}
{#each columns as columnDef (columnDef.headerText)}
  {#if columnDef.show(entityState)}
    {const active = $derived(isActiveSort(columnDef))}
    <th
      class="font-normal {compact ? 'w-[4.6em]' : (columnDef.width ?? 'w-12')} {isToggleable(columnDef)
        ? 'cursor-pointer underline underline-offset-2'
        : ''} {compact && active ? 'text-meter-accent' : ''}"
      style={
        active && (!compact || settings.app.meter.showClassColors)
          ? `background-color: rgb(from ${entityState.color} r g b / 0.10)`
          : ""
      }
      onclick={() => handleClick(columnDef)}
    >
      <QuickTooltip tooltip={columnDef.headerTooltip}>{columnDef.headerText}</QuickTooltip>
    </th>
  {/if}
{/each}
