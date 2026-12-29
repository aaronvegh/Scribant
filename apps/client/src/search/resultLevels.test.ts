import assert from "node:assert/strict";
import { test } from "node:test";

import type { AppLevels } from "@scribant/ui";

import { resultLocation, resultOver, type ResultLocation } from "./resultLevels.ts";

const SEARCH_AT = "search-at";
const MAIL_AT = "mail-at";

/** An app's levels, with what going back and `go` were asked. */
function app(ids: readonly [string, boolean][], location: string): { levels: AppLevels; backs: [number, boolean][]; gone: string[] } {
  const backs: [number, boolean][] = [];
  const gone: string[] = [];
  return {
    levels: {
      levels: ids.map(([id, task]) => ({ id, title: id, content: null, ...(task ? { task: true } : {}) })),
      back: (depth, keeps) => backs.push([depth, keeps]),
      location,
      go: (to) => gone.push(to),
    },
    backs,
    gone,
  };
}

const search = () => app([["query", false], ["results", true]], SEARCH_AT);
const mail = () => app([["mailboxes", false], ["inbox", false], ["conversation", true]], MAIL_AT);

test("a result is its app's task, pushed over Search's results (Aaron, 2026-12-03)", () => {
  const s = search();
  const m = mail();
  const over = resultOver(s.levels, "mail", () => m.levels, () => {});
  assert.deepEqual(
    over.levels.map((l) => l.id),
    ["query", "results", "conversation"],
  );
  assert.deepEqual(resultLocation(over.location ?? ""), { search: SEARCH_AT, app: "mail", at: MAIL_AT });
});

test("with no result, or an app showing no task, Search is as it is", () => {
  const s = search();
  assert.equal(resultOver(s.levels, null, () => mail().levels, () => {}).levels.length, 2);
  assert.equal(resultOver(s.levels, null, () => mail().levels, () => {}).location, SEARCH_AT);
  const places = app([["mailboxes", false], ["inbox", false]], MAIL_AT);
  assert.equal(resultOver(s.levels, "mail", () => places.levels, () => {}).levels.length, 2);
  assert.equal(resultOver(s.levels, "mail", () => undefined, () => {}).levels.length, 2);
});

test("going back from the result returns to the results, and its app to where it was found", () => {
  const s = search();
  const m = mail();
  const lent: (string | null)[] = [];
  resultOver(s.levels, "mail", () => m.levels, (a) => lent.push(a)).back(2, false);
  assert.deepEqual(lent, [null]);
  assert.deepEqual(m.backs, [[2, false]]);
  assert.deepEqual(s.backs, []);
});

test("going back further leaves the result and Search's results both", () => {
  const s = search();
  const m = mail();
  const lent: (string | null)[] = [];
  resultOver(s.levels, "mail", () => m.levels, (a) => lent.push(a)).back(1, false);
  assert.deepEqual(lent, [null]);
  assert.deepEqual(s.backs, [[1, false]]);
});

test("going back within the result's own screens is its app's", () => {
  const s = search();
  const m = app([["places", false], ["conversation", true], ["thread", true]], MAIL_AT);
  const lent: (string | null)[] = [];
  resultOver(s.levels, "chat", () => m.levels, (a) => lent.push(a)).back(3, false);
  assert.deepEqual(m.backs, [[2, false]]);
  assert.deepEqual(lent, []);
});

test("going back in the list's column keeps the result beside", () => {
  const s = search();
  const m = mail();
  const lent: (string | null)[] = [];
  resultOver(s.levels, "mail", () => m.levels, (a) => lent.push(a)).back(1, true);
  assert.deepEqual(lent, []);
  assert.deepEqual(s.backs, [[1, true]]);
});

test("the other page's location shows the result over the same search", () => {
  const s = search();
  const m = mail();
  const lent: (string | null)[] = [];
  const at: ResultLocation = { search: "elsewhere", app: "mail", at: "conversation-2" };
  resultOver(s.levels, null, () => m.levels, (a) => lent.push(a)).go?.(JSON.stringify(at));
  assert.deepEqual(lent, ["mail"]);
  assert.deepEqual(s.gone, ["elsewhere"]);
  assert.deepEqual(m.gone, ["conversation-2"]);
  // A location of Search's own takes the result away.
  const away: (string | null)[] = [];
  resultOver(s.levels, "mail", () => m.levels, (a) => away.push(a)).go?.("other");
  assert.deepEqual(away, [null]);
  assert.deepEqual(s.gone, ["elsewhere", "other"]);
});

test("only a location written with a result is read as one", () => {
  assert.equal(resultLocation(SEARCH_AT), null);
  assert.equal(resultLocation(JSON.stringify({ search: "a", app: "mail" })), null);
  assert.equal(resultLocation(JSON.stringify({ search: "a", app: "mail", at: "b", more: 1 })), null);
  assert.equal(resultLocation(JSON.stringify({ search: "a", app: 1, at: "b" })), null);
  assert.equal(resultLocation(JSON.stringify(["a", "mail", "b"])), null);
});
