/**
 * The design token set (spec 9.7) and the five built-in themes, each in a light and a dark mode
 * (decision 0105).
 *
 * Fjord, Paper and Plasma started from the Phase 0 mockups (docs/design/mockups). Every mode of
 * every theme passes the contrast check ([`checkTheme`], run by the build and the tests) for
 * every text and background pair. Values change here, never in components: a component reads a
 * token through [`cssVar`].
 */

import { cssProperty, type CssVars, type Token } from "./css.ts";

export {
  checkChrome,
  checkShared,
  checkTheme,
  PAIRS,
  TEXT,
  NON_TEXT,
  type Failure,
  type Pair,
  type ColorToken,
} from "./check.ts";
export { contrast, parseColor, type Rgba } from "./color.ts";
export { cssProperty, stylesheet, type CssVars, type Token } from "./css.ts";

export interface ThemeTokens {
  // App bar
  readonly bar: string;
  readonly barText: string;
  readonly barMutedText: string;
  readonly barLine: string;
  /** The strip along the top of the focused tab, at 3:1 or more against the bar. */
  readonly barAccent: string;
  readonly controlSelected: string;
  readonly controlSelectedText: string;
  /** The outline of a control whose outline is its only boundary: a text field, a checkbox, a radio. At 3:1 or more on a tile and the workspace. */
  readonly controlBorder: string;
  // Surfaces
  readonly workspace: string;
  readonly tile: string;
  readonly border: string;
  readonly separator: string;
  readonly chip: string;
  readonly shadow: string;
  /** Dims the app behind a dialog or sheet. Decorative, so not contrast-checked. */
  readonly scrim: string;
  // Text
  readonly ink: string;
  readonly muted: string;
  readonly faint: string;
  // Accent
  readonly accent: string;
  readonly accentText: string;
  readonly accentSoft: string;
  readonly highlight: string;
  readonly highlightLine: string;
  // Status
  /** Work in hand, such as an "In progress" badge, with ink text. Set apart from the danger and
   * outside fills in every theme. */
  readonly info: string;
  readonly outside: string;
  readonly outsideText: string;
  readonly success: string;
  readonly successText: string;
  readonly danger: string;
  readonly dangerText: string;
  // Type
  readonly headingFont: string;
  readonly headingWeight: string;
  readonly bodyFont: string;
  readonly titleSize: string;
  readonly letterSpacing: string;
  // Shape
  readonly radius: string;
  readonly radiusSmall: string;
  readonly gap: string;
}

/**
 * Tokens with the same value in every theme. A theme chooses its fonts (decision 0105), but the
 * sizes of reading text and its strong weight stay the person's own whatever the theme.
 */
export interface SharedTokens {
  /** Reading text. */
  readonly bodySize: string;
  /** Controls, labels and secondary text. */
  readonly smallSize: string;
  /** Emphasis in body text, and labels on controls. */
  readonly strongWeight: string;
  /** The width of a focus or selection ring, and the room kept around anything that carries one. */
  readonly ring: string;
  /** Code, in text and in code blocks: JetBrains Mono, as Plasma's headings, in every theme. */
  readonly monoFont: string;
  /**
   * The room between the edge of a screen or column and what is in it. With a pointer it is the
   * theme's gap; under touch it is iOS's layout margin, so that what the page draws lines up
   * with the titles and buttons of the system's bars over it (decision 0132).
   */
  readonly margin: string;
  /** The system's own font, which iOS draws its bars in: SF Pro on Apple platforms, Inter elsewhere. */
  readonly systemFont: string;
  // Glyph colours: the fills behind app glyphs and avatars, the same in every theme so that an
  // app stays recognisable when the theme changes (spec 9.7). An app, built-in or the team's
  // own, picks one; each carries glyph text at 4.5:1 or more.
  readonly glyphSlate: string;
  readonly glyphTeal: string;
  readonly glyphBlue: string;
  readonly glyphViolet: string;
  readonly glyphOrange: string;
  readonly glyphPink: string;
  readonly glyphGreen: string;
  readonly glyphAmber: string;
  /** The glyph or initials drawn on a glyph colour. */
  readonly glyphText: string;
  // A near-black, the same in every theme, where a camera or a scanner needs dark on light: a QR
  // code's modules and the scanner's surround. It was the old icon's dark edge (decision 0090).
  readonly markEdge: string;
  // The brand (decisions 0161 and 0165): an earlier brand's colours and the wordmark's
  // typeface, the same in every theme. The icon, the wordmark, the mark and the website are drawn
  // in them; the app's themes keep their own.
  readonly brandRed: string;
  readonly brandRedDeep: string;
  readonly brandIndigo: string;
  readonly brandGreen: string;
  readonly brandGold: string;
  readonly brandCream: string;
  readonly brandInk: string;
  readonly brandHeadingFont: string;
  readonly brandHeadingWeight: string;
  readonly brandBodyFont: string;
}

