/**
 * The idiom the page is drawn in (decision 0132): `touch` on iOS and iPadOS, where the root
 * carries `data-idiom="touch"`, and `pointer` on the Mac. Most of what differs is the stylesheet's
 * to answer; a component asks this only where touch wants other parts, not other sizes, such as
 * a round send button in place of one with words.
 */

import { useSyncExternalStore } from "react";

export type Idiom = "touch" | "pointer";

function current(): Idiom {
  return typeof document !== "undefined" && document.documentElement.dataset["idiom"] === "touch" ? "touch" : "pointer";
}

function subscribe(changed: () => void): () => void {
  const observer = new MutationObserver(changed);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-idiom"] });
  return () => observer.disconnect();
}

/** The idiom now, and again whenever the root's changes. */
export function useIdiom(): Idiom {
  return useSyncExternalStore(subscribe, current, () => "pointer");
}
