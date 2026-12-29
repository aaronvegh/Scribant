import assert from "node:assert/strict";
import { test } from "node:test";

import { chooseLocales, makeBundles, mergeResources, msg, primaryLocale } from "./strings.ts";

const en = `
hello = Hello, { $name }
waiting =
    { $count ->
        [one] 1 waiting
       *[other] { $count } waiting
    }
only-english = Only in English
`;
const fr = `
hello = Bonjour, { $name }
waiting =
    { $count ->
        [one] { $count } en attente
       *[other] { $count } en attente
    }
`;

function format(bundles: ReturnType<typeof makeBundles>, id: string, args?: Record<string, string | number>): string {
  for (const bundle of bundles) {
    const message = bundle.getMessage(id);
    if (message?.value) {
      return bundle.formatPattern(message.value, args ?? null);
    }
  }
  return id;
}

test("the person's languages come first, and English last", () => {
  const resources = { en: [en], fr: [fr] };
  assert.deepEqual(chooseLocales(["fr-CA", "en-GB"], resources), ["fr", "en"]);
  assert.deepEqual(chooseLocales(["de-DE"], resources), ["en"]);
  assert.deepEqual(chooseLocales([], resources), ["en"]);
});

test("a message missing in one language falls back to English", () => {
  const bundles = makeBundles(["fr-FR"], { en: [en], fr: [fr] }, (e) => assert.fail(e));
  assert.equal(format(bundles, "hello", { name: "Sam" }), "Bonjour, Sam");
  assert.equal(format(bundles, "only-english"), "Only in English");
});

test("plurals, and numbers in the person's own region, with no isolation marks", () => {
  const bundles = makeBundles(["en-IN"], { en: [en] }, (e) => assert.fail(e));
  assert.equal(primaryLocale(bundles), "en-IN");
  assert.deepEqual(bundles[0]?.locales, ["en-IN", "en"]);
  assert.equal(format(bundles, "waiting", { count: 1 }), "1 waiting");
  // Indian English groups digits in lakhs.
  assert.equal(format(bundles, "waiting", { count: 1234567 }), "12,34,567 waiting");
  assert.equal(format(bundles, "hello", { name: "Sam" }), "Hello, Sam");
});

test("an id given twice is reported", () => {
  const errors: Error[] = [];
  makeBundles(["en"], mergeResources({ en: ["a = One"] }, { en: ["a = Two"] }), (e) => errors.push(e));
  assert.equal(errors.length, 1);
});

test("a message carries its id and only the arguments given", () => {
  assert.deepEqual(msg("tab-open"), { id: "tab-open" });
  assert.deepEqual(msg("tab-column", { column: 2 }), { id: "tab-column", args: { column: 2 } });
});