export const shared: SharedTokens = {
  bodySize: "15px",
  smallSize: "13px",
  strongWeight: "600",
  ring: "2px",
  monoFont: "'JetBrains Mono', ui-monospace, monospace",
  margin: "var(--cl-gap)",
  systemFont: "-apple-system, 'SF Pro Text', Inter, system-ui, sans-serif",
  glyphSlate: "#3F4A56",
  glyphTeal: "#0F7F74",
  glyphBlue: "#2F67D8",
  glyphViolet: "#6B4FD8",
  glyphOrange: "#C2491B",
  glyphPink: "#C42466",
  glyphGreen: "#1E7A3C",
  glyphAmber: "#8A5A00",
  glyphText: "#FFFFFF",
  markEdge: "#140A0A",
  brandRed: "#B3202A",
  brandRedDeep: "#8A141D",
  brandIndigo: "#1E4E9C",
  brandGreen: "#1F7A4D",
  brandGold: "#F2B330",
  brandCream: "#F7EEDC",
  brandInk: "#1B1414",
  brandHeadingFont: "'Space Grotesk', Inter, system-ui, sans-serif",
  brandHeadingWeight: "700",
  brandBodyFont: "Inter, system-ui, sans-serif",
};

/**
 * The touch idiom (decision 0132): what an iPhone or an iPad sets in place of the pointer's
 * sizes, under `data-idiom="touch"`. Reading text follows iOS's text styles: body is 17 points
 * and the person's Dynamic Type setting scales it, so every size is a multiple of the root's
 * font size, which the app on iOS takes from the system (`font: -apple-system-body`) and which is
 * otherwise the default 17 px. Controls and the smaller sizes already scale from these two.
 */
export interface TouchTokens {
  /** iOS's Body: messages, mail, documents, the names in a list. */
  readonly bodySize: string;
  /** iOS's Subheadline: secondary text, labels and controls. */
  readonly smallSize: string;
  /** iOS's layout margin in a compact width. */
  readonly margin: string;
}

/** The root's font size under touch where the system does not give the person's own: iOS's Body at its default size. */
export const TOUCH_ROOT_SIZE = "17px";

export const touch: TouchTokens = {
  bodySize: "1rem",
  smallSize: "calc(1rem * 15 / 17)",
  margin: "16px",
};

/** The width from which a touch screen or column is regular, not compact, as iOS's size classes put it. */
export const TOUCH_WIDE = "700px";

/** What changes under touch in a regular width: iOS's layout margin there. */
export const touchWide: Pick<TouchTokens, "margin"> = { margin: "20px" };

/**
 * The colours iOS draws its own bars in, for each scheme (decision 0132). On iOS the system
 * draws the tab bar and the navigation bars, in Liquid Glass, tinted with the accent; the page
 * never does. A story stands in for them in these colours, so that a mockup shows the page under
 * bars that look like the system's. They are not the theme's, and no component of the app reads them.
 */
export interface ChromeTokens {
  /** A bar's glass, over what scrolls under it. */
  readonly chromeGlass: string;
  /** The edge of the glass. */
  readonly chromeLine: string;
  /** A bar's title and its items' symbols. */
  readonly chromeLabel: string;
  /** A tab that is not in front. */
  readonly chromeMuted: string;
  /** The lens behind the tab in front. */
  readonly chromeSelected: string;
  /** The screen behind the glass where nothing of the page is, and the home indicator. */
  readonly chromeIndicator: string;
  /** A tab's count of what is unread, and its figures. */
  readonly chromeBadge: string;
  readonly chromeBadgeText: string;
  /** The screen behind the list while it is out over what is chosen, as the shell dims it
      (decision 0131). Decorative, so not contrast-checked. */
  readonly chromeDim: string;
}

export const chrome: { readonly [S in Scheme]: ChromeTokens } = {
  light: {
    chromeGlass: "rgba(250,250,252,0.86)",
    chromeLine: "rgba(0,0,0,0.10)",
    chromeLabel: "#000000",
    chromeMuted: "#3C3C43",
    chromeSelected: "rgba(120,120,128,0.16)",
    chromeIndicator: "#000000",
    chromeBadge: "#D70015",
    chromeBadgeText: "#FFFFFF",
    chromeDim: "rgba(0,0,0,0.2)",
  },
  dark: {
    chromeGlass: "rgba(40,40,44,0.86)",
    chromeLine: "rgba(255,255,255,0.14)",
    chromeLabel: "#FFFFFF",
    chromeMuted: "#EBEBF5",
    chromeSelected: "rgba(120,120,128,0.36)",
    chromeIndicator: "#FFFFFF",
    chromeBadge: "#D70015",
    chromeBadgeText: "#FFFFFF",
    chromeDim: "rgba(0,0,0,0.2)",
  },
};

/** The glyph colours an app or a person can be given. */
export const GLYPH_COLORS = [
  "slate",
  "teal",
  "blue",
  "violet",
  "orange",
  "pink",
  "green",
  "amber",
] as const;
export type GlyphColor = (typeof GLYPH_COLORS)[number];

/** The token holding a glyph colour: `teal` → `glyphTeal`. */
export function glyphToken(color: GlyphColor): keyof SharedTokens {
  return `glyph${color[0]?.toUpperCase() ?? ""}${color.slice(1)}` as keyof SharedTokens;
}

/** The accents a person can choose in place of their theme's own (spec 9.7, decision 0046). */
export const ACCENTS = [
  "terracotta",
  "teal",
  "blue",
  "violet",
  "lime",
] as const;
export type AccentId = (typeof ACCENTS)[number];

