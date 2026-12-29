import assert from "node:assert/strict";
import { test } from "node:test";

import type { SearchQuery } from "@scribant/ui";

import { searchLocation, writeSearchLocation } from "./location.ts";

const query: SearchQuery = {
  text: "harbour",
  types: ["coldline.chat.message"],
  within: "0193a7c2-5b1e-7c3a-9f00-1d2e3f405162",
  author: null,
  modifiedFrom: "2026-11-01T00:00:00Z",
  modifiedTo: null,
  hasAttachment: true,
  states: [],
  includeTrashed: false,
  order: "newest",
};

void test("a location Search wrote is read back as it was (decision 0139)", () => {
  for (const results of [true, false]) {
    assert.deepEqual(searchLocation(writeSearchLocation({ query, results })), { query, results });
  }
});

void test("anything else is no location", () => {
  const written = (over: Record<string, unknown>, results: unknown = true): string => JSON.stringify({ query: { ...query, ...over }, results });
  for (const text of [
    "",
    "not json",
    "[]",
    "{}",
    JSON.stringify({ query, results: "yes" }),
    JSON.stringify({ query: [query], results: true }),
    written({ text: 1 }),
    written({ text: "x".repeat(1025) }),
    written({ types: "coldline.chat.message" }),
    written({ types: [1] }),
    written({ within: 1 }),
    written({ hasAttachment: "true" }),
    written({ order: "oldest" }),
    written({ states: Array.from({ length: 33 }, () => "active") }),
  ]) {
    assert.equal(searchLocation(text), null, text);
  }
});
