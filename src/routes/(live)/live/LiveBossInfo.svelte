<script lang="ts">
  import { onDestroy } from "svelte";
  import { linear } from "svelte/easing";
  import { Tween } from "svelte/motion";

  import QuickTooltip from "#lib/components/QuickTooltip.svelte";
  import { bossHpBarColors } from "#lib/constants/encounters.ts";
  import { settings } from "#lib/stores.svelte.js";
  import type { Entity } from "#lib/types.ts";
  import { abbreviateNumberSplit, getBossHpBars } from "#lib/utils.ts";
  import { broadcastLiveMessage } from "#lib/utils/live.svelte.js";

  let { boss, compact = false }: { boss: Entity; compact?: boolean } = $props();

  let bossHp = $derived(boss.currentHp < 0 ? 0 : boss.currentHp);
  let bossShield = $derived(boss.currentShield);
  let bossTotalBars = $derived.by(() => {
    if (settings.app.meter.bossHpBar) {
      return getBossHpBars(boss);
    } else {
      return 1;
    }
  });
  let bossCurrentBars = $derived.by(() => {
    if (bossTotalBars && !boss.isDead) {
      if (bossHp === boss.maxHp) {
        return bossTotalBars;
      } else {
        if (bossShield > 0) {
          return Math.round(((bossHp + bossShield) / boss.maxHp) * bossTotalBars);
        } else {
          return Math.ceil((bossHp / boss.maxHp) * bossTotalBars);
        }
      }
    } else {
      return 0;
    }
  });

  let bossCurrentPercentage = $derived.by(() => {
    if (boss.isDead || bossHp < 0) {
      return 0;
    } else {
      return (bossHp / boss.maxHp) * 100;
    }
  });

  // [current bar color, next bar color]
  let bossBarColor = $derived([
    bossHpBarColors[bossCurrentBars % bossHpBarColors.length],
    bossHpBarColors[(bossCurrentBars - 1) % bossHpBarColors.length]
  ]);

  let bossCurrentHp = $derived.by(() => {
    if (boss.isDead || bossHp < 0) {
      return abbreviateNumberSplit(0);
    } else {
      return abbreviateNumberSplit(bossHp);
    }
  });
  let bossMaxHp = $derived(abbreviateNumberSplit(boss.maxHp));
  let bossShieldHp = $derived(abbreviateNumberSplit(bossShield));
  const hpPercent = $derived(boss.maxHp > 0 ? `${bossCurrentPercentage.toFixed(1)}%` : "");

  const tweenBossHpBar = new Tween(100, {
    duration: 200,
    easing: linear
  });

  $effect(() => {
    if (compact) return;
    if (boss.isDead || bossHp <= 0) {
      tweenBossHpBar.set(0);
    } else if (bossHp !== boss.maxHp) {
      const bossHpPerBar = boss.maxHp / bossTotalBars;
      tweenBossHpBar.set(((bossHp % bossHpPerBar) / bossHpPerBar) * 100);
    } else {
      tweenBossHpBar.set(100);
    }
  });

  $effect.pre(() => {
    if (settings.app.general.experimentalFeatures) {
      broadcastLiveMessage({
        type: "bossStatus",
        data: {
          name: boss.name,
          isDead: boss.isDead,
          currentHp: boss.currentHp,
          maxHp: boss.maxHp,
          currentShield: boss.currentShield,
          totalBars: bossTotalBars,
          currentBars: bossCurrentBars
        }
      });
    }
  });

  onDestroy(() => {
    if (settings.app.general.experimentalFeatures) {
      broadcastLiveMessage({
        type: "bossStatus",
        data: null
      });
    }
  });
</script>