/** The tokens an accent sets: the accent and what is drawn with it or on it. */
export type AccentTokens = Pick<
  ThemeTokens,
  "accent" | "accentText" | "accentSoft" | "highlightLine" | "barAccent"
> &
  Partial<
    Pick<
      ThemeTokens,
      "highlight" | "info" | "controlSelected" | "controlSelectedText"
    >
  >;

export type Scheme = "light" | "dark";

/** One mode of a theme: what `data-theme` names, and what the contrast check checks. */
export interface Theme {
  /** Its stable identifier, used in `data-theme`: the theme's id and the scheme, `fjord-dark`. */
  readonly id: string;
  /** The id of the theme it is a mode of. */
  readonly family: string;
  /** Its name in messages and in Storybook: "Fjord, dark". */
  readonly name: string;
  readonly scheme: Scheme;
  readonly tokens: ThemeTokens;
  /** Its own accent, which its tokens already hold. */
  readonly accent: AccentId;
  /**
   * Every other accent, tuned for this mode so that each passes the same contrast check: lime
   * as text on Paper's cream is a darker olive, say. Its own accent is `null`.
   */
  readonly accents: { readonly [A in AccentId]: AccentTokens | null };
  /** The gap in the compact density, for more on screen (spec 9.2). */
  readonly compactGap: string;
}

/**
 * A theme as a person chooses it (decision 0105): a name, and a light and a dark mode that share
 * its fonts, its shape and its own accent.
 */
export interface ThemeFamily {
  /** Its stable identifier, kept in settings: lower-case and hyphens. */
  readonly id: string;
  /** Its name as people see it. */
  readonly name: string;
  /** Its own accent, in both modes. */
  readonly accent: AccentId;
  readonly light: Theme;
  readonly dark: Theme;
}

/** The tokens a theme sets once, for both of its modes: its fonts and its shape. */
export type LookTokens = Pick<
  ThemeTokens,
  | "headingFont"
  | "headingWeight"
  | "bodyFont"
  | "titleSize"
  | "letterSpacing"
  | "radius"
  | "radiusSmall"
  | "gap"
>;

/** The tokens each mode sets: its colours and its shadow. */
export type ModeTokens = Omit<ThemeTokens, keyof LookTokens>;

interface Mode {
  readonly tokens: ModeTokens;
  readonly accents: Theme["accents"];
}

/** A theme from its look and its two modes. */
export function themeFamily(definition: {
  readonly id: string;
  readonly name: string;
  readonly accent: AccentId;
  readonly compactGap: string;
  readonly look: LookTokens;
  readonly light: Mode;
  readonly dark: Mode;
}): ThemeFamily {
  const { id, name, accent, compactGap, look } = definition;
  const mode = (scheme: Scheme): Theme => ({
    id: `${id}-${scheme}`,
    family: id,
    name: `${name}, ${scheme}`,
    scheme,
    accent,
    accents: definition[scheme].accents,
    compactGap,
    tokens: { ...definition[scheme].tokens, ...look },
  });
  return { id, name, accent, light: mode("light"), dark: mode("dark") };
}

/** The theme with an accent in place of its own; the theme itself for its own accent. */
export function withAccent(theme: Theme, accent: AccentId): Theme {
  const tokens = theme.accents[accent];
  return tokens === null
    ? theme
    : {
        ...theme,
        name: `${theme.name} with ${accent}`,
        tokens: { ...theme.tokens, ...tokens },
      };
}

/** Every theme with every accent: what the build checks. */
export function everyVariant(themes: readonly Theme[]): Theme[] {
  return themes.flatMap((theme) =>
    ACCENTS.map((accent) => withAccent(theme, accent)),
  );
}

/** Both modes of every theme in `families`, light first. */
export function modesOf(families: readonly ThemeFamily[]): Theme[] {
  return families.flatMap((family) => [family.light, family.dark]);
}

