/**
 * The theme rules of spec 9.7 that a machine can check: WCAG AA contrast for every text and
 * background token pair, "outside" in an amber family, and fonts that always have something to
 * show. The build runs this over every mode of every built-in theme and fails on any miss; a
 * team's own theme (spec 9.7) is checked the same way before it is accepted.
 */

import { composite, contrast, hueAndSaturation, parseColor } from "./color.ts";
import { chrome, GLYPH_COLORS, glyphToken, type SharedTokens, type Theme, type ThemeTokens } from "./index.ts";

/** A colour token's name. */
export type ColorToken = {
  [K in keyof ThemeTokens]: K extends
    | "shadow"
    | "headingFont"
    | "headingWeight"
    | "bodyFont"
    | "titleSize"
    | "letterSpacing"
    | "radius"
    | "radiusSmall"
    | "gap"
    ? never
    : K;
}[keyof ThemeTokens];

/** WCAG AA: 4.5:1 for body text, 3:1 for large text and for controls (WCAG 1.4.3, 1.4.11). */
export const TEXT = 4.5;
export const NON_TEXT = 3;

/** A foreground drawn on a background, and the contrast it needs. */
export interface Pair {
  readonly foreground: ColorToken;
  readonly background: ColorToken;
  readonly minimum: number;
  /** Where the pair appears, for the failure message. */
  readonly use: string;
}

const text = (foreground: ColorToken, background: ColorToken, use: string): Pair => ({
  foreground,
  background,
  minimum: TEXT,
  use,
});
const control = (foreground: ColorToken, background: ColorToken, use: string): Pair => ({
  foreground,
  background,
  minimum: NON_TEXT,
  use,
});

/** The surfaces that body text may sit on. */
const SURFACES: readonly ColorToken[] = ["workspace", "tile", "chip", "accentSoft", "highlight"];

/**
 * Every text and background token pair, and the controls that must stand out from what is
 * around them.
 *
 * - Each text token (ink, muted, faint) on each surface, since any of them can label anything.
 * - Accent as text (links, accent labels) on the surfaces inside a tile.
 * - Each fill with its own text: the bar, the selected control, accent, and the status fills
 *   (ink on info).
 * - Status text on a tile too, where it appears without its fill (a "High" in a list).
 * - Controls at 3:1: an accent button, checkbox or focus ring on a tile or the workspace; a
 *   control's outline on a tile or the workspace; the selected control and the focused tab's
 *   strip in the bar; the highlight's line on the highlight and on a tile; a progress bar's fill
 *   on its track.
 * - Danger text on the workspace too, where a field's error can sit.
 *
 * Border, separator and bar line are not checked: they divide areas that already differ in
 * colour or spacing, which WCAG 1.4.11 does not require to contrast. Nor is the scrim, which only
 * dims the app behind a dialog. A control whose outline is
 * its only boundary (a text field, a checkbox) uses controlBorder, checked at 3:1.
 */
export const PAIRS: readonly Pair[] = [
  ...(["ink", "muted", "faint"] as const).flatMap((foreground) =>
    SURFACES.map((background) => text(foreground, background, "text on a surface")),
  ),
  ...(["tile", "chip", "accentSoft"] as const).map((background) =>
    text("accent", background, "accent text"),
  ),
  text("barText", "bar", "app bar"),
  text("barMutedText", "bar", "app bar"),
  text("controlSelectedText", "controlSelected", "selected control"),
  text("accentText", "accent", "accent button"),
  text("ink", "info", "info status"),
  text("outsideText", "outside", "outside marking"),
  text("successText", "success", "success status"),
  text("dangerText", "danger", "danger status"),
  text("outsideText", "tile", "outside marking"),
  text("successText", "tile", "success status"),
  text("dangerText", "tile", "danger status"),
  text("dangerText", "workspace", "field error"),
  control("accent", "tile", "accent control"),
  control("accent", "workspace", "focus ring"),
  control("controlSelected", "bar", "selected control"),
  control("barAccent", "bar", "focused tab"),
  control("controlBorder", "tile", "control outline"),
  control("controlBorder", "workspace", "control outline"),
  control("highlightLine", "highlight", "highlight"),
  control("highlightLine", "tile", "highlight"),
  control("accent", "chip", "progress"),
];

/** The hues of the amber family (spec 9.7: "outside" is always amber). */
export const AMBER_HUES = { from: 20, to: 50 } as const;
const AMBER_SATURATION = 0.3;

/** The families every platform can draw, one of which ends each font list. */
export const GENERIC_FAMILIES: readonly string[] = ["sans-serif", "serif", "monospace", "system-ui", "ui-monospace"];

/** One rule a theme misses. */
export interface Failure {
  readonly theme: string;
  readonly message: string;
}

/**
 * Every colour token, so each is read and none passes unparsed. Typed as a record of every
 * `ColorToken`, so a token added to the theme without being listed here does not compile.
 */
const COLOR_TOKENS = Object.keys({
  bar: true,
  barText: true,
  barMutedText: true,
  barLine: true,
  barAccent: true,
  controlSelected: true,
  controlSelectedText: true,
  controlBorder: true,
  workspace: true,
  tile: true,
  border: true,
  separator: true,
  chip: true,
  scrim: true,
  ink: true,
  muted: true,
  faint: true,
  accent: true,
  accentText: true,
  accentSoft: true,
  highlight: true,
  highlightLine: true,
  info: true,
  outside: true,
  outsideText: true,
  success: true,
  successText: true,
  danger: true,
  dangerText: true,
} satisfies Record<ColorToken, true>) as ColorToken[];

