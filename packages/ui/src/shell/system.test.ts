import assert from "node:assert/strict";
import { test } from "node:test";

import { initialShell, shellReducer } from "./model.ts";
import { systemTabs } from "./system.ts";
import type { ShellApp } from "./types.ts";

// The shell reads an app's id and name; its icon is drawn only by the page's own bar.
const app = (id: string, name: string): ShellApp => ({ id, name, color: "slate" }) as ShellApp;
const apps = [app("home", "Home"), app("chat", "Chat"), app("mail", "Mail"), app("search", "Search")];

void test("the system's tabs are the apps kept in the bar, in its order, each with what is unread", () => {
  const state = initialShell(["home", "chat", "mail"], ["home"]);
  assert.deepEqual(systemTabs(apps, state, { chat: 5 }, null), {
    tabs: [
      { id: "home", title: "Home", count: null },
      { id: "chat", title: "Chat", count: 5 },
      { id: "mail", title: "Mail", count: null },
    ],
    front: "home",
  });
});

void test("an app that is only open is no tab, and shows under the tab that was in front", () => {
  let state = initialShell(["home", "chat"], ["chat"]);
  state = shellReducer(state, { type: "open", app: "search" });
  const tabs = systemTabs(apps, state, undefined, "chat");
  assert.deepEqual(tabs.tabs.map((t) => t.id), ["home", "chat"]);
  assert.equal(tabs.front, "chat");
  // With no tab known to have been in front, the system's own choice stands.
  assert.equal(systemTabs(apps, state, undefined, null).front, null);
  // Nor is a tab that has since gone.
  assert.equal(systemTabs(apps, state, undefined, "mail").front, null);
});

void test("an app the shell does not know has no tab", () => {
  const state = initialShell(["home", "calendar", "chat"], ["home"]);
  assert.deepEqual(systemTabs(apps, state, undefined, null).tabs.map((t) => t.id), ["home", "chat"]);
});

void test("a tab dragged in the Mac's bar is in that order here too", () => {
  let state = initialShell(["home", "chat", "mail"], ["home"]);
  state = shellReducer(state, { type: "moveTab", app: "mail", before: "home" });
  assert.deepEqual(systemTabs(apps, state, undefined, null).tabs.map((t) => t.id), ["mail", "home", "chat"]);
});

void test("with nothing open there is no tab in front", () => {
  const state = initialShell(["home", "chat"]);
  assert.equal(systemTabs(apps, state, undefined, null).front, null);
});