/** Cool and crisp: a deep navy bar by day, and navy throughout by night. */
export const fjord: ThemeFamily = themeFamily({
  id: "fjord",
  name: "Fjord",
  accent: "teal",
  compactGap: "7px",
  look: {
    headingFont: "'Space Grotesk', Inter, system-ui, sans-serif",
    headingWeight: "600",
    bodyFont: "Inter, system-ui, sans-serif",
    titleSize: "30px",
    letterSpacing: "-0.02em",
    radius: "14px",
    radiusSmall: "8px",
    gap: "10px",
  },
  light: {
    accents: {
      teal: null,
      terracotta: {
        accent: "#A8412A",
        accentText: "#FFFFFF",
        accentSoft: "#F6E3DC",
        highlight: "#F6E3DC",
        highlightLine: "#A8412A",
        info: "#F6E3DC",
        barAccent: "#F08A6C",
      },
      blue: {
        accent: "#1D5BC8",
        accentText: "#FFFFFF",
        accentSoft: "#DFE9FA",
        highlight: "#DFE9FA",
        highlightLine: "#1D5BC8",
        info: "#DFE9FA",
        barAccent: "#6FA3FF",
      },
      violet: {
        accent: "#6A3FD0",
        accentText: "#FFFFFF",
        accentSoft: "#ECE5FB",
        highlight: "#ECE5FB",
        highlightLine: "#6A3FD0",
        info: "#ECE5FB",
        barAccent: "#B39BFF",
      },
      lime: {
        accent: "#4A6400",
        accentText: "#FFFFFF",
        accentSoft: "#E8F2CC",
        highlight: "#E8F2CC",
        highlightLine: "#4A6400",
        info: "#E8F2CC",
        barAccent: "#C6F432",
      },
    },
    tokens: {
      bar: "#0E2233",
      barText: "#FFFFFF",
      barMutedText: "#A9BDCB",
      barLine: "#24394A",
      barAccent: "#2EB8AA",
      controlSelected: "#FFFFFF",
      controlSelectedText: "#0E2233",
      controlBorder: "#687C8A",
      workspace: "#D7E3E8",
      tile: "#FFFFFF",
      border: "rgba(14,34,51,0.10)",
      separator: "#E2EAEE",
      chip: "#EDF3F5",
      shadow: "0 1px 2px rgba(14,34,51,0.06), 0 8px 24px rgba(14,34,51,0.06)",
      scrim: "rgba(14,34,51,0.36)",
      ink: "#0E2233",
      muted: "#455B6B",
      faint: "#506474",
      accent: "#007574",
      accentText: "#FFFFFF",
      accentSoft: "#DDF1F0",
      highlight: "#DDF1F0",
      highlightLine: "#007574",
      info: "#DDF1F0",
      outside: "#FFF1E0",
      outsideText: "#8A4300",
      success: "#E3F4EA",
      successText: "#17703A",
      danger: "#FDECEC",
      dangerText: "#B42318",
    },
  },
  dark: {
    accents: {
      teal: null,
      terracotta: {
        accent: "#FF9473",
        accentText: "#06131D",
        accentSoft: "#40261F",
        highlight: "#40261F",
        highlightLine: "#FF9473",
        info: "#40261F",
        barAccent: "#FF9473",
      },
      blue: {
        accent: "#82AEFF",
        accentText: "#06131D",
        accentSoft: "#1B3157",
        highlight: "#1B3157",
        highlightLine: "#82AEFF",
        info: "#1B3157",
        barAccent: "#82AEFF",
      },
      violet: {
        accent: "#BBA2FF",
        accentText: "#06131D",
        accentSoft: "#30295A",
        highlight: "#30295A",
        highlightLine: "#BBA2FF",
        info: "#30295A",
        barAccent: "#BBA2FF",
      },
      lime: {
        accent: "#C6F432",
        accentText: "#06131D",
        accentSoft: "#2A3A1C",
        highlight: "#2A3A1C",
        highlightLine: "#C6F432",
        info: "#2A3A1C",
        barAccent: "#C6F432",
      },
    },
    tokens: {
      bar: "#06131D",
      barText: "#F2F6F8",
      barMutedText: "#9DB1BF",
      barLine: "#1B2E3D",
      barAccent: "#2EB8AA",
      controlSelected: "#E8F0F4",
      controlSelectedText: "#0E2233",
      controlBorder: "#7F93A1",
      workspace: "#0C1B27",
      tile: "#142736",
      border: "rgba(215,227,232,0.09)",
      separator: "#213545",
      chip: "#1D3344",
      shadow: "0 1px 2px rgba(0,0,0,0.28), 0 8px 24px rgba(0,0,0,0.28)",
      scrim: "rgba(3,10,16,0.6)",
      ink: "#E8F0F4",
      muted: "#B3C4CF",
      faint: "#9DB1BF",
      accent: "#3CC8BA",
      accentText: "#06131D",
      accentSoft: "#123D40",
      highlight: "#123D40",
      highlightLine: "#3CC8BA",
      info: "#123D40",
      outside: "#3D2C12",
      outsideText: "#FFC56B",
      success: "#143524",
      successText: "#6EE08F",
      danger: "#431C1E",
      dangerText: "#FF9A91",
    },
  },
});

