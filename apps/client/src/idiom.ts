/**
 * The idiom the page is drawn in (decision 0132): touch on iOS and iPadOS, with iOS's text
 * sizes, which follow the person's Dynamic Type setting, its layout margins and 44 pt controls;
 * the pointer's on the Mac. Every page sets it, the main one, the detail column's and a sheet's.
 */

import type { Platform } from "@scribant/bridge";

/** What the page has to go on before the core answers: whether the screen takes touches. */
export interface Before {
  readonly maxTouchPoints: number;
}

/** The idiom for what the core says the page runs on. */
export function idiomFor(platform: Platform): "touch" | "pointer" {
  return platform === "ios" ? "touch" : "pointer";
}

/**
 * The idiom to draw the first paint in. A Mac's web view takes no touches; an iPhone's and an
 * iPad's do, though an iPad's says it is a Mac. The core's answer follows, and settles it.
 */
export function firstIdiom(before: Before): "touch" | "pointer" {
  return before.maxTouchPoints > 0 ? "touch" : "pointer";
}

/** Puts `idiom` on `element`, the document's root: the attribute the token stylesheet answers. */
export function applyIdiom(element: { readonly dataset: Record<string, string | undefined> }, idiom: "touch" | "pointer"): void {
  if (idiom === "touch") {
    element.dataset["idiom"] = "touch";
  } else {
    delete element.dataset["idiom"];
  }
}

/** Sets the idiom before the first paint, then as the core says once it answers. */
export function startIdiom(platform: () => Promise<Platform>): void {
  const root = document.documentElement;
  applyIdiom(root, firstIdiom(navigator));
  platform()
    .then((answer) => applyIdiom(root, idiomFor(answer)))
    .catch((error: unknown) => {
      // The core always answers; if it could not, the first guess stands.
      console.error("asking what the page runs on, for its idiom", error);
    });
}
