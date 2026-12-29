import assert from "node:assert/strict";
import { test } from "node:test";

import { checkChrome, checkShared, checkTheme, NON_TEXT, PAIRS, pairContrast, TEXT } from "./check.ts";
import { contrast, luminance, parseColor } from "./color.ts";
import {
  ACCENTS,
  builtInFamilies,
  builtInThemes,
  chrome,
  everyVariant,
  fjord,
  GLYPH_COLORS,
  glyphToken,
  shared,
  withAccent,
  type Theme,
  type ThemeTokens,
} from "./index.ts";

const withTokens = (changes: Partial<ThemeTokens>): Theme => ({
  ...fjord.light,
  name: "Changed",
  tokens: { ...fjord.light.tokens, ...changes },
});

for (const theme of everyVariant(builtInThemes)) {
  test(`${theme.name} meets every theme rule`, () => {
    assert.deepEqual(checkTheme(theme), []);
  });
}

test("each theme names its own accent, and tunes every other", () => {
  for (const theme of builtInThemes) {
    for (const accent of ACCENTS) {
      assert.equal(theme.accents[accent] === null, accent === theme.accent, `${theme.name} with ${accent}`);
    }
    assert.equal(withAccent(theme, theme.accent), theme);
    const other = ACCENTS.find((a) => a !== theme.accent) ?? theme.accent;
    assert.notEqual(withAccent(theme, other).tokens.accent, theme.tokens.accent);
  }
});

test("every theme has a light and a dark mode, which share its accent, fonts and shape", () => {
  assert.equal(builtInThemes.length, builtInFamilies.length * 2);
  for (const family of builtInFamilies) {
    const { light, dark } = family;
    assert.deepEqual([light.id, light.scheme, light.family], [`${family.id}-light`, "light", family.id]);
    assert.deepEqual([dark.id, dark.scheme, dark.family], [`${family.id}-dark`, "dark", family.id]);
    assert.deepEqual([light.accent, dark.accent], [family.accent, family.accent]);
    assert.equal(light.compactGap, dark.compactGap);
    for (const token of ["headingFont", "headingWeight", "bodyFont", "titleSize", "letterSpacing", "radius", "radiusSmall", "gap"] as const) {
      assert.equal(light.tokens[token], dark.tokens[token], `${family.name} ${token}`);
    }
    // The mode a theme is named for is the darker or the lighter of its two.
    const lightness = (theme: Theme): number => {
      const tile = parseColor(theme.tokens.tile) ?? assert.fail(`${theme.name} tile`);
      return luminance(tile);
    };
    assert.ok(lightness(light) > 0.5 && lightness(dark) < 0.1, family.name);
  }
});

test("every text token is checked on every surface", () => {
  for (const foreground of ["ink", "muted", "faint"]) {
    for (const background of ["workspace", "tile", "chip", "accentSoft", "highlight"]) {
      const pair = PAIRS.find((p) => p.foreground === foreground && p.background === background);
      assert.equal(pair?.minimum, TEXT, `${foreground} on ${background}`);
    }
  }
  assert.ok(PAIRS.every((p) => p.minimum === TEXT || p.minimum === NON_TEXT));
});

test("refuses text below 4.5:1", () => {
  // #777777 on white is 4.48:1.
  const failures = checkTheme(withTokens({ faint: "#777777" }));
  assert.ok(failures.some((f) => f.message.startsWith("faint on tile")), JSON.stringify(failures));
  assert.equal(checkTheme(withTokens({ faint: "#767676" })).filter((f) => f.message.startsWith("faint on tile")).length, 0);
});

test("refuses a control below 3:1", () => {
  const failures = checkTheme(withTokens({ accent: "#9AD0CF", accentText: "#0E2233" }));
  assert.ok(failures.some((f) => f.message.startsWith("accent on tile")));
});

test("refuses a focused-tab strip that merges with the bar", () => {
  // Fjord's accent is 2.9:1 on its bar: the strip that made the focused tab look short.
  const failures = checkTheme(withTokens({ barAccent: fjord.light.tokens.accent }));
  assert.ok(failures.some((f) => f.message.startsWith("barAccent on bar")), JSON.stringify(failures));
});

test("measures a translucent foreground over its background", () => {
  const pair = PAIRS.find((p) => p.foreground === "ink" && p.background === "tile");
  assert.ok(pair);
  const faded = withTokens({ ink: "rgba(14,34,51,0.2)" });
  const ratio = pairContrast(faded, pair);
  // Ink at 20% over white is about 1.5:1.
  assert.ok(ratio !== undefined && ratio < 2);
  assert.ok(checkTheme(faded).some((f) => f.message.startsWith("ink on tile")));
});

test("refuses a translucent surface", () => {
  assert.ok(checkTheme(withTokens({ tile: "rgba(255,255,255,0.5)" })).some((f) => f.message.includes("cannot be measured")));
});

test("refuses a colour it cannot read", () => {
  const failures = checkTheme(withTokens({ separator: "hsl(200 20% 90%)" }));
  assert.ok(failures.some((f) => f.message.startsWith("separator is not a colour")));
});

test("keeps outside in the amber family", () => {
  const failures = checkTheme(withTokens({ outside: "#E3EDFF", outsideText: "#1D3F8A" }));
  assert.ok(failures.some((f) => f.message.startsWith("outside is not amber")));
  assert.ok(failures.some((f) => f.message.startsWith("outsideText is not amber")));
  for (const theme of builtInThemes) {
    assert.ok(parseColor(theme.tokens.outside));
  }
});

test("a theme chooses its fonts, and each list ends in a generic family", () => {
  assert.deepEqual(checkTheme(withTokens({ bodyFont: "Georgia, serif", headingFont: "Geneva, system-ui" })), []);
  const failures = checkTheme(withTokens({ bodyFont: "Geneva, Inter", headingFont: "" }));
  assert.ok(failures.some((f) => f.message.startsWith("bodyFont must end in a generic family")), JSON.stringify(failures));
  assert.ok(failures.some((f) => f.message.startsWith("headingFont must end in a generic family")));
});

test("glyph text is readable on every glyph colour", () => {
  assert.deepEqual(checkShared(shared), []);
  assert.equal(glyphToken("teal"), "glyphTeal");
  for (const color of GLYPH_COLORS) {
    assert.ok(glyphToken(color) in shared, color);
  }
});

test("refuses a glyph colour too light for its text", () => {
  const failures = checkShared({ ...shared, glyphAmber: "#F5C542" });
  assert.equal(failures.length, 1);
  assert.match(failures[0]?.message ?? "", /glyphAmber/);
});

test("the system's bars, as a story stands in for them, are legible in both schemes (decision 0132)", () => {
  assert.deepEqual(checkChrome(), []);
});

test("a tab's count on the stand-in's bars is legible", () => {
  assert.ok(checkChrome().length === 0);
  assert.ok(contrast(parseColor(chrome.light.chromeBadgeText) ?? assert.fail(), parseColor(chrome.light.chromeBadge) ?? assert.fail()) >= TEXT);
});