/** Warm and editorial: cream paper by day, and the same page under a lamp by night. */
export const paper: ThemeFamily = themeFamily({
  id: "paper",
  name: "Paper",
  accent: "terracotta",
  compactGap: "10px",
  look: {
    headingFont: "Newsreader, Georgia, serif",
    headingWeight: "600",
    bodyFont: "Newsreader, Georgia, serif",
    titleSize: "34px",
    letterSpacing: "-0.01em",
    radius: "6px",
    radiusSmall: "4px",
    gap: "14px",
  },
  light: {
    accents: {
      terracotta: null,
      teal: {
        accent: "#00696A",
        accentText: "#FFFFFF",
        accentSoft: "#D7ECE8",
        highlightLine: "#00696A",
        barAccent: "#00696A",
      },
      blue: {
        accent: "#1C54B8",
        accentText: "#FFFFFF",
        accentSoft: "#DCE5F4",
        highlightLine: "#1C54B8",
        barAccent: "#1C54B8",
      },
      violet: {
        accent: "#633AC0",
        accentText: "#FFFFFF",
        accentSoft: "#E6DEF5",
        highlightLine: "#633AC0",
        barAccent: "#633AC0",
      },
      lime: {
        accent: "#4A5E00",
        accentText: "#FFFFFF",
        accentSoft: "#E4EBC8",
        highlightLine: "#4A5E00",
        barAccent: "#4A5E00",
      },
    },
    tokens: {
      bar: "#F1E8D8",
      barText: "#2A2118",
      barMutedText: "#6E5F4C",
      barLine: "#E0D4BF",
      barAccent: "#A8412A",
      controlSelected: "#2A2118",
      controlSelectedText: "#F8F3EA",
      controlBorder: "#85735C",
      workspace: "#E9DFCC",
      tile: "#FBF8F2",
      border: "rgba(42,33,24,0.14)",
      separator: "#E7DDCB",
      chip: "#F1E9DB",
      shadow: "none",
      scrim: "rgba(42,33,24,0.32)",
      ink: "#2A2118",
      muted: "#5A4C3C",
      faint: "#6E5F4C",
      accent: "#A8412A",
      accentText: "#FFFFFF",
      accentSoft: "#F3DED5",
      highlight: "#F6E7B8",
      highlightLine: "#A8412A",
      info: "#DDE6EC",
      outside: "#F8E4C8",
      outsideText: "#7A3E00",
      success: "#E3EEDC",
      successText: "#3D6B22",
      danger: "#F7DDD6",
      dangerText: "#9B2C17",
    },
  },
  dark: {
    accents: {
      terracotta: null,
      teal: {
        accent: "#5CCFC2",
        accentText: "#1A1511",
        accentSoft: "#17393A",
        highlightLine: "#5CCFC2",
        barAccent: "#5CCFC2",
      },
      blue: {
        accent: "#8FB4F5",
        accentText: "#1A1511",
        accentSoft: "#222F4C",
        highlightLine: "#8FB4F5",
        barAccent: "#8FB4F5",
      },
      violet: {
        accent: "#BFA8F5",
        accentText: "#1A1511",
        accentSoft: "#332A4E",
        highlightLine: "#BFA8F5",
        barAccent: "#BFA8F5",
      },
      lime: {
        accent: "#BFD957",
        accentText: "#1A1511",
        accentSoft: "#2F3518",
        highlightLine: "#BFD957",
        barAccent: "#BFD957",
      },
    },
    tokens: {
      bar: "#221C16",
      barText: "#F4ECDD",
      barMutedText: "#B5A68F",
      barLine: "#352C22",
      barAccent: "#F0977A",
      controlSelected: "#F1E8D8",
      controlSelectedText: "#2A2118",
      controlBorder: "#9A8973",
      workspace: "#1A1511",
      tile: "#27201A",
      border: "rgba(241,232,216,0.10)",
      separator: "#372E24",
      chip: "#322A21",
      shadow: "none",
      scrim: "rgba(10,7,4,0.6)",
      ink: "#F1E8D8",
      muted: "#CBBDA8",
      faint: "#B5A68F",
      accent: "#F0977A",
      accentText: "#1A1511",
      accentSoft: "#48281E",
      highlight: "#453A16",
      highlightLine: "#F0977A",
      info: "#2A3640",
      outside: "#44300F",
      outsideText: "#F5BE6E",
      success: "#26351C",
      successText: "#A4D488",
      danger: "#4A2018",
      dangerText: "#F7A08C",
    },
  },
});

/**
 * Focused and electric: near-black with signal lime by night, which is how it began (as Night
 * shift), and by day white with the black bar and its lime kept.
 */
