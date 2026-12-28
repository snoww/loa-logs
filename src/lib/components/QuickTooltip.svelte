<script lang="ts">
  import { createTooltip } from "@melt-ui/svelte";
  import { getContext, type Snippet } from "svelte";
  import { fade } from "svelte/transition";

  import { melt } from "#lib/utils/melt.ts";

  const isCompact = getContext<() => boolean>("compact-live-meter");
  const {
    tooltip,
    tooltipProps,
    placement,
    delay = 0,
    children,
    ...rest
  }: {
    delay?: number;
    placement?: "top" | "bottom" | "left" | "right";
    children: Snippet;
    tooltip: string | Snippet | Snippet<[any]> | null;
    tooltipProps?: any;
    class?: string;
  } = $props();

  const {
    elements: { trigger, content, arrow },
    options: { disableHoverableContent, forceVisible },
    states: { open }
  } = createTooltip({
    group: true,
    openDelay: delay,
    closeDelay: 0,
    positioning: {
      placement,
      get flip() {
        return isCompact?.() ? { fallbackAxisSideDirection: "end" as const } : true;
      },
      get overlap() {
        return isCompact?.() ?? false;
      },
      get gutter() {
        return isCompact?.() && placement === "right" ? 0 : 5;
      }
    }
  });

  // Attach before Melt's action so teardown releases its Escape listener before it unsubscribes.
  function tooltipVisibility() {
    forceVisible.set(true);
    window.addEventListener("pointerout", handlePointerOut);
    return () => {
      window.removeEventListener("pointerout", handlePointerOut);
      open.set(false);
      forceVisible.set(false);
    };
  }

  // Let the cursor cross a compact tooltip to the next stat, unless the tip needs scrolling.
  function meterInteraction(node: HTMLElement) {
    if (!isCompact?.()) return;
    const observer = new ResizeObserver(() => {
      const scrollable = node.scrollHeight > node.clientHeight || node.scrollWidth > node.clientWidth;
      disableHoverableContent.set(!scrollable);
    });
    observer.observe(node);
    return () => {
      observer.disconnect();
      disableHoverableContent.set(false);
    };
  }

  // custom event handler to close the tooltip when the cursor leaves the meter window
  const handlePointerOut = (event: PointerEvent) => {
    if (!event.relatedTarget) open.set(false);
  };
</script>

{#if tooltip}
  <div {...$trigger} {@attach melt(trigger)} class={rest.class || ""}>
    {@render children()}
  </div>
{:else}
  {@render children()}
{/if}

{#if $open}
  {const compact = $derived(isCompact?.())}
  <div
    {@attach tooltipVisibility}
    {...$content}
    {@attach melt(content)}
    transition:fade={{ duration: 100 }}
    class={[
      "border p-0",
      compact
        ? "z-70 max-w-[min(24rem,100vw_-_16px)] rounded-[2px] border-meter-tooltip-border bg-meter-tooltip tabular-nums shadow-[0_3px_12px_#0008]"
        : "z-50 rounded-md border-neutral-700 bg-neutral-800 shadow-xl",
      { "compact-meter-tooltip": compact, "pointer-events-none": $disableHoverableContent }
    ]}
  >
    <div
      {...$arrow}
      {@attach melt(arrow)}
      class="border-t border-l {compact ? 'rounded-[1px] border-inherit' : 'rounded-tl border-neutral-700'}"
    ></div>
    <div
      {@attach meterInteraction}
      class="body {compact
        ? 'max-h-[calc(100vh-20px)] overflow-auto px-[8px] py-[5px] text-[clamp(11px,.75rem,14px)] leading-[1.4] text-meter-text'
        : 'px-2 py-1 text-sm text-neutral-100'}"
    >
      {#if typeof tooltip === "string"}
        {tooltip}
      {:else if tooltip && tooltipProps}
        <!-- workaround for passing tooltips snippets that expect props -->
        {@render tooltip(tooltipProps)}
      {:else if tooltip}
        <!-- regular tooltip without any props -->
        {@render tooltip(undefined)}
      {/if}
    </div>
  </div>
{/if}

<style>
  .compact-meter-tooltip .body > :global(.text-sm),
  .compact-meter-tooltip .body > :global(.text-xs) {
    font-size: inherit;
    line-height: inherit;
  }
</style>
