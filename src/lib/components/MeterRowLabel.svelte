<script module lang="ts">
  import type { EntityState } from "#lib/entity.svelte.js";
  import { settings } from "#lib/stores.svelte.js";
  import { EntityType } from "#lib/types.ts";

  export function getMeterRowFill(state: EntityState, width: number) {
    if (!state.encounter.compactMeter) return;
    const classColor = settings.app.meter.showClassColors && state.entity.entityType !== EntityType.BOSS;
    const color = classColor ? state.color : "var(--neutral)";
    return `width: ${width}%; --bar: ${color};`;
  }
</script>

<script lang="ts">
  import type { Skill } from "#lib/types.ts";
  import { formatPlayerName, getSkillIcon, normalizeIlvl } from "#lib/utils.ts";

  import QuickTooltip from "./QuickTooltip.svelte";
  import { skillTooltip } from "./Snippets.svelte";
  import ClassTooltip, { playerName } from "./tooltips/ClassTooltip.svelte";

  let { state, skill }: { state: EntityState; skill?: Skill } = $props();
  const player = $derived(state.entity);
  const compact = $derived(state.encounter.compactMeter);
</script>

{#snippet icon()}
  {#if skill}
    <QuickTooltip tooltip={skill.name}>
      <img
        class="size-5"
        src={getSkillIcon(skill.icon)}
        alt={skill.name}
        onerror={(e) => {
          const fallback = getSkillIcon("");
          if (e.currentTarget.getAttribute("src") !== fallback) e.currentTarget.setAttribute("src", fallback);
        }}
      />
    </QuickTooltip>
  {:else}
    <ClassTooltip entity={player} />
  {/if}
{/snippet}

{#snippet name()}
  {#if skill}
    <QuickTooltip tooltip={skillTooltip} tooltipProps={skill} class="truncate">
      {skill.name}
    </QuickTooltip>
  {:else}
    <QuickTooltip tooltip={compact ? playerName : state.name} tooltipProps={state} class="truncate">
      {compact ? formatPlayerName(player, false) : state.name}
    </QuickTooltip>
    {#if compact && settings.app.general.showGearScore && player.gearScore > 0}
      <span class="text-[.875em] font-normal text-meter-muted">{normalizeIlvl(player.gearScore)}</span>
    {/if}
  {/if}
{/snippet}

{#if compact}
  {const self = $derived(!skill && player.name === state.encounter.localPlayer)}
  <td class="[&_img]:size-[1.25em] [&_img]:max-w-none">
    <div class="flex items-center gap-[.3em] px-[.45em]">
      {#if player.entityType !== EntityType.BOSS || skill?.icon}
        {@render icon()}
      {/if}
      <div
        class={[
          "flex h-[1.35em] min-w-0 flex-wrap items-baseline gap-x-1.5 overflow-hidden leading-[1.35]",
          {
            "font-[650]": self,
            "text-meter-accent": self && !player.isDead,
            "text-meter-dead": !skill && player.isDead
          }
        ]}
      >
        {@render name()}
      </div>
    </div>
  </td>
{:else}
  <td class="pl-1">{@render icon()}</td>
  <td class={skill ? "-left-px" : ""} colspan="2">
    <div class="flex truncate">{@render name()}</div>
  </td>
{/if}
