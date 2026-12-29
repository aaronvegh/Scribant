/**
 * Tokens as CSS custom properties (spec 9.7). Each theme becomes a block of `--cl-*` variables
 * under `[data-theme="<id>"]`, and the default theme also under `:root`, so a component styles
 * itself with `var(--cl-ink)` (through [`cssVar`]) and the client changes theme by setting one
 * attribute. An accent in place of the theme's own is a second attribute, `data-accent`, and the
 * compact density a third, `data-density="compact"` (decision 0046); each sets only the tokens
 * it changes, on the same element as `data-theme`. The touch idiom is a fourth,
 * `data-idiom="touch"`, which iOS and iPadOS set: iOS's text sizes and layout margins in place of
 * the pointer's (decision 0132). Each theme also carries the colours of the system's bars for its
 * scheme, which only a story's stand-in for them reads.
 */

import {
  ACCENTS,
  chrome,
  touch,
  TOUCH_ROOT_SIZE,
  TOUCH_WIDE,
  touchWide,
  type AccentTokens,
  type ChromeTokens,
  type SharedTokens,
  type Theme,
  type ThemeTokens,
  type TouchTokens,
} from "./index.ts";

/** Any token's name: a theme's, one the same in every theme, or one of the system's bars. */
export type Token = keyof ThemeTokens | keyof SharedTokens | keyof ChromeTokens;

/** The custom property that holds `token`: `ink` → `--cl-ink`, `barText` → `--cl-bar-text`. */
export function cssProperty(token: Token): `--cl-${string}` {
  return `--cl-${token.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)}`;
}

/** A `var()` reference to every token, for components: `style={{ color: cssVar.ink }}`. */
export type CssVars = { readonly [K in Token]: string };

/** Characters that would end a declaration or a block early. */
const UNSAFE = /[;{}<>\\]|\/\*|\*\//;

/** The declarations of one theme. Refuses a value that could break out of its declaration. */
export function declarations(theme: Theme): string {
  return block(theme.name, theme.tokens);
}

function block(
  owner: string,
  tokens: ThemeTokens | SharedTokens | AccentTokens | ChromeTokens | Pick<ThemeTokens, "gap"> | Partial<TouchTokens>,
): string {
  return (Object.keys(tokens) as (keyof typeof tokens)[])
    .map((token) => {
      const value: string | undefined = tokens[token];
      if (value === undefined) {
        throw new Error(`${owner}: ${token} has no value`);
      }
      if (UNSAFE.test(value)) {
        throw new Error(`${owner}: ${token} has a value that is not a plain CSS value`);
      }
      return `  ${cssProperty(token)}: ${value};`;
    })
    .join("\n");
}

/** A theme id that is safe inside an attribute selector. */
const ID = /^[a-z][a-z0-9-]*$/;

/**
 * A stylesheet with the shared tokens on `:root`, then every theme in `themes`, `defaultTheme`
 * also on `:root`.
 */
export function stylesheet(themes: readonly Theme[], defaultTheme: Theme, shared: SharedTokens): string {
  const blocks = themes.map((theme) => {
    if (!ID.test(theme.id)) {
      throw new Error(`${theme.name}: the id ${JSON.stringify(theme.id)} is not lower-case letters, digits and hyphens`);
    }
    const own = `[data-theme="${theme.id}"]`;
    const selector = theme.id === defaultTheme.id ? `:root,\n${own}` : own;
    const accents = ACCENTS.flatMap((accent) => {
      const tokens = theme.accents[accent];
      return tokens === null ? [] : [`${own}[data-accent="${accent}"] {\n${block(`${theme.name} with ${accent}`, tokens)}\n}\n`];
    });
    const compact = `${own}[data-density="compact"] {\n${block(`${theme.name}, compact`, { gap: theme.compactGap })}\n}\n`;
    const bars = block(`${theme.name}, the system's bars`, chrome[theme.scheme]);
    // Its title under touch follows Dynamic Type, as iOS's title styles do (decision 0132).
    const touchTitleSize = `  /* ${theme.name}, its title under touch */\n  --cl-touch-title-size: ${touchTitle(theme)};`;
    return [`${selector} {\n${declarations(theme)}\n${bars}\n${touchTitleSize}\n}\n`, ...accents, compact].join("\n");
  });
  const sharedBlock = `:root {\n${block("Shared tokens", shared)}\n}\n`;
  return `/* Generated from @scribant/tokens (spec 9.7). Do not edit: change src/index.ts. */\n\n${[sharedBlock, ...blocks, touchBlocks()].join("\n")}`;
}

/** A theme's title size under touch: its own size at iOS's default Body, scaled with the root's. */
function touchTitle(theme: Theme): string {
  const px = /^(\d+(?:\.\d+)?)px$/.exec(theme.tokens.titleSize)?.[1];
  const root = /^(\d+(?:\.\d+)?)px$/.exec(TOUCH_ROOT_SIZE)?.[1];
  if (px === undefined || root === undefined) {
    throw new Error(`${theme.name}: the title size ${theme.tokens.titleSize} is not in px, so it cannot follow Dynamic Type`);
  }
  return `calc(1rem * ${px} / ${root})`;
}

/**
 * The touch idiom (decision 0132): the root's font size, which every size under touch is a
 * multiple of, then iOS's text sizes and layout margin, and its wider margin in a regular width.
 * It comes after the themes, and names `:root` as they do, so that it wins over the shared sizes.
 */
function touchBlocks(): string {
  const own = `:root[data-idiom="touch"]`;
  return (
    `${own} {\n  font-size: ${TOUCH_ROOT_SIZE};\n${block("Touch", touch)}\n  --cl-title-size: var(--cl-touch-title-size);\n}\n\n` +

    `@media (min-width: ${TOUCH_WIDE}) {\n  ${own} {\n${block("Touch, regular width", touchWide).replace(/^/gm, "  ")}\n  }\n}\n`
  );
}
