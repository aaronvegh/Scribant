import assert from "node:assert/strict";
import { test } from "node:test";

import { cssProperty, declarations, stylesheet } from "./css.ts";
import { ACCENTS, builtInThemes, chrome, cssVar, defaultTheme, fjord, paper, plasma, shared, touch, TOUCH_ROOT_SIZE, TOUCH_WIDE, touchWide, type ThemeTokens } from "./index.ts";

test("names properties in kebab case", () => {
  assert.equal(cssProperty("ink"), "--cl-ink");
  assert.equal(cssProperty("barMutedText"), "--cl-bar-muted-text");
  assert.equal(cssVar.controlSelectedText, "var(--cl-control-selected-text)");
});

test("gives a var() for every token", () => {
  assert.deepEqual(Object.keys(cssVar).sort(), [...Object.keys(fjord.light.tokens), ...Object.keys(shared), ...Object.keys(chrome.light)].sort());
  assert.equal(cssVar.bodySize, "var(--cl-body-size)");
});

test("writes the shared tokens, and every token of every theme, with the default on :root", () => {
  const css = stylesheet(builtInThemes, defaultTheme, shared);
  assert.ok(css.includes(`:root {\n  --cl-body-size: ${shared.bodySize};`));
  for (const theme of builtInThemes) {
    assert.ok(css.includes(`[data-theme="${theme.id}"] {`) || css.includes(`[data-theme="${theme.id}"]`));
    for (const [token, value] of Object.entries(theme.tokens)) {
      assert.ok(declarations(theme).includes(`${cssProperty(token as keyof ThemeTokens)}: ${value};`));
    }
  }
  assert.ok(css.includes(`:root,\n[data-theme="${defaultTheme.id}"] {`));
  // The shared block, the default theme, and the touch idiom's two.
  assert.equal(css.match(/:root/g)?.length, 4);
  // Each theme's block, its four other accents and its compact density, the shared block, and
  // the touch idiom's block and its media query with the block inside it.
  assert.equal(css.match(/\{/g)?.length, builtInThemes.length * (1 + (ACCENTS.length - 1) + 1) + 1 + 3);
});

test("writes each other accent and the compact density beside its theme, with only what they change", () => {
  const css = stylesheet(builtInThemes, defaultTheme, shared);
  assert.ok(css.includes(`[data-theme="paper-light"][data-accent="blue"] {\n  --cl-accent: #1C54B8;\n  --cl-accent-text: #FFFFFF;`));
  for (const mode of [plasma.light, plasma.dark]) {
    assert.ok(css.includes(`[data-theme="${mode.id}"][data-accent="teal"] {`));
    assert.ok(!css.includes(`[data-theme="${mode.id}"][data-accent="lime"]`), "its own accent needs no block");
    assert.ok(css.includes(`[data-theme="${mode.id}"][data-density="compact"] {\n  --cl-gap: ${mode.compactGap};\n}`));
  }
  const paperBlue = /\[data-theme="paper-light"\]\[data-accent="blue"\] \{([^}]*)\}/.exec(css)?.[1] ?? "";
  assert.ok(!paperBlue.includes("--cl-highlight:"), "Paper keeps its yellow highlight");
});

test("refuses an accent value that would break out of its declaration", () => {
  const accents = { ...paper.light.accents, blue: { ...(paper.light.accents.blue ?? assert.fail("Paper has a blue")), accent: "red}x{" } };
  assert.throws(() => stylesheet([{ ...paper.light, accents }], defaultTheme, shared), /not a plain CSS value/);
});

test("refuses a value that would break out of its declaration", () => {
  for (const value of ["red; background: url(x)", "x}body{color:red", "a /* b */", "</style>"]) {
    const theme = { ...paper.light, tokens: { ...paper.light.tokens, accent: value } };
    assert.throws(() => declarations(theme), /not a plain CSS value/, value);
  }
});

test("refuses an id that is not safe in a selector", () => {
  for (const id of ['x"] body {', "Paper", "", "1st"]) {
    assert.throws(() => stylesheet([{ ...paper.light, id }], defaultTheme, shared), /id/, id);
  }
});

test("refuses a shared value that would break out of its declaration", () => {
  assert.throws(() => stylesheet(builtInThemes, defaultTheme, { ...shared, bodySize: "1px}x{" }), /not a plain CSS value/);
});

test("theme ids are unique", () => {
  const ids = builtInThemes.map((t) => t.id);
  assert.equal(new Set(ids).size, ids.length);
});

test("writes the touch idiom after the themes, so that it wins over the shared sizes (decision 0132)", () => {
  const css = stylesheet(builtInThemes, defaultTheme, shared);
  const at = css.indexOf(`:root[data-idiom="touch"] {`);
  assert.ok(at > css.lastIndexOf(`[data-theme=`), "after every theme");
  assert.ok(css.includes(`:root[data-idiom="touch"] {\n  font-size: ${TOUCH_ROOT_SIZE};\n  --cl-body-size: ${touch.bodySize};\n  --cl-small-size: ${touch.smallSize};\n  --cl-margin: ${touch.margin};\n  --cl-title-size: var(--cl-touch-title-size);\n}`));
  // Each theme's title under touch is its own size at the default Body, scaled with the root's
  // as Dynamic Type scales it (plan, phase 3 step 14).
  for (const theme of builtInThemes) {
    const px = Number.parseFloat(theme.tokens.titleSize);
    assert.ok(css.includes(`--cl-touch-title-size: calc(1rem * ${px} / ${Number.parseFloat(TOUCH_ROOT_SIZE)});`), theme.name);
  }
  assert.ok(css.includes(`@media (min-width: ${TOUCH_WIDE}) {\n  :root[data-idiom="touch"] {\n    --cl-margin: ${touchWide.margin};\n  }\n}`));
});

test("gives each theme the colours of the system's bars for its scheme", () => {
  for (const theme of builtInThemes) {
    const own = new RegExp(`\\[data-theme="${theme.id}"\\] \\{([^}]*)\\}`).exec(stylesheet(builtInThemes, defaultTheme, shared))?.[1] ?? "";
    assert.ok(own.includes(`--cl-chrome-glass: ${chrome[theme.scheme].chromeGlass};`), theme.name);
    assert.ok(own.includes(`--cl-chrome-label: ${chrome[theme.scheme].chromeLabel};`), theme.name);
  }
});
