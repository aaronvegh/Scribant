import assert from "node:assert/strict";
import { test } from "node:test";

import { applyIdiom, firstIdiom, idiomFor } from "./idiom.ts";

test("iOS and iPadOS are touch, the Mac the pointer's (decision 0132)", () => {
  assert.equal(idiomFor("ios"), "touch");
  assert.equal(idiomFor("mac"), "pointer");
});

test("the first paint guesses by whether the screen takes touches", () => {
  assert.equal(firstIdiom({ maxTouchPoints: 0 }), "pointer");
  assert.equal(firstIdiom({ maxTouchPoints: 5 }), "touch");
});

test("the idiom is an attribute only under touch", () => {
  const element = { dataset: {} as Record<string, string | undefined> };
  applyIdiom(element, "touch");
  assert.equal(element.dataset["idiom"], "touch");
  applyIdiom(element, "pointer");
  assert.ok(!("idiom" in element.dataset));
});
