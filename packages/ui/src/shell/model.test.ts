import assert from "node:assert/strict";
import { test } from "node:test";

import { columnsThatFit, dropMove, firstVisible, initialShell, layoutFor, shellReducer, type ShellAction, type ShellState } from "./model.ts";

const PINNED = ["home", "chat", "mail", "docs", "projects", "calls"];

function apply(state: ShellState, ...actions: ShellAction[]): ShellState {
  return actions.reduce(shellReducer, state);
}

test("columns follow the order apps were opened, tabs keep the bar's order", () => {
  const state = initialShell(PINNED, ["mail", "chat"]);
  assert.deepEqual(state.columns, ["mail", "chat"]);
  assert.deepEqual(state.tabs, PINNED);
  assert.equal(state.focused, "chat");
});

test("opening an app that is not pinned adds its tab at the end", () => {
  const state = apply(initialShell(PINNED, ["chat"]), { type: "open", app: "bugs" });
  assert.deepEqual(state.tabs, [...PINNED, "bugs"]);
  assert.deepEqual(state.columns, ["chat", "bugs"]);
});

test("opening an open app only focuses it", () => {
  const before = initialShell(PINNED, ["chat", "docs"]);
  const after = apply(before, { type: "open", app: "chat" });
  assert.deepEqual(after.columns, before.columns);
  assert.equal(after.focused, "chat");
});

test("open beside puts the column to the right of its source, and remembers where it came from", () => {
  const state = apply(initialShell(PINNED, ["chat", "mail"]), { type: "open", app: "bugs", beside: "chat" });
  assert.deepEqual(state.columns, ["chat", "bugs", "mail"]);
  assert.deepEqual(state.tabs, ["home", "chat", "bugs", "mail", "docs", "projects", "calls"]);
  assert.deepEqual(state.origins, { bugs: "chat" });
});

test("open beside an app that is not open opens at the end", () => {
  const state = apply(initialShell(PINNED, ["chat"]), { type: "open", app: "docs", beside: "mail" });
  assert.deepEqual(state.columns, ["chat", "docs"]);
  assert.deepEqual(state.origins, {});
});

test("closing a pinned app keeps its tab; closing another removes it", () => {
  const state = apply(initialShell(PINNED, ["chat", "bugs"]), { type: "close", app: "chat" }, { type: "close", app: "bugs" });
  assert.deepEqual(state.tabs, PINNED);
  assert.deepEqual(state.columns, []);
  assert.equal(state.focused, null);
});

test("closing the focused app focuses the column that takes its place, or the one before", () => {
  const start = initialShell(PINNED, ["chat", "mail", "docs"]);
  assert.equal(apply(start, { type: "focus", app: "mail" }, { type: "close", app: "mail" }).focused, "docs");
  assert.equal(apply(start, { type: "close", app: "docs" }).focused, "mail");
  assert.equal(apply(start, { type: "focus", app: "chat" }, { type: "close", app: "mail" }).focused, "chat");
});

test("closing an app forgets the origins that name it", () => {
  const state = apply(
    initialShell(PINNED, ["chat"]),
    { type: "open", app: "docs", beside: "chat" },
    { type: "open", app: "bugs", beside: "docs" },
    { type: "close", app: "docs" },
  );
  assert.deepEqual(state.origins, {});
});

test("focusing an app that is not open opens it", () => {
  const state = apply(initialShell(PINNED, ["chat"]), { type: "focus", app: "calls" });
  assert.deepEqual(state.columns, ["chat", "calls"]);
  assert.equal(state.focused, "calls");
});

test("dragging a tab reorders the bar, and an open app's column has as many open apps before it as its tab", () => {
  const start = initialShell(PINNED, ["chat", "docs", "mail"]);
  const moved = apply(start, { type: "moveTab", app: "mail", before: "projects" });
  assert.deepEqual(moved.tabs, ["home", "chat", "docs", "mail", "projects", "calls"]);
  assert.deepEqual(moved.columns, ["chat", "docs", "mail"]);

  const first = apply(start, { type: "moveTab", app: "docs", before: "home" });
  assert.deepEqual(first.tabs, ["docs", "home", "chat", "mail", "projects", "calls"]);
  assert.deepEqual(first.columns, ["docs", "chat", "mail"]);

  const last = apply(start, { type: "moveTab", app: "chat", before: null });
  assert.deepEqual(last.tabs, ["home", "mail", "docs", "projects", "calls", "chat"]);
  assert.deepEqual(last.columns, ["docs", "mail", "chat"]);

  // Chat dragged after docs has two open apps before it in the bar, so it is the third column.
  const middle = apply(start, { type: "moveTab", app: "chat", before: "projects" });
  assert.deepEqual(middle.tabs, ["home", "mail", "docs", "chat", "projects", "calls"]);
  assert.deepEqual(middle.columns, ["docs", "mail", "chat"]);
});

