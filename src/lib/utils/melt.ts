import type { Action } from "svelte/action";
import { fromAction } from "svelte/attachments";

// Melt actions type their parameter as undefined, while fromAction defaults to void.
export function melt(action: Action<HTMLElement, undefined>) {
  return fromAction(action, () => undefined);
}
