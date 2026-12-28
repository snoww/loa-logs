<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { flip } from "svelte/animate";

  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import type { EncounterState } from "#lib/encounter.svelte.js";
  import { EntityState } from "#lib/entity.svelte.js";
  import { IconExternalLink, IconFileClock } from "#lib/icons.ts";
  import { settings } from "#lib/stores.svelte.js";
  import { EntityType, type Entity } from "#lib/types.ts";
  import {
    abbreviateNumberSplit,
    customRound,
    isNameValid,
    isSupportSpec,
    LOA_BIBLE_URL,
    rgbLinearShadeAdjust
  } from "#lib/utils.ts";

  import { multiCritColumns } from "./CritColumns.svelte";
  import { skillInterruptsTooltip, unbuffedDamageTooltip, unbuffedDpsTooltip } from "./DamageMeterColumns.svelte";
  import { getMeterRowFill } from "./MeterRowLabel.svelte";
  import PlayerBreakdownHeader from "./PlayerBreakdownHeader.svelte";
  import PlayerBreakdownRow from "./PlayerBreakdownRow.svelte";
  import { badTooltip, fadTooltip } from "./Snippets.svelte";
  import ArkPassiveTooltip from "./tooltips/ArkPassiveTooltip.svelte";
  import ClassTooltip from "./tooltips/ClassTooltip.svelte";

  interface Props {
    handleRightClick: () => void;
    entity: Entity;
    enc: EncounterState;
  }

  let { entity, enc, handleRightClick }: Props = $props();
  const compact = $derived(enc.compactMeter);
  const profileLabel = "View Character Profile";
  const snapshotLabel = "View Loadout Snapshot";
  let entityState = new EntityState(entity, enc);
  const dpsTooltip = $derived((enc.live && enc.duration <= 0 ? 0 : entityState.dps).toLocaleString());
  let showNDamage = $derived(!isSupportSpec(entity.spec) && enc.curSettings.breakdown.ndps && enc.anyRdpsContributions);
  $effect(() => {
    entityState.entity = entity;
    entityState.encounter = enc;
  });
</script>

<thead class="z-30 h-6 {enc.live ? 'sticky top-0 backdrop-blur-lg' : ''}">
  <tr class="bg-neutral-950/80">
    <PlayerBreakdownHeader {entityState} {handleRightClick} {compact} />
  </tr>
</thead>