/** The contrast of one pair in `theme`, or `undefined` if either colour cannot be read. */
export function pairContrast(theme: Theme, pair: Pair): number | undefined {
  const background = parseColor(theme.tokens[pair.background]);
  const foreground = parseColor(theme.tokens[pair.foreground]);
  if (background === undefined || foreground === undefined) {
    return undefined;
  }
  // Backgrounds sit on an opaque surface; a translucent background is not a valid surface.
  if (background.a !== 1) {
    return undefined;
  }
  return contrast(composite(foreground, background), background);
}

/** Checks `theme` against every rule; an empty list means it passes. */
export function checkTheme(theme: Theme): Failure[] {
  const failures: Failure[] = [];
  const fail = (message: string): void => {
    failures.push({ theme: theme.name, message });
  };

  for (const token of COLOR_TOKENS) {
    if (parseColor(theme.tokens[token]) === undefined) {
      fail(`${token} is not a colour this check can read: ${theme.tokens[token]}`);
    }
  }

  for (const pair of PAIRS) {
    const ratio = pairContrast(theme, pair);
    if (ratio === undefined) {
      fail(`${pair.foreground} on ${pair.background} cannot be measured`);
    } else if (ratio < pair.minimum) {
      fail(
        `${pair.foreground} on ${pair.background} (${pair.use}) is ${ratio.toFixed(2)}:1, ` +
          `below ${pair.minimum}:1`,
      );
    }
  }

  for (const token of ["outside", "outsideText"] as const) {
    const color = parseColor(theme.tokens[token]);
    if (color !== undefined) {
      const { hue, saturation } = hueAndSaturation(color);
      if (hue < AMBER_HUES.from || hue > AMBER_HUES.to || saturation < AMBER_SATURATION) {
        fail(`${token} is not amber (hue ${hue.toFixed(0)}°, saturation ${saturation.toFixed(2)})`);
      }
    }
  }

  // A theme chooses its fonts (decision 0105). A font may be missing: one of the system's on
  // another platform, say. So each list ends in a generic family, and text always shows.
  for (const token of ["headingFont", "bodyFont"] as const) {
    const last = theme.tokens[token].split(",").at(-1)?.trim() ?? "";
    if (!GENERIC_FAMILIES.includes(last)) {
      fail(`${token} must end in a generic family (${GENERIC_FAMILIES.join(", ")}), not ${last === "" ? "nothing" : last}`);
    }
  }

  return failures;
}

/** Checks the shared tokens: glyph text on every glyph colour at 4.5:1, since avatars put initials there. */
export function checkShared(shared: SharedTokens): Failure[] {
  const failures: Failure[] = [];
  const text = parseColor(shared.glyphText);
  for (const color of GLYPH_COLORS) {
    const token = glyphToken(color);
    const fill = parseColor(shared[token]);
    if (text === undefined || fill === undefined || fill.a !== 1) {
      failures.push({ theme: "Shared tokens", message: `glyphText on ${token} cannot be measured` });
      continue;
    }
    const ratio = contrast(composite(text, fill), fill);
    if (ratio < TEXT) {
      failures.push({
        theme: "Shared tokens",
        message: `glyphText on ${token} is ${ratio.toFixed(2)}:1, below ${TEXT}:1`,
      });
    }
  }
  return failures;
}

/**
 * The colours of the system's bars (decision 0132), as a story's stand-in draws them: a bar's
 * title on its glass, and a tab not in front on it, each at 4.5:1 or more with the glass over
 * the scheme's own backdrop, white or black.
 */
export function checkChrome(): Failure[] {
  const failures: Failure[] = [];
  for (const scheme of ["light", "dark"] as const) {
    const tokens = chrome[scheme];
    const backdrop = parseColor(scheme === "light" ? "#FFFFFF" : "#000000");
    const glass = parseColor(tokens.chromeGlass);
    if (backdrop === undefined || glass === undefined) {
      failures.push({ theme: `The system's bars, ${scheme}`, message: "chromeGlass cannot be measured" });
      continue;
    }
    const surface = composite(glass, backdrop);
    for (const token of ["chromeLabel", "chromeMuted"] as const) {
      const color = parseColor(tokens[token]);
      const ratio = color === undefined ? undefined : contrast(composite(color, surface), surface);
      if (ratio === undefined || ratio < TEXT) {
        failures.push({ theme: `The system's bars, ${scheme}`, message: `${token} on chromeGlass is ${ratio?.toFixed(2) ?? "unmeasurable"}, below ${TEXT}:1` });
      }
    }
    const badge = parseColor(tokens.chromeBadge);
    const figures = parseColor(tokens.chromeBadgeText);
    const ratio = badge === undefined || figures === undefined ? undefined : contrast(composite(figures, badge), badge);
    if (ratio === undefined || ratio < TEXT) {
      failures.push({ theme: `The system's bars, ${scheme}`, message: `chromeBadgeText on chromeBadge is ${ratio?.toFixed(2) ?? "unmeasurable"}, below ${TEXT}:1` });
    }
  }
  return failures;
}
