<script lang="ts" module>
  export type ToastData = {
    title: string;
    description: string;
    color: string;
  };

  const {
    elements,
    helpers,
    states: { toasts },
    actions: { portal }
  } = createToaster<ToastData>();

  export const addToast = helpers.addToast;
  export const removeToast = helpers.removeToast;
</script>

<script lang="ts">
  import { page } from "$app/state";
  import { createToaster } from "@melt-ui/svelte";
  import { flip } from "svelte/animate";

  import { settings } from "#lib/stores.svelte.ts";

  import Toast from "./Toast.svelte";

  const live = $derived(page.route.id === "/(live)/live");
</script>

<div
  class="fixed top-auto z-50 m-4 flex flex-col {settings.app.general.accentColor} {live
    ? 'inset-x-0 bottom-3 items-center gap-1'
    : 'right-0 bottom-0 items-end gap-2'} 
  "
  {@attach (node) => portal(node).destroy}
>
  {#each $toasts as toast (toast.id)}
    <div animate:flip={{ duration: 500 }}>
      <Toast {elements} {toast} />
    </div>
  {/each}
</div>
