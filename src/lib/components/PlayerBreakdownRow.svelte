<script lang="ts">
  import { cubicOut } from "svelte/easing";
  import { Tween } from "svelte/motion";

  import type { LogColumn } from "#lib/column.ts";
  import type { EntityState } from "#lib/entity.svelte.js";
  import { SkillState } from "#lib/skill.svelte.js";
  import { settings } from "#lib/stores.svelte.js";
  import type { Skill } from "#lib/types.ts";
  import { rgbLinearShadeAdjust } from "#lib/utils.ts";

  import MeterRowLabel, { getMeterRowFill } from "./MeterRowLabel.svelte";
  import { getSortedBreakdownColumns } from "./PlayerBreakdownColumns.svelte";
  import QuickTooltip from "./QuickTooltip.svelte";

  interface Props {
    skill: Skill;
    entityState: EntityState;
    compact: boolean;
    width: number;
    shadow?: boolean;
    index: number;
  }

  let { skill, entityState, compact, width, shadow = false, index }: Props = $props();

  let skillState = $derived(new SkillState(skill, entityState));
  let columns = $derived(getSortedBreakdownColumns(entityState.isSupport));
  let tweenedValue = new Tween(entityState.encounter.live ? 0 : width, {
    duration: 400,
    easing: cubicOut
  });
  $effect(() => {
    tweenedValue.set(width ?? 0);
  });

  function isActiveSort(columnDef: LogColumn<EntityState, SkillState>): boolean {
    if (entityState.skillSort === "stagger") return columnDef.headerText === "STAG";
    if (entityState.skillSort === "buffed" && entityState.isSupport) return columnDef.headerText === "bDMG";
    return columnDef.headerText === "DMG";
  }
</script>

<MeterRowLabel state={entityState} {skill} />

{#each columns as columnDef (columnDef.headerText)}
  {#if columnDef.show(entityState)}
    {const active = $derived(isActiveSort(columnDef))}
    <td
      class="cursor-default px-1 text-center {compact && active ? 'font-semibold text-meter-text' : ''}"
      style={
        active && (!compact || settings.app.meter.showClassColors)
          ? `background-color: rgb(from ${entityState.color} r g b / 0.05)`
          : ""
      }
    >
      {#snippet tooltip()}
        {#if columnDef.valueTooltip}
          {@render columnDef.valueTooltip(skillState)}
        {/if}
      {/snippet}

      <QuickTooltip tooltip={columnDef.valueTooltip ? tooltip : null}>
        {@render columnDef.value(skillState)}
      </QuickTooltip>
    </td>
  {/if}
{/each}

<td
  class={["absolute left-0 -z-10 h-7 px-2 py-1", shadow && "shadow-md"]}
  style={
    getMeterRowFill(entityState, tweenedValue.current) ??
    `background-color: ${
      index % 2 === 1 && settings.app.general.splitLines
        ? rgbLinearShadeAdjust(entityState.color, -0.2, 0.6)
        : `rgb(from ${entityState.color} r g b / 0.6)`
    }; width: ${tweenedValue.current}%`
  }
></td>