test("dragging a closed tab leaves the columns alone", () => {
  const start = initialShell(PINNED, ["chat", "docs"]);
  const moved = apply(start, { type: "moveTab", app: "calls", before: "home" });
  assert.deepEqual(moved.tabs, ["calls", "home", "chat", "mail", "docs", "projects"]);
  assert.deepEqual(moved.columns, start.columns);
});

test("moving a tab that is not there, or before itself, changes nothing", () => {
  const start = initialShell(PINNED, ["chat"]);
  assert.equal(apply(start, { type: "moveTab", app: "nope", before: null }), start);
  assert.equal(apply(start, { type: "moveTab", app: "chat", before: "chat" }), start);
  assert.equal(apply(start, { type: "moveTab", app: "chat", before: "nope" }), start);
});

test("columns: floor(width ÷ 440), at most 4, at least 1 (spec 9.6)", () => {
  assert.equal(columnsThatFit(1440), 3);
  assert.equal(columnsThatFit(1024), 2);
  assert.equal(columnsThatFit(879), 1);
  assert.equal(columnsThatFit(880), 2);
  assert.equal(columnsThatFit(3000), 4);
  assert.equal(columnsThatFit(300), 1);
});

test("the visible columns move as little as needed to show the focused one", () => {
  assert.equal(firstVisible(5, 3, 0, 1), 0);
  assert.equal(firstVisible(5, 3, 0, 4), 2);
  assert.equal(firstVisible(5, 3, 2, 0), 0);
  assert.equal(firstVisible(5, 3, 2, 3), 2);
  assert.equal(firstVisible(2, 3, 1, 1), 0);
  assert.equal(firstVisible(5, 3, 9, -1), 2);
});

test("a tab dropped after another moves before the one that follows it, or to the end", () => {
  const tabs = ["home", "chat", "mail", "docs"];
  assert.deepEqual(dropMove(tabs, "home", "mail", "before"), { type: "moveTab", app: "home", before: "mail" });
  assert.deepEqual(dropMove(tabs, "home", "mail", "after"), { type: "moveTab", app: "home", before: "docs" });
  assert.deepEqual(dropMove(tabs, "home", "docs", "after"), { type: "moveTab", app: "home", before: null });
  assert.deepEqual(dropMove(tabs, "mail", "chat", "after"), { type: "moveTab", app: "mail", before: "docs" });
  const moved = shellReducer(initialShell(tabs), dropMove(tabs, "mail", "chat", "after"));
  assert.deepEqual(moved.tabs, ["home", "chat", "mail", "docs"]);
  assert.deepEqual(shellReducer(initialShell(tabs), dropMove(tabs, "home", "docs", "after")).tabs, ["chat", "mail", "docs", "home"]);
});

test("the layout follows the window's size, not the device's name (decision 0123)", () => {
  // An iPhone, and the iPhone Duo closed, and open and upright: one pane.
  assert.equal(layoutFor("iphone", 402, 874), "iphone");
  assert.equal(layoutFor("iphone", 466, 678), "iphone");
  assert.equal(layoutFor("iphone", 669, 951), "iphone");
  // The Duo open and sideways: the iPad's layout.
  assert.equal(layoutFor("iphone", 951, 669), "ipad");
  // An ordinary iPhone sideways is wide, but too short for it.
  assert.equal(layoutFor("iphone", 874, 402), "iphone");
  assert.equal(layoutFor("iphone", 956, 440), "iphone");
  // An iPad: upright, on its side, and in half or a third of its screen.
  assert.equal(layoutFor("ipad", 744, 1133), "ipad");
  assert.equal(layoutFor("ipad", 820, 1180), "ipad");
  assert.equal(layoutFor("ipad", 1180, 820), "ipad");
  assert.equal(layoutFor("ipad", 590, 820), "iphone");
  assert.equal(layoutFor("ipad", 699, 820), "iphone");
  assert.equal(layoutFor("ipad", 700, 820), "ipad");
  // A Mac window is never compact, and nothing is decided before the window is measured.
  assert.equal(layoutFor("mac", 500, 300), "mac");
  assert.equal(layoutFor("ipad", 0, 0), "ipad");
  assert.equal(layoutFor("iphone", 0, 0), "iphone");
});
