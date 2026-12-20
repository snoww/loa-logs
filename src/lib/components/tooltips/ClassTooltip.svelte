<script module lang="ts">
  import type { EntityState } from "#lib/entity.svelte.ts";
  import type { Entity } from "#lib/types.ts";

  export { playerName };
</script>

<script lang="ts">
  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { getClassIcon } from "#lib/utils.ts";

  const { entity }: { entity: Entity } = $props();
</script>

{#snippet playerName(state: EntityState)}
  <span>
    <strong class="text-meter-accent">{state.name || state.entity.class}</strong>
    {#if state.entity.spec && state.entity.spec !== "Unknown"}
      <span class="text-meter-muted">{state.entity.spec}</span>
    {/if}
  </span>
{/snippet}

<QuickTooltip tooltip={entity.spec && entity.spec !== "Unknown" ? `${entity.spec} ${entity.class}` : entity.class}>
  <img class="table-cell size-5" src={getClassIcon(entity.classId)} alt={entity.class} />
</QuickTooltip>