export const plasma: ThemeFamily = themeFamily({
  id: "plasma",
  name: "Plasma",
  accent: "lime",
  compactGap: "6px",
  look: {
    headingFont: "'JetBrains Mono', ui-monospace, monospace",
    headingWeight: "700",
    bodyFont: "Inter, system-ui, sans-serif",
    titleSize: "26px",
    letterSpacing: "-0.01em",
    radius: "10px",
    radiusSmall: "6px",
    gap: "8px",
  },
  light: {
    accents: {
      lime: null,
      terracotta: {
        accent: "#A8412A",
        accentText: "#FFFFFF",
        accentSoft: "#F6E3DC",
        highlight: "#F6E3DC",
        highlightLine: "#A8412A",
        info: "#F6E3DC",
        barAccent: "#FF9473",
        controlSelected: "#FF9473",
        controlSelectedText: "#0A0B0D",
      },
      teal: {
        accent: "#007574",
        accentText: "#FFFFFF",
        accentSoft: "#DDF1F0",
        highlight: "#DDF1F0",
        highlightLine: "#007574",
        info: "#DDF1F0",
        barAccent: "#3DD6C6",
        controlSelected: "#3DD6C6",
        controlSelectedText: "#0A0B0D",
      },
      blue: {
        accent: "#1D5BC8",
        accentText: "#FFFFFF",
        accentSoft: "#DFE9FA",
        highlight: "#DFE9FA",
        highlightLine: "#1D5BC8",
        info: "#DFE9FA",
        barAccent: "#82AEFF",
        controlSelected: "#82AEFF",
        controlSelectedText: "#0A0B0D",
      },
      violet: {
        accent: "#6A3FD0",
        accentText: "#FFFFFF",
        accentSoft: "#ECE5FB",
        highlight: "#ECE5FB",
        highlightLine: "#6A3FD0",
        info: "#ECE5FB",
        barAccent: "#BBA2FF",
        controlSelected: "#BBA2FF",
        controlSelectedText: "#0A0B0D",
      },
    },
    tokens: {
      bar: "#0A0B0D",
      barText: "#F2F3F5",
      barMutedText: "#9096A0",
      barLine: "#1E2126",
      barAccent: "#C6F432",
      controlSelected: "#C6F432",
      controlSelectedText: "#0A0B0D",
      controlBorder: "#6B717B",
      workspace: "#E6E8EB",
      tile: "#FFFFFF",
      border: "rgba(10,11,13,0.12)",
      separator: "#E3E5E8",
      chip: "#EEF0F2",
      shadow: "none",
      scrim: "rgba(10,11,13,0.4)",
      ink: "#0A0B0D",
      muted: "#454A52",
      faint: "#565C65",
      accent: "#466000",
      accentText: "#FFFFFF",
      accentSoft: "#E6F3BF",
      highlight: "#E6F3BF",
      highlightLine: "#466000",
      info: "#E6F3BF",
      outside: "#FFEFD9",
      outsideText: "#8A4300",
      success: "#DFF3E6",
      successText: "#17703A",
      danger: "#FCE8E8",
      dangerText: "#B42318",
    },
  },
  dark: {
    accents: {
      lime: null,
      terracotta: {
        accent: "#FF9473",
        accentText: "#0A0B0D",
        accentSoft: "#3A2019",
        highlight: "#3A2019",
        highlightLine: "#FF9473",
        info: "#3A2019",
        barAccent: "#FF9473",
        controlSelected: "#FF9473",
        controlSelectedText: "#0A0B0D",
      },
      teal: {
        accent: "#3DD6C6",
        accentText: "#0A0B0D",
        accentSoft: "#123230",
        highlight: "#123230",
        highlightLine: "#3DD6C6",
        info: "#123230",
        barAccent: "#3DD6C6",
        controlSelected: "#3DD6C6",
        controlSelectedText: "#0A0B0D",
      },
      blue: {
        accent: "#82AEFF",
        accentText: "#0A0B0D",
        accentSoft: "#17253F",
        highlight: "#17253F",
        highlightLine: "#82AEFF",
        info: "#17253F",
        barAccent: "#82AEFF",
        controlSelected: "#82AEFF",
        controlSelectedText: "#0A0B0D",
      },
      violet: {
        accent: "#BBA2FF",
        accentText: "#0A0B0D",
        accentSoft: "#2A2142",
        highlight: "#2A2142",
        highlightLine: "#BBA2FF",
        info: "#2A2142",
        barAccent: "#BBA2FF",
        controlSelected: "#BBA2FF",
        controlSelectedText: "#0A0B0D",
      },
    },
    tokens: {
      bar: "#0A0B0D",
      barText: "#F2F3F5",
      barMutedText: "#9096A0",
      barLine: "#1E2126",
      barAccent: "#C6F432",
      controlSelected: "#C6F432",
      controlSelectedText: "#0A0B0D",
      controlBorder: "#7A818C",
      workspace: "#121417",
      tile: "#1B1E22",
      border: "rgba(255,255,255,0.07)",
      separator: "#2A2E34",
      chip: "#24282D",
      shadow: "none",
      scrim: "rgba(0,0,0,0.6)",
      ink: "#ECEEF1",
      muted: "#AEB4BD",
      faint: "#989EA8",
      accent: "#C6F432",
      accentText: "#0A0B0D",
      accentSoft: "#2B3414",
      highlight: "#2B3414",
      highlightLine: "#C6F432",
      info: "#2B3414",
      outside: "#3A2A10",
      outsideText: "#FFC56B",
      success: "#16301E",
      successText: "#6EE08F",
      danger: "#3A1616",
      dangerText: "#FF8A80",
    },
  },
});

/**
 * The Mac as it is now: the system's own font throughout, its greys, and its accents, each
 * darkened or lightened as far as text needs.
 */
