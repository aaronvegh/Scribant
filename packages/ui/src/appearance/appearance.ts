/**
 * How the app looks (spec 9.7, decisions 0046 and 0105): what a person chose, and the theme,
 * mode, accent and density that choice means now, given the system's light or dark setting.
 *
 * The choice has the same shape as the client core's `AppearanceView`, which keeps it on the
 * device; this library does not depend on the bridge, so it states the shape itself.
 */

import { ACCENTS, type AccentId, type Scheme, type Theme, type ThemeFamily } from "@scribant/tokens";

export type { Scheme } from "@scribant/tokens";

export type Density = "comfortable" | "compact";

/** Light, dark, or whichever the system is showing. */
export type ThemeMode = "auto" | Scheme;

export const MODES: readonly ThemeMode[] = ["auto", "light", "dark"];

/** What a person chose. */
export interface AppearanceChoice {
  /** The theme's id. */
  readonly theme: string;
  /** Its light mode, its dark mode, or the one that follows the system. */
  readonly mode: ThemeMode;
  readonly density: Density;
  /** An accent in place of the theme's own; none for the theme's own. */
  readonly accent: string | null;
}

/** What the window shows. */
export interface Resolved {
  /** The theme chosen. */
  readonly family: ThemeFamily;
  /** The mode of it on screen: what `data-theme` names. */
  readonly theme: Theme;
  /** The accent in place of the theme's own, or none. */
  readonly accent: AccentId | null;
  readonly density: Density;
}

export function isAccent(id: string | null): id is AccentId {
  return id !== null && (ACCENTS as readonly string[]).includes(id);
}

/** The scheme `mode` means while the system is `system`. */
export function schemeFor(mode: ThemeMode, system: Scheme): Scheme {
  return mode === "auto" ? system : mode;
}

/**
 * The theme, mode, accent and density that `choice` means while the system is `system`. A theme
 * this build does not know, such as a team theme since removed, is `fallback`.
 */
export function resolveAppearance(
  choice: AppearanceChoice,
  families: readonly ThemeFamily[],
  system: Scheme,
  fallback: ThemeFamily,
): Resolved {
  const family = families.find((f) => f.id === choice.theme) ?? fallback;
  return { family, theme: family[schemeFor(choice.mode, system)], accent: accentFor(choice, family), density: choice.density };
}

/** The accent `choice` puts on `family`: none for one it does not know, or for the theme's own. */
export function accentFor(choice: AppearanceChoice, family: ThemeFamily): AccentId | null {
  return isAccent(choice.accent) && choice.accent !== family.accent ? choice.accent : null;
}

/** Choosing an accent for the theme shown: its own means none in its place. */
export function chooseAccent(choice: AppearanceChoice, accent: AccentId, shown: ThemeFamily): AppearanceChoice {
  return { ...choice, accent: accent === shown.accent ? null : accent };
}

/**
 * Puts what `resolved` means on `element`, usually the document's root: the attributes the
 * token stylesheet answers (decision 0046).
 */
export function applyAppearance(element: HTMLElement, resolved: Resolved): void {
  element.dataset["theme"] = resolved.theme.id;
  if (resolved.accent === null) {
    delete element.dataset["accent"];
  } else {
    element.dataset["accent"] = resolved.accent;
  }
  if (resolved.density === "compact") {
    element.dataset["density"] = "compact";
  } else {
    delete element.dataset["density"];
  }
}
