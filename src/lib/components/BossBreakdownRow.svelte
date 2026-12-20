<script lang="ts">
  import { cubicOut } from "svelte/easing";
  import { Tween } from "svelte/motion";

  import type { EntityState } from "#lib/entity.svelte.js";
  import { SkillState } from "#lib/skill.svelte.js";
  import { settings } from "#lib/stores.svelte.js";
  import type { Skill } from "#lib/types.ts";
  import { abbreviateNumberSplit, customRound, rgbLinearShadeAdjust } from "#lib/utils.ts";

  import MeterRowLabel, { getMeterRowFill } from "./MeterRowLabel.svelte";
  import QuickTooltip from "./QuickTooltip.svelte";
  import { damageValue, percentValue } from "./Snippets.svelte";

  interface Props {
    skill: Skill;
    entityState: EntityState;
    width: number;
    index: number;
  }

  let { entityState, skill, width, index }: Props = $props();
  const compact = $derived(entityState.encounter.compactMeter);

  let skillState = $derived(new SkillState(skill, entityState));

  let color = "#164e63";

  const tweenedValue = new Tween(entityState.encounter.live ? 0 : width, {
    duration: 400,
    easing: cubicOut
  });

  $effect(() => {
    tweenedValue.set(width ?? 0);
  });
</script>

<MeterRowLabel state={entityState} {skill} />
<td class="px-1 text-center">
  <QuickTooltip tooltip={skill.totalDamage.toLocaleString()}>
    {@render damageValue(skillState.skillDamageString)}
  </QuickTooltip>
</td>
<td class="px-1 text-center" class:font-semibold={compact} class:text-meter-text={compact}>
  <QuickTooltip tooltip={skillState.skillDps.toLocaleString()}>
    {@render damageValue(skillState.skillDpsString)}
  </QuickTooltip>
</td>
<td class="px-1 text-center">
  {@render percentValue(customRound((skill.totalDamage / entityState.damageDealt) * 100))}
</td>
<td class="px-1 text-center">
  <QuickTooltip tooltip={skill.casts.toLocaleString() + " " + (skill.casts === 1 ? "cast" : "casts")}>
    {@render damageValue(abbreviateNumberSplit(skill.casts))}
  </QuickTooltip>
</td>
<td class="px-1 text-center">
  <QuickTooltip tooltip={skill.casts.toLocaleString() + " " + (skill.casts === 1 ? "cast" : "casts")}>
    {customRound(skill.casts / (entityState.encounter.duration / 1000 / 60))}
  </QuickTooltip>
</td>
<td
  class="absolute left-0 -z-10 h-7 px-2 py-1"
  style={getMeterRowFill(entityState, tweenedValue.current) ??
    `background-color: ${
      index % 2 === 1 && settings.app.general.splitLines
        ? rgbLinearShadeAdjust(color, -0.2, 0.6)
        : `rgb(from ${color} r g b / 0.6)`
    }; width: ${tweenedValue.current}%`}
></td>
