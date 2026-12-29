/**
 * How the app looks on this device (spec 9.7, decision 0046). The client core keeps the choice;
 * the web view keeps a copy of the last one it applied, so that the first paint of the next
 * launch is already in the right theme rather than flashing the default before the core
 * answers.
 */

import type { AppearanceView } from "@scribant/bridge";
import { applyAppearance, resolveAppearance, type AppearanceChoice, type Resolved, type Scheme } from "@scribant/ui/appearance";
import { builtInFamilies, defaultFamily } from "@scribant/tokens";

/** Where the copy is kept. */
const CACHE_KEY = "coldline.appearance";

/** The core's defaults (`AppearanceView::default`): Fjord, following the system's light or dark. */
export const DEFAULT_APPEARANCE: AppearanceView = { theme: "fjord", mode: "auto", density: "comfortable", accent: null };

/** Reads a cached copy, or none if it is missing or not of the right shape. */
export function parseCached(text: string | null): AppearanceView | null {
  if (text === null) {
    return null;
  }
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) {
    return null;
  }
  const v = value as Record<string, unknown>;
  const ok =
    typeof v["theme"] === "string" &&
    (v["mode"] === "auto" || v["mode"] === "light" || v["mode"] === "dark") &&
    (v["density"] === "comfortable" || v["density"] === "compact") &&
    (v["accent"] === null || typeof v["accent"] === "string");
  if (!ok) {
    return null;
  }
  return {
    theme: v["theme"] as string,
    mode: v["mode"] as AppearanceView["mode"],
    density: v["density"] as AppearanceView["density"],
    accent: v["accent"] as string | null,
  };
}

export function cached(): AppearanceView {
  try {
    return parseCached(window.localStorage.getItem(CACHE_KEY)) ?? DEFAULT_APPEARANCE;
  } catch {
    return DEFAULT_APPEARANCE;
  }
}

export function cache(choice: AppearanceView): void {
  try {
    window.localStorage.setItem(CACHE_KEY, JSON.stringify(choice));
  } catch {
    // Not kept: the next launch paints its first frame in the defaults, then the choice.
  }
}

/** The system's light or dark setting. */
export const darkScheme = (): MediaQueryList => window.matchMedia("(prefers-color-scheme: dark)");

export function systemScheme(): Scheme {
  return darkScheme().matches ? "dark" : "light";
}

/** What `choice` shows while the system is `system`: the theme's mode, and its accent. */
export function shown(choice: AppearanceChoice, system: Scheme): Resolved {
  return resolveAppearance(choice, builtInFamilies, system, defaultFamily);
}

/** Puts `choice` on the document, as the system is now. */
export function apply(choice: AppearanceChoice, system: Scheme): void {
  applyAppearance(document.documentElement, shown(choice, system));
}