<tbody class="relative z-10">
  {#if entity.entityType !== EntityType.ESTHER}
    <tr
      class={[
        "h-7 px-2 py-1 text-xxs",
        settings.app.general.underlineHovered && "hover:underline",
        compact && "font-semibold"
      ]}
    >
      {#if !compact}
        <td class="pl-1">
          <ClassTooltip {entity} />
        </td>
      {/if}
      <td colspan={compact ? 1 : 2} class={{ "text-meter-accent": compact && entity.name === enc.localPlayer }}>
        <div class="flex gap-1 {compact ? 'items-center px-[.45em] [&_img]:size-[1.25em] [&_img]:max-w-none' : ''}">
          {#if compact}<ClassTooltip {entity} />{/if}
          <div class="truncate">
            <ArkPassiveTooltip state={entityState} />
          </div>
          {#if isNameValid(entityState.entity.name) && entityState.entity.entityType === EntityType.PLAYER}
            <button
              class="shrink-0"
              aria-label={profileLabel}
              title={compact ? undefined : profileLabel}
              onclick={(e) => {
                e.stopPropagation();
                openUrl(LOA_BIBLE_URL + "/character/" + enc.region + "/" + entityState.entity.name);
              }}
            >
              <QuickTooltip tooltip={compact ? profileLabel : null}>
                <IconExternalLink class="size-3" />
              </QuickTooltip>
            </button>
          {/if}
          {#if entityState.entity.loadoutHash}
            <button
              class="shrink-0 tracking-tighter hover:underline"
              aria-label={snapshotLabel}
              title={compact ? undefined : snapshotLabel}
              onclick={(e) => {
                e.stopPropagation();
                openUrl(LOA_BIBLE_URL + `/character/snapshot/${entityState.entity.loadoutHash}`);
              }}
            >
              <QuickTooltip tooltip={compact ? snapshotLabel : null}>
                <IconFileClock class="size-3" />
              </QuickTooltip>
            </button>
          {/if}
        </div>
      </td>
      {#if entityState.isSupport}
        {#if entityState.hasUdpsContributions}
          <td class="px-1 text-center">
            <QuickTooltip tooltip={entityState.totalDamageBuffed.toLocaleString()}>
              {entityState.totalDamageBuffedString[0]}<span class="text-xxs text-gray-300">
                {entityState.totalDamageBuffedString[1]}
              </span>
            </QuickTooltip>
          </td>
        {/if}
        {#if entityState.hasUdpsContributions}
          <td class="px-1 text-center">
            <QuickTooltip tooltip={entityState.totalDpsBuffed.toLocaleString()}>
              {entityState.totalDpsBuffedString[0]}<span class="text-xxs text-gray-300">
                {entityState.totalDpsBuffedString[1]}
              </span>
            </QuickTooltip>
          </td>
        {/if}
        {#if entityState.hasUdpsContributions}
          {const supportDamagePercent = $derived(
            ((entityState.totalDamageBuffed / enc.totalDamageDealt) * 100).toFixed(1)
          )}
          <td class="px-1 text-center">
            <QuickTooltip tooltip="Contributed {supportDamagePercent}% of total raid damage">
              {supportDamagePercent}<span class="text-xs text-gray-300">%</span>
            </QuickTooltip>
          </td>
        {/if}
        {#if enc.curSettings.breakdown.damage}
          <td class="px-1 text-center">
            <QuickTooltip tooltip={entity.damageStats.damageDealt.toLocaleString()}>
              {entityState.damageDealtString[0]}<span class="text-xxs text-gray-300">
                {entityState.damageDealtString[1]}
              </span>
            </QuickTooltip>
          </td>
        {/if}
        {#if enc.curSettings.breakdown.dps}
          <td class="px-1 text-center">
            <QuickTooltip tooltip={dpsTooltip}>
              {entityState.dpsString[0]}<span class="text-xxs text-gray-300">{entityState.dpsString[1]}</span>
            </QuickTooltip>
          </td>
        {/if}
        {#if enc.curSettings.breakdown.damagePercent}
          <td class="px-1 text-center">{entityState.damagePercentage}<span class="text-xs text-gray-300">%</span></td>
        {/if}
        {#if enc.curSettings.breakdown.unbuffedDamage && entityState.anyUnbuffedDamage}
          {const unbuffedDamage = $derived(abbreviateNumberSplit(entity.damageStats.unbuffedDamage))}
          <td class="px-1 text-center">
            <QuickTooltip tooltip={unbuffedDamageTooltip} tooltipProps={entityState}>
              {unbuffedDamage[0]}<span class="text-xxs text-gray-300">{unbuffedDamage[1]}</span>
            </QuickTooltip>
          </td>
        {/if}
        {#if enc.curSettings.breakdown.unbuffedDps && entityState.anyUnbuffedDamage}
          {const unbuffedDps = $derived(abbreviateNumberSplit(entity.damageStats.unbuffedDps))}
          <td class="px-1 text-center">
            <QuickTooltip tooltip={unbuffedDpsTooltip} tooltipProps={entityState}>
              {unbuffedDps[0]}<span class="text-xxs text-gray-300">{unbuffedDps[1]}</span>
            </QuickTooltip>
          </td>
        {/if}
        {#if showNDamage}
          {#if entity.damageStats.rdpsDamageReceived > 0}
            {const ndmg = $derived(abbreviateNumberSplit(entityState.baseDamage))}
            <td class="px-1 text-center">
              <QuickTooltip tooltip={entityState.baseDamage.toLocaleString()}>
                {ndmg[0]}<span class="text-xxs text-gray-300">{ndmg[1]}</span>
              </QuickTooltip>
            </td>
          {:else}
            <td class="px-1 text-center">-</td>
          {/if}
        {/if}
        {#if showNDamage}
          {#if entity.damageStats.rdpsDamageReceived > 0}
            <td class="px-1 text-center">
              <QuickTooltip tooltip={entityState.ndps.toLocaleString()}>
                {entityState.ndpsString[0]}<span class="text-xxs text-gray-300">{entityState.ndpsString[1]}</span>
              </QuickTooltip>
            </td>
          {:else}
            <td class="px-1 text-center">-</td>
          {/if}
        {/if}
      {:else}
        {#if enc.curSettings.breakdown.damage}
          <td class="px-1 text-center">
            <QuickTooltip tooltip={entity.damageStats.damageDealt.toLocaleString()}>
              {entityState.damageDealtString[0]}<span class="text-xxs text-gray-300">
                {entityState.damageDealtString[1]}
              </span>
            </QuickTooltip>
          </td>
        {/if}
        {#if enc.curSettings.breakdown.unbuffedDamage && entityState.anyUnbuffedDamage}
          {const unbuffedDamage = $derived(abbreviateNumberSplit(entity.damageStats.unbuffedDamage))}
          <td class="px-1 text-center">
            <QuickTooltip tooltip={unbuffedDamageTooltip} tooltipProps={entityState}>
              {unbuffedDamage[0]}<span class="text-xxs text-gray-300">{unbuffedDamage[1]}</span>
            </QuickTooltip>
          </td>
        {/if}
        {#if showNDamage}
          {#if entity.damageStats.rdpsDamageReceived > 0}
            {const ndmg = $derived(abbreviateNumberSplit(entityState.baseDamage))}
            <td class="px-1 text-center">
              <QuickTooltip tooltip={entityState.baseDamage.toLocaleString()}>
                {ndmg[0]}<span class="text-xxs text-gray-300">{ndmg[1]}</span>
              </QuickTooltip>
            </td>
          {:else}
            <td class="px-1 text-center">-</td>
          {/if}
        {/if}
        {#if enc.curSettings.breakdown.dps}
          <td class="px-1 text-center">
            <QuickTooltip tooltip={dpsTooltip}>
              {entityState.dpsString[0]}<span class="text-xxs text-gray-300">{entityState.dpsString[1]}</span>
            </QuickTooltip>
          </td>
        {/if}
        {#if enc.curSettings.breakdown.unbuffedDps && entityState.anyUnbuffedDamage}
          {const unbuffedDps = $derived(abbreviateNumberSplit(entity.damageStats.unbuffedDps))}
          <td class="px-1 text-center">
            <QuickTooltip tooltip={unbuffedDpsTooltip} tooltipProps={entityState}>
              {unbuffedDps[0]}<span class="text-xxs text-gray-300">{unbuffedDps[1]}</span>
            </QuickTooltip>
          </td>
        {/if}
        {#if showNDamage}
          {#if entity.damageStats.rdpsDamageReceived > 0}
            <td class="px-1 text-center">
              <QuickTooltip tooltip={entityState.ndps.toLocaleString()}>
                {entityState.ndpsString[0]}<span class="text-xxs text-gray-300">{entityState.ndpsString[1]}</span>
              </QuickTooltip>
            </td>
          {:else}
            <td class="px-1 text-center">-</td>
          {/if}
        {/if}
        {#if enc.curSettings.breakdown.damagePercent}
          <td class="px-1 text-center">{entityState.damagePercentage}<span class="text-xs text-gray-300">%</span></td>
        {/if}
      {/if}
      {#if enc.curSettings.breakdown.critRate}
        <td class="px-1 text-center">{entityState.critPercentage}<span class="text-xxs text-gray-300">%</span></td>
      {/if}
      {#if !enc.live && settings.app.logs.breakdown.adjustedCritRate}
        <td class="px-1 text-center">-</td>
      {/if}
      {#if enc.curSettings.breakdown.critDmg}
        <td class="px-1 text-center">{entityState.critDmgPercentage}<span class="text-xxs text-gray-300">%</span></td>
      {/if}
      {#each multiCritColumns as column (column.setting)}
        {#if enc.curSettings.breakdown[column.setting] && entityState.critStats}
          <td class="px-1 text-center">
            {@render column.value(entityState)}
          </td>
        {/if}
      {/each}
      {#if entityState.anyFrontAttacks && enc.curSettings.breakdown.frontAtk && !enc.curSettings.positionalDmgPercent}
        <td class="px-1 text-center">{entityState.faPercentage}<span class="text-xxs text-gray-300">%</span></td>
      {/if}
      {#if entityState.anyFrontAttacks && enc.curSettings.breakdown.frontAtk && enc.curSettings.positionalDmgPercent}
        <td class="px-1 text-center">
          <QuickTooltip tooltip={fadTooltip} tooltipProps={entityState}>
            {entityState.fadPercentage}<span class="text-xxs text-gray-300">%</span>
          </QuickTooltip>
        </td>
      {/if}
      {#if entityState.anyBackAttacks && enc.curSettings.breakdown.backAtk && !enc.curSettings.positionalDmgPercent}
        <td class="px-1 text-center">{entityState.baPercentage}<span class="text-xxs text-gray-300">%</span></td>
      {/if}
      {#if entityState.anyBackAttacks && enc.curSettings.breakdown.backAtk && enc.curSettings.positionalDmgPercent}
        <td class="px-1 text-center">
          <QuickTooltip tooltip={badTooltip} tooltipProps={entityState}>
            {entityState.badPercentage}<span class="text-xxs text-gray-300">%</span>
          </QuickTooltip>
        </td>
      {/if}
      {#if entityState.anySupportBuff && enc.curSettings.breakdown.percentBuffBySup}
        <td class="px-1 text-center">
          {customRound((entity.damageStats.buffedBySupport / entityState.damageDealtWithoutSpecialOrHa) * 100)}<span
            class="text-xxs text-gray-300"
          >
            %
          </span>
        </td>
      {/if}
      {#if entityState.anySupportBrand && enc.curSettings.breakdown.percentBrand}
        <td class="px-1 text-center">
          {customRound((entity.damageStats.debuffedBySupport / entityState.damageDealtWithoutSpecialOrHa) * 100)}<span
            class="text-xxs text-gray-300"
          >
            %
          </span>
        </td>
      {/if}
      {#if entityState.anySupportIdentity && enc.curSettings.breakdown.percentIdentityBySup}
        <td class="px-1 text-center">
          {customRound((entity.damageStats.buffedByIdentity / entityState.damageDealtWithoutSpecialOrHa) * 100)}<span
            class="text-xxs text-gray-300"
          >
            %
          </span>
        </td>
      {/if}
      {#if entityState.anySupportHat && enc.curSettings.breakdown.percentHatBySup}
        <td class="px-1 text-center">
          {customRound(((entity.damageStats.buffedByHat ?? 0) / entityState.damageDealtWithoutSpecial) * 100)}<span
            class="text-xxs text-gray-300"
          >
            %
          </span>
        </td>
      {/if}
      {#if enc.curSettings.breakdown.avgDamage}
        <td class="px-1 text-center">-</td>
        <td class="px-1 text-center">-</td>
      {/if}
      {#if enc.curSettings.breakdown.maxDamage}
        <td class="px-1 text-center">-</td>
        <td class={["px-1 text-center", enc.live && "hidden"]}>-</td>
      {/if}
      {#if enc.curSettings.breakdown.casts}
        <td class="px-1 text-center">
          {entity.skillStats.casts}
        </td>
      {/if}
      {#if enc.curSettings.breakdown.cpm}
        <td class="px-1 text-center">
          {customRound(entity.skillStats.casts / (entityState.encounter.duration / 1000 / 60))}
        </td>
      {/if}
      {#if enc.curSettings.breakdown.hits}
        <td class="px-1 text-center">
          {entity.skillStats.hits}
        </td>
      {/if}
      {#if enc.curSettings.breakdown.hpm}
        <td class="px-1 text-center">
          {#if entity.skillStats.hits === 0}
            0
          {:else}
            {customRound(entity.skillStats.hits / (entityState.encounter.duration / 1000 / 60))}
          {/if}
        </td>
      {/if}
      {#if entityState.anyCooldownRatio}
        <td class="px-1 text-center">-</td>
      {/if}
      {#if entityState.anyStagger}
        {const stagger = $derived(abbreviateNumberSplit(entity.damageStats.stagger))}
        <td class="px-1 text-center">
          <QuickTooltip tooltip={entity.damageStats.stagger.toLocaleString()}>
            {stagger[0]}<span class="text-xxs text-gray-300">{stagger[1]}</span>
          </QuickTooltip>
        </td>
      {/if}
      {#if enc.curSettings.breakdown.interrupts && entityState.anySkillInterrupts}
        <td class="px-1 text-center">
          <QuickTooltip tooltip={skillInterruptsTooltip} tooltipProps={entityState}>
            {#if entityState.skillInterrupts.total > 0}
              {entityState.skillInterrupts.total}
            {:else}
              -
            {/if}
          </QuickTooltip>
        </td>
      {/if}
      {#if entityState.hasDrContributions}
        <td class="px-1 text-center">
          <QuickTooltip tooltip={entityState.totalDamageReduced.toLocaleString()}>
            {entityState.totalDamageReducedString[0]}<span class="text-xxs text-gray-300">
              {entityState.totalDamageReducedString[1]}
            </span>
          </QuickTooltip>
        </td>
      {/if}
      <td
        class="absolute left-0 -z-10 h-7 w-full px-2 py-1"
        style={
          getMeterRowFill(entityState, 100) ??
          `background-color: ${
            settings.app.general.splitLines
              ? rgbLinearShadeAdjust(entityState.color, -0.2, 0.6)
              : `rgb(from ${entityState.color} r g b / 0.6)`
          }`
        }
      ></td>
    </tr>
  {/if}
  {#each entityState.skills as skill, i (skill.id)}
    <tr
      animate:flip={{ duration: 200 }}
      class="h-7 px-2 py-1 text-xxs {settings.app.general.underlineHovered ? 'hover:underline' : ''}"
    >
      <PlayerBreakdownRow {skill} {entityState} {compact} width={entityState.skillDamagePercentages[i]!} index={i} />
    </tr>
  {/each}
</tbody>
