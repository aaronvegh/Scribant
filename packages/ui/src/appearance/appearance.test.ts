import assert from "node:assert/strict";
import { test } from "node:test";

import { builtInFamilies, fjord, paper, plasma } from "@scribant/tokens";

import { chooseAccent, resolveAppearance, schemeFor, type AppearanceChoice } from "./appearance.ts";

const choice: AppearanceChoice = { theme: "paper", mode: "auto", density: "comfortable", accent: null };

test("auto shows the theme's light mode by day and its dark mode by night", () => {
  assert.equal(resolveAppearance(choice, builtInFamilies, "light", fjord).theme, paper.light);
  assert.equal(resolveAppearance(choice, builtInFamilies, "dark", fjord).theme, paper.dark);
  assert.equal(schemeFor("auto", "dark"), "dark");
});

test("light or dark holds whatever the system shows", () => {
  assert.equal(resolveAppearance({ ...choice, mode: "light" }, builtInFamilies, "dark", fjord).theme, paper.light);
  assert.equal(resolveAppearance({ ...choice, mode: "dark" }, builtInFamilies, "light", fjord).theme, paper.dark);
});

test("a theme this build does not know falls back, in the mode chosen", () => {
  const gone = resolveAppearance({ ...choice, theme: "gone", mode: "dark" }, builtInFamilies, "light", plasma);
  assert.equal(gone.family, plasma);
  assert.equal(gone.theme, plasma.dark);
  // The id of a mode is not a theme's.
  assert.equal(resolveAppearance({ ...choice, theme: "paper-dark" }, builtInFamilies, "light", fjord).family, fjord);
});

test("an accent applies to any theme but its owner, in both modes, and one not known is none", () => {
  const teal = { ...choice, accent: "teal" };
  assert.equal(resolveAppearance(teal, builtInFamilies, "light", fjord).accent, "teal");
  assert.equal(resolveAppearance(teal, builtInFamilies, "dark", fjord).accent, "teal");
  assert.equal(resolveAppearance({ ...teal, theme: "fjord" }, builtInFamilies, "dark", fjord).accent, null);
  assert.equal(resolveAppearance({ ...choice, accent: "mauve" }, builtInFamilies, "dark", fjord).accent, null);
});

test("choosing the shown theme's own accent means none in its place", () => {
  assert.equal(chooseAccent(choice, "terracotta", paper).accent, null);
  assert.equal(chooseAccent(choice, "violet", paper).accent, "violet");
});
