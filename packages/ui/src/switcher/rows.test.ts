import assert from "node:assert/strict";
import { test } from "node:test";

import { emptyQuery, SEARCH_TYPES } from "../search/types.ts";
import { SEARCH_ALL, switcherRow, switcherRows, type SwitcherItem, type SwitcherRowsInput } from "./rows.ts";

const t = ((key: string, args?: Record<string, unknown>) => (args === undefined ? key : `${key}(${String(args["text"])})`)) as SwitcherRowsInput["t"];

const channel: SwitcherItem = { kind: "container", id: "c1", name: "platform-dev", typeName: SEARCH_TYPES.channel, parent: "s1" };
const person: SwitcherItem = { kind: "person", id: "p2", name: "Platon Ivanov", typeName: null, parent: null };
const saved: SwitcherItem = { kind: "savedSearch", id: "q3", name: "Launch", typeName: null, parent: null };
const unknown: SwitcherItem = { kind: "object", id: "o4", name: "Notes", typeName: "coldline.something.new", parent: null };

const input = (more: Partial<SwitcherRowsInput>): SwitcherRowsInput => ({
  text: "",
  items: null,
  recent: [],
  placeOf: (item) => (item.parent === "s1" ? "Engineering" : null),
  describe: (query) => `words:${query.text}`,
  t,
  ...more,
});

test("with nothing typed, the recent searches stand under their heading, then Open Search", () => {
  const rows = switcherRows(input({ recent: [{ ...emptyQuery(), text: "launch" }] }));
  assert.deepEqual(
    rows.sections.map((s) => [s.heading, s.rows.map((r) => [r.key, r.title, r.icon])]),
    [
      ["switcher-recent", [["recent:0", "words:launch", "recent"]]],
      [null, [[SEARCH_ALL, "switcher-open-search", "search"]]],
    ],
  );
  assert.equal(rows.first, "recent:0");
  assert.equal(rows.finding, false);
});

test("with words, the matches, each with its picture and place, then the search of everything", () => {
  const rows = switcherRows(input({ text: " pla ", items: [channel, person, saved, unknown] }));
  assert.deepEqual(
    rows.sections.map((s) => s.rows.map((r) => [r.key, r.title, r.place, r.icon])),
    [
      [
        ["container:c1", "#platform-dev", "Engineering", "channel"],
        ["person:p2", "Platon Ivanov", null, "person"],
        ["savedSearch:q3", "Launch", null, "savedSearch"],
        ["object:o4", "Notes", null, "file"],
      ],
      [[SEARCH_ALL, "switcher-search-all(pla)", null, "search"]],
    ],
  );
  // The top match is the default; choosing the last searches the words as typed, trimmed.
  assert.equal(rows.first, "container:c1");
  const all = switcherRow(rows, SEARCH_ALL);
  assert.ok(all?.kind === "all" && all.text === "pla");
});

test("while the matches are on their way, the search of everything is the default, and is finding", () => {
  const rows = switcherRows(input({ text: "pla", items: null, recent: [{ ...emptyQuery(), text: "old" }] }));
  assert.deepEqual(rows.sections.map((s) => s.rows.map((r) => r.key)), [[SEARCH_ALL]]);
  assert.equal(rows.first, SEARCH_ALL);
  assert.equal(rows.finding, true);
  assert.equal(switcherRow(rows, "recent:0"), undefined);
});