export const mac: ThemeFamily = themeFamily({
  id: "mac",
  name: "Mac",
  accent: "blue",
  compactGap: "7px",
  look: {
    headingFont: "-apple-system, system-ui, sans-serif",
    headingWeight: "700",
    bodyFont: "-apple-system, system-ui, sans-serif",
    titleSize: "28px",
    letterSpacing: "-0.01em",
    radius: "12px",
    radiusSmall: "7px",
    gap: "10px",
  },
  light: {
    accents: {
      blue: null,
      terracotta: {
        accent: "#B3440F",
        accentText: "#FFFFFF",
        accentSoft: "#FBE6DA",
        highlight: "#FBE6DA",
        highlightLine: "#B3440F",
        info: "#FBE6DA",
        barAccent: "#B3440F",
        controlSelected: "#B3440F",
        controlSelectedText: "#FFFFFF",
      },
      teal: {
        accent: "#00707D",
        accentText: "#FFFFFF",
        accentSoft: "#D9F0F2",
        highlight: "#D9F0F2",
        highlightLine: "#00707D",
        info: "#D9F0F2",
        barAccent: "#00707D",
        controlSelected: "#00707D",
        controlSelectedText: "#FFFFFF",
      },
      violet: {
        accent: "#8944AB",
        accentText: "#FFFFFF",
        accentSoft: "#F1E4F7",
        highlight: "#F1E4F7",
        highlightLine: "#8944AB",
        info: "#F1E4F7",
        barAccent: "#8944AB",
        controlSelected: "#8944AB",
        controlSelectedText: "#FFFFFF",
      },
      lime: {
        accent: "#3D6E00",
        accentText: "#FFFFFF",
        accentSoft: "#E3F2D0",
        highlight: "#E3F2D0",
        highlightLine: "#3D6E00",
        info: "#E3F2D0",
        barAccent: "#3D6E00",
        controlSelected: "#3D6E00",
        controlSelectedText: "#FFFFFF",
      },
    },
    tokens: {
      bar: "#E8E8ED",
      barText: "#1D1D1F",
      barMutedText: "#5E5E63",
      barLine: "#D2D2D7",
      barAccent: "#0066CC",
      controlSelected: "#0066CC",
      controlSelectedText: "#FFFFFF",
      controlBorder: "#77777C",
      workspace: "#F5F5F7",
      tile: "#FFFFFF",
      border: "rgba(0,0,0,0.10)",
      separator: "#E5E5EA",
      chip: "#F0F0F4",
      shadow: "0 0 0 0.5px rgba(0,0,0,0.06), 0 2px 10px rgba(0,0,0,0.07)",
      scrim: "rgba(0,0,0,0.3)",
      ink: "#1D1D1F",
      muted: "#48484A",
      faint: "#5E5E63",
      accent: "#0066CC",
      accentText: "#FFFFFF",
      accentSoft: "#DDEBFB",
      highlight: "#DDEBFB",
      highlightLine: "#0066CC",
      info: "#DDEBFB",
      outside: "#FFF0DB",
      outsideText: "#8A4300",
      success: "#E0F5E5",
      successText: "#176F37",
      danger: "#FFE8E6",
      dangerText: "#C0271B",
    },
  },
  dark: {
    accents: {
      blue: null,
      terracotta: {
        accent: "#FF9F6E",
        accentText: "#1C1C1E",
        accentSoft: "#48291A",
        highlight: "#48291A",
        highlightLine: "#FF9F6E",
        info: "#48291A",
        barAccent: "#FF9F6E",
        controlSelected: "#FF9F6E",
        controlSelectedText: "#1C1C1E",
      },
      teal: {
        accent: "#5AD2DE",
        accentText: "#1C1C1E",
        accentSoft: "#163C42",
        highlight: "#163C42",
        highlightLine: "#5AD2DE",
        info: "#163C42",
        barAccent: "#5AD2DE",
        controlSelected: "#5AD2DE",
        controlSelectedText: "#1C1C1E",
      },
      violet: {
        accent: "#D49CF2",
        accentText: "#1C1C1E",
        accentSoft: "#3D2A4B",
        highlight: "#3D2A4B",
        highlightLine: "#D49CF2",
        info: "#3D2A4B",
        barAccent: "#D49CF2",
        controlSelected: "#D49CF2",
        controlSelectedText: "#1C1C1E",
      },
      lime: {
        accent: "#A5DB5C",
        accentText: "#1C1C1E",
        accentSoft: "#2B3B1A",
        highlight: "#2B3B1A",
        highlightLine: "#A5DB5C",
        info: "#2B3B1A",
        barAccent: "#A5DB5C",
        controlSelected: "#A5DB5C",
        controlSelectedText: "#1C1C1E",
      },
    },
    tokens: {
      bar: "#28282A",
      barText: "#F5F5F7",
      barMutedText: "#A8A8AE",
      barLine: "#3A3A3C",
      barAccent: "#6CB2FF",
      controlSelected: "#6CB2FF",
      controlSelectedText: "#1C1C1E",
      controlBorder: "#8E8E93",
      workspace: "#1C1C1E",
      tile: "#2C2C2E",
      border: "rgba(255,255,255,0.10)",
      separator: "#3A3A3C",
      chip: "#38383A",
      shadow: "0 0 0 0.5px rgba(0,0,0,0.4), 0 2px 10px rgba(0,0,0,0.3)",
      scrim: "rgba(0,0,0,0.5)",
      ink: "#F5F5F7",
      muted: "#C3C3C9",
      faint: "#ADADB3",
      accent: "#6CB2FF",
      accentText: "#1C1C1E",
      accentSoft: "#1C3654",
      highlight: "#1C3654",
      highlightLine: "#6CB2FF",
      info: "#1C3654",
      outside: "#46310F",
      outsideText: "#FFC56B",
      success: "#1A3A24",
      successText: "#6EE08F",
      danger: "#4A1E1C",
      dangerText: "#FF9A91",
    },
  },
});

/**
 * The Mac as it was under System 7: white windows with black outlines and hard shadows on a grey
 * desktop, Chicago Kare for headings, Geneva where the system has it, and the lavender of a colour Mac. Its colours keep to the
 * 216-colour palette of the time where the contrast check lets them. The dark mode is ours: no
 * Mac of the time had one.
 */
