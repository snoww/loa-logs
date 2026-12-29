<script lang="ts">
  import { BattleItemData } from "#lib/constants/BattleItem.ts";
  import { settings } from "#lib/stores.svelte.js";
  import type { Entity } from "#lib/types.ts";
  import { getSkillIcon, rgbLinearShadeAdjust } from "#lib/utils.ts";

  let { player }: { player: Entity } = $props();

  const color = $derived(settings.classColors[player.class] ?? "#fff");
  const items = $derived.by(() => {
    const grouped = new Map<string, { name: string; icon: string; uses: number }>();
    for (const [id, uses] of Object.entries(player.damageStats.battleItems ?? {})) {
      const item = BattleItemData[+id];
      const name = item?.[0].replace(/ \(Bound\)$/, "") ?? `#${id}`;
      const row = grouped.get(name);
      if (row) row.uses += uses;
      else grouped.set(name, { name, icon: item ? `${item[1]}.png` : "", uses });
    }
    return [...grouped.values()].sort((a, b) => b.uses - a.uses);
  });
</script>

{#if items.length}
  <div class="mt-4 font-medium">Battle Items</div>
  <table class="relative isolate mt-2 w-full table-fixed">
    <thead class="z-30 h-6">
      <tr class="bg-neutral-900">
        <th class="w-full px-2 text-left font-normal"></th>
        <th class="w-14 font-normal">Uses</th>
      </tr>
    </thead>
    <tbody class="relative z-10">
      {#each items as item, i (item.name)}
        <tr class="h-6 px-2 py-1 text-xxs {settings.app.general.underlineHovered ? 'hover:underline' : ''}">
          <td class="px-1">
            <div class="flex items-center space-x-1">
              <img class="size-5" src={getSkillIcon(item.icon)} alt={item.name} />
              <div class="truncate pl-px">{item.name}</div>
            </div>
          </td>
          <td class="px-1 text-center">{item.uses}</td>
          <td
            class="absolute left-0 -z-10 h-6 px-2 py-1"
            style="background-color: {i % 2 === 1 && settings.app.general.splitLines
              ? rgbLinearShadeAdjust(color, -0.2, 0.6)
              : `rgb(from ${color} r g b / 0.6)`}; width: {(item.uses / items[0]!.uses) * 100}%"
          ></td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}
