<script lang="ts" module>
  export { damageValue, percentValue, skillTooltip, middot, badTooltip, fadTooltip, difficultyColor };
</script>

<script lang="ts">
  import { EntityState } from "#lib/entity.svelte.ts";
  import type { Skill } from "#lib/types.ts";

  import SkillTooltip from "./tooltips/SkillTooltip.svelte";
</script>

{#snippet middot()}
  <div class="mx-1 text-neutral-400">&middot;</div>
{/snippet}

{#snippet skillTooltip(skill: Skill)}
  <SkillTooltip {skill} />
{/snippet}

<!-- Render value + units -->
{#snippet damageValue(val: [number, string])}
  {val[0]}<span class="text-xxs text-gray-300">{val[1]}</span>
{/snippet}

<!-- Render value + percent -->
{#snippet percentValue(val: string | number)}
  {val}<span class="text-xxs text-gray-300">%</span>
{/snippet}

{#snippet difficultyColor(difficulty: string)}
  <span
    class={{
      "text-yellow-300": difficulty === "Hard" || difficulty === "Extreme Hard" || difficulty === "Level 2",
      "text-amber-600": difficulty === "Inferno" || difficulty === "Challenge" || difficulty === "Trial",
      "text-cyan-400": difficulty === "Solo",
      "text-lime-300": difficulty === "Matching",
      "text-violet-400": difficulty === "Nightmare" || difficulty === "Extreme Nightmare",
      "text-purple-500": difficulty === "Extreme" || difficulty === "The First",
      "text-rose-300": difficulty === "Level 3"
    }}
  >
    {difficulty}
  </span>
{/snippet}

{#snippet badTooltip(state: EntityState)}
  <span>
    Raw Back Attack
    {@render percentValue(state.baPercentage)}
  </span>
{/snippet}

{#snippet fadTooltip(state: EntityState)}
  <span>
    Raw Front Attack
    {@render percentValue(state.faPercentage)}
  </span>
{/snippet}
