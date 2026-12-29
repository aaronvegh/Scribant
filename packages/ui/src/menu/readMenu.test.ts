import assert from "node:assert/strict";
import { test } from "node:test";

import { readMenu, readStrip, type Entry, type Marker } from "./readMenu.ts";

/** A marker as an item draws it: its kind, its key, and any markers within. */
function marker(kind: string | null, key = "", children: Marker[] = []): Marker {
  return {
    children,
    getAttribute: (name) => (name === "data-press" ? kind : name === "data-key" ? key : null),
  };
}

const entry = (title: string, run: (() => void) | null, more: Partial<Entry> = {}): Entry => ({
  title,
  icon: null,
  danger: false,
  enabled: true,
  run,
  ...more,
});

void test("a menu is read in order, in the groups its lines make, with each action's id and what it runs", () => {
  const ran: string[] = [];
  const entries = new Map<string, Entry>([
    ["a", entry("Edit", () => ran.push("edit"))],
    ["s", entry("Remind Me", null)],
    ["s1", entry("In an Hour", () => ran.push("hour"))],
    ["e", entry("Empty", null)],
    ["d", entry("Delete", () => ran.push("delete"), { danger: true })],
    ["n", entry("Nothing to do", null)],
  ]);
  const root = marker(null, "", [
    marker("break"),
    marker("item", "a"),
    // A fragment's or a wrapper's element is looked through.
    marker(null, "", [marker("submenu", "s", [marker("item", "s1")])]),
    marker("submenu", "e"),
    marker("break"),
    marker("break"),
    marker("item", "d"),
    marker("item", "n"),
    marker("item", "unknown"),
  ]);
  const { items, runs } = readMenu(root, entries);
  assert.deepEqual(
    items.map((i) => [i.id, i.title, i.group, i.danger, i.enabled, i.items.map((j) => j.id)]),
    [
      ["m0", "Edit", "g0", false, true, []],
      ["m1", "Remind Me", "g0", false, true, ["m2"]],
      // An empty submenu is left out; two lines in a row make one break.
      ["m4", "Delete", "g1", true, true, []],
      // An item with nothing to run cannot be chosen.
      ["m5", "Nothing to do", "g1", false, false, []],
    ],
  );
  runs.get("m2")?.();
  runs.get("m4")?.();
  assert.deepEqual(ran, ["hour", "delete"]);
  assert.equal(runs.has("m1"), false);
});

void test("the strip keeps its first four, each with its own id", () => {
  const runs = new Map<string, () => void>();
  const strip = readStrip(
    ["👍", "👀", "✅", "🎉", "🙏"].map((emoji) => ({ title: emoji, emoji, onAction: () => {} })),
    runs,
  );
  assert.deepEqual(
    strip.map((s) => [s.id, s.emoji, s.chosen]),
    [
      ["r0", "👍", false],
      ["r1", "👀", false],
      ["r2", "✅", false],
      ["r3", "🎉", false],
    ],
  );
  assert.deepEqual([...runs.keys()], ["r0", "r1", "r2", "r3"]);
});