{#if compact}
  {#snippet bossDetails()}
    <div class="font-semibold text-meter-accent">{boss.name}</div>
    <div class="mt-1 flex justify-between gap-4">
      <span class="text-meter-muted">HP</span>
      <span>
        {(boss.isDead ? 0 : bossHp).toLocaleString()} / {boss.maxHp.toLocaleString()}
        {#if hpPercent}<span class="text-meter-muted">({hpPercent})</span>{/if}
      </span>
    </div>
    {#if bossShield > 0}
      <div class="flex justify-between gap-4">
        <span class="text-meter-muted">Shield</span>
        <span class="text-sky-200">{bossShield.toLocaleString()}</span>
      </div>
    {/if}
  {/snippet}
  <div class="@container min-w-0 flex-1" data-tauri-drag-region>
    <QuickTooltip tooltip={bossDetails} delay={150} class="w-fit max-w-full">
      <div class="flex min-w-0 items-baseline gap-[.4em]" data-tauri-drag-region>
        <span class="truncate tracking-tight" data-tauri-drag-region>{boss.name}</span>
        <!-- Inter otherwise substitutes a multiplication sign for x after digits. -->
        <span
          class="shrink-0 text-[.9em] whitespace-nowrap text-meter-muted [font-variant-ligatures:no-contextual]"
          data-tauri-drag-region
        >
          {#if boss.isDead || bossHp <= 0}
            Dead
          {:else}
            {#if bossTotalBars > 1 && boss.maxHp > 0}{bossCurrentBars}x{/if}
            {hpPercent}
            {#if bossShield > 0}
              <span class="hidden text-sky-200 @min-[14em]:inline" data-tauri-drag-region>+{bossShieldHp.join("")}</span
              >
            {/if}
          {/if}
        </span>
      </div>
    </QuickTooltip>
  </div>
  <div class="pointer-events-none absolute inset-x-0 bottom-0 h-0.5 bg-white/10">
    <div
      class="h-full transition-[width] duration-200 ease-linear {bossShield ? 'bg-sky-200' : 'bg-[#cb8174]'}"
      style:width="{boss.maxHp > 0 ? Math.min(100, bossCurrentPercentage) : 0}%"
    ></div>
    {#if settings.app.meter.splitBossHpBar}
      <div class="absolute inset-0 grid grid-cols-4 divide-x divide-black/70">
        <div></div>
        <div></div>
        <div></div>
        <div></div>
      </div>
    {/if}
  </div>
{:else}
  <div class="relative isolate h-7 border-y border-black bg-neutral-900/70 select-none">
    <!-- hp bar background -->
    {#if bossHp}
      {#if bossShield}
        <div class="absolute -z-10 h-full w-full bg-neutral-400/95"></div>
      {:else}
        <!-- current bar color -->
        <div
          class="absolute -z-10 h-full"
          style="background-color: rgb(from {bossBarColor[0]} r g b / {0.8}); width: {tweenBossHpBar.current}%;"
        ></div>
        {#if bossTotalBars > 1 && bossCurrentBars > 1}
          <!-- next bar color (i.e. background bar) -->
          <div
            class="absolute -z-20 h-full w-full"
            style="background-color: rgb(from {bossBarColor[1]} r g b / {0.8});"
          ></div>
        {/if}
        {#if settings.app.meter.splitBossHpBar}
          <div class="absolute flex h-full w-full justify-evenly divide-x divide-neutral-900/50">
            <div class="grow"></div>
            <div class="grow"></div>
            <div class="grow"></div>
            <div class="grow"></div>
          </div>
        {/if}
      {/if}
    {/if}

    <!-- boss info -->
    <div class="relative h-full px-2 tracking-tighter">
      <div class="flex h-full items-center justify-center gap-1 px-10">
        <div class="truncate">
          {boss.name}
        </div>
        <!-- name 0k/0k(+0k) (0x)-->
        <div class="flex items-baseline">
          {bossCurrentHp[0]}<span class="text-xs">{bossCurrentHp[1]}</span>/{bossMaxHp[0]}<span class="text-xs"
            >{bossMaxHp[1]}</span
          >
          {#if bossShield > 0}
            <span class="ml-0.5">(+{bossShieldHp[0]}<span class="text-xs">{bossShieldHp[1]}</span>)</span>
          {/if}
          <span class="ml-1">({bossCurrentPercentage.toFixed(1)}<span class="text-xs">%</span>)</span>
        </div>
      </div>
    </div>
    {#if boss.isDead || bossHp <= 0}
      <div class="absolute inset-y-0 right-0 pr-2 tracking-tight">
        <div class="flex h-full items-center justify-center">Dead</div>
      </div>
    {:else if bossCurrentBars > 1}
      <div class="absolute inset-y-0 right-0 pr-2 tracking-tight">
        <div class="flex h-full items-center justify-center">
          {bossCurrentBars}x
        </div>
      </div>
    {/if}
  </div>
{/if}