export const classic: ThemeFamily = themeFamily({
  id: "classic",
  name: "Classic",
  accent: "violet",
  compactGap: "6px",
  look: {
    headingFont: "'Chicago Kare', system-ui, sans-serif",
    headingWeight: "400",
    bodyFont: "Geneva, Inter, system-ui, sans-serif",
    titleSize: "24px",
    letterSpacing: "0",
    radius: "0px",
    radiusSmall: "4px",
    gap: "8px",
  },
  light: {
    accents: {
      violet: null,
      terracotta: {
        accent: "#993300",
        accentText: "#FFFFFF",
        accentSoft: "#FFDDCC",
        highlight: "#FFDDCC",
        highlightLine: "#993300",
        info: "#FFDDCC",
        barAccent: "#993300",
      },
      teal: {
        accent: "#006666",
        accentText: "#FFFFFF",
        accentSoft: "#CCFFFF",
        highlight: "#CCFFFF",
        highlightLine: "#006666",
        info: "#CCFFFF",
        barAccent: "#006666",
      },
      blue: {
        accent: "#0033CC",
        accentText: "#FFFFFF",
        accentSoft: "#CCDDFF",
        highlight: "#CCDDFF",
        highlightLine: "#0033CC",
        info: "#CCDDFF",
        barAccent: "#0033CC",
      },
      lime: {
        accent: "#336600",
        accentText: "#FFFFFF",
        accentSoft: "#CCFF99",
        highlight: "#CCFF99",
        highlightLine: "#336600",
        info: "#CCFF99",
        barAccent: "#336600",
      },
    },
    tokens: {
      bar: "#FFFFFF",
      barText: "#000000",
      barMutedText: "#555555",
      barLine: "#000000",
      barAccent: "#333399",
      controlSelected: "#000000",
      controlSelectedText: "#FFFFFF",
      controlBorder: "#000000",
      workspace: "#DDDDDD",
      tile: "#FFFFFF",
      border: "#000000",
      separator: "#BBBBBB",
      chip: "#EEEEEE",
      shadow: "1px 1px 0 #000000",
      scrim: "rgba(0,0,0,0.4)",
      ink: "#000000",
      muted: "#444444",
      faint: "#555555",
      accent: "#333399",
      accentText: "#FFFFFF",
      accentSoft: "#CCCCFF",
      highlight: "#CCCCFF",
      highlightLine: "#333399",
      info: "#CCCCFF",
      outside: "#FFCC99",
      outsideText: "#663300",
      success: "#CCFFCC",
      successText: "#006600",
      danger: "#FFCCCC",
      dangerText: "#990000",
    },
  },
  dark: {
    accents: {
      violet: null,
      terracotta: {
        accent: "#FF9966",
        accentText: "#000000",
        accentSoft: "#4D2211",
        highlight: "#4D2211",
        highlightLine: "#FF9966",
        info: "#4D2211",
        barAccent: "#FF9966",
      },
      teal: {
        accent: "#66CCCC",
        accentText: "#000000",
        accentSoft: "#003D3D",
        highlight: "#003D3D",
        highlightLine: "#66CCCC",
        info: "#003D3D",
        barAccent: "#66CCCC",
      },
      blue: {
        accent: "#6699FF",
        accentText: "#000000",
        accentSoft: "#112255",
        highlight: "#112255",
        highlightLine: "#6699FF",
        info: "#112255",
        barAccent: "#6699FF",
      },
      lime: {
        accent: "#CCFF66",
        accentText: "#000000",
        accentSoft: "#223300",
        highlight: "#223300",
        highlightLine: "#CCFF66",
        info: "#223300",
        barAccent: "#CCFF66",
      },
    },
    tokens: {
      bar: "#000000",
      barText: "#FFFFFF",
      barMutedText: "#BBBBBB",
      barLine: "#FFFFFF",
      barAccent: "#9999FF",
      controlSelected: "#FFFFFF",
      controlSelectedText: "#000000",
      controlBorder: "#FFFFFF",
      workspace: "#222222",
      tile: "#000000",
      border: "#999999",
      separator: "#444444",
      chip: "#333333",
      shadow: "1px 1px 0 #999999",
      scrim: "rgba(0,0,0,0.6)",
      ink: "#FFFFFF",
      muted: "#CCCCCC",
      faint: "#AAAAAA",
      accent: "#9999FF",
      accentText: "#000000",
      accentSoft: "#2B2B66",
      highlight: "#2B2B66",
      highlightLine: "#9999FF",
      info: "#2B2B66",
      outside: "#4D2600",
      outsideText: "#FFCC99",
      success: "#003300",
      successText: "#99FF99",
      danger: "#4D0000",
      dangerText: "#FF9999",
    },
  },
});

/** The themes a person can choose, in the order the settings show them. */
export const builtInFamilies: readonly ThemeFamily[] = [
  fjord,
  paper,
  plasma,
  mac,
  classic,
];

/** Every mode of every built-in theme: what the build checks and writes. */
export const builtInThemes: readonly Theme[] = modesOf(builtInFamilies);

/** The theme a new client starts with (spec 9.7), following the system's light or dark setting. */
export const defaultFamily: ThemeFamily = fjord;

/** The default theme's light mode, which the stylesheet also puts on `:root`. */
export const defaultTheme: Theme = fjord.light;

/** A `var()` reference to every token, for components: `style={{ color: cssVar.ink }}`. */
export const cssVar: CssVars = Object.fromEntries(
  (
    [
      ...Object.keys(defaultTheme.tokens),
      ...Object.keys(shared),
      ...Object.keys(chrome.light),
    ] as Token[]
  ).map((token) => [token, `var(${cssProperty(token)})`]),
) as unknown as CssVars;
