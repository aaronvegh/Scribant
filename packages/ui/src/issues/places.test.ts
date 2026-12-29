import assert from "node:assert/strict";
import { test } from "node:test";

import { boardColumns, filterFor, historyEvents, keyFrom, placeKey, placeOf } from "./places.ts";
import { NO_FILTER, type IssuePlace } from "./types.ts";

test("each view shows the issues it names", () => {
  assert.deepEqual(filterFor({ kind: "view", view: "triage" }, NO_FILTER), { statuses: ["triage"] });
  assert.deepEqual(filterFor({ kind: "view", view: "open" }, NO_FILTER), { statuses: ["open", "progress"] });
  assert.deepEqual(filterFor({ kind: "view", view: "mine" }, NO_FILTER), { statuses: ["triage", "open", "progress"], assignee: "me" });
  assert.deepEqual(filterFor({ kind: "view", view: "unassigned" }, NO_FILTER), { statuses: ["triage", "open", "progress"], assignee: "none" });
  assert.deepEqual(filterFor({ kind: "view", view: "closed" }, NO_FILTER), { statuses: ["fixed", "wontfix"] });
});

test("a milestone shows all its issues; a component its open ones", () => {
  assert.deepEqual(filterFor({ kind: "milestone", id: "m" }, NO_FILTER), { milestone: "m" });
  assert.deepEqual(filterFor({ kind: "component", name: "Sync" }, NO_FILTER), { statuses: ["triage", "open", "progress"], component: "Sync" });
});

test("the filters chosen narrow a place, but never undo what the place is", () => {
  const choice = { severity: "high", component: "Mail", milestone: "m2", text: "  stalls " };
  assert.deepEqual(filterFor({ kind: "view", view: "open" }, choice), { statuses: ["open", "progress"], severity: "high", component: "Mail", milestone: "m2", text: "stalls" });
  assert.deepEqual(filterFor({ kind: "milestone", id: "m" }, choice), { milestone: "m", severity: "high", component: "Mail", text: "stalls" });
  assert.deepEqual(filterFor({ kind: "component", name: "Sync" }, choice), { statuses: ["triage", "open", "progress"], component: "Sync", severity: "high", milestone: "m2", text: "stalls" });
});

test("places go to keys and back", () => {
  const places: readonly IssuePlace[] = [{ kind: "view", view: "mine" }, { kind: "milestone", id: "01ab" }, { kind: "component", name: "Mail: gateway" }];
  for (const place of places) assert.deepEqual(placeOf(placeKey(place)), place);
  assert.equal(placeOf("view:nowhere"), null);
  assert.equal(placeOf("nothing"), null);
});

test("a board has open, in progress and fixed, and triage or won't fix only when it holds them", () => {
  assert.deepEqual(boardColumns(["open"]), ["open", "progress", "fixed"]);
  assert.deepEqual(boardColumns(["triage", "wontfix"]), ["triage", "open", "progress", "fixed", "wontfix"]);
});

test("an issue's history reads as what each change did", () => {
  const at = "2026-11-22T10:00:00Z";
  const events = historyEvents([
    { version: 1, at, by: "rosa", change: "create", changes: { body: { new: { title: "x" } } } },
    { version: 2, at, by: "maya", change: "update", changes: { severity: { old: null, new: "high" }, assignee: { old: null, new: "jonas" } } },
    { version: 3, at, by: "maya", change: "transition", changes: { lifecycle_state: { old: "triage", new: "open" } } },
    { version: 4, at, by: "jonas", change: "update", changes: { assignee: { old: "jonas", new: null }, title: { old: "x", new: "y" }, description: { old: null, new: {} } } },
    { version: 5, at, by: "jonas", change: "trash", changes: { state: { old: "live", new: "trashed" } } },
  ]);
  assert.deepEqual(
    events.map((e) => e.kind),
    ["filed", "assigned", "severity", "status", "assigned", "title", "description"],
  );
  assert.deepEqual(events[1], { kind: "assigned", at, by: "maya", to: "jonas" });
  assert.deepEqual(events[3], { kind: "status", at, by: "maya", status: "open" });
  assert.deepEqual(events[4], { kind: "assigned", at, by: "jonas", to: null });
});

test("a list's key comes from its name: its words' first letters, or a word's first four", () => {
  assert.equal(keyFrom("Harbor bugs"), "HB");
  assert.equal(keyFrom("Website"), "WEBS");
  assert.equal(keyFrom("iOS app 2"), "IA2");
  assert.equal(keyFrom("Café crème"), "CC");
  assert.equal(keyFrom("2026 roadmap"), "ROAD");
  assert.equal(keyFrom(""), "");
});
