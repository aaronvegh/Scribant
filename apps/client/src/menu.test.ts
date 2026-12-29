import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import type { MenuEntry } from "@scribant/bridge";
import { makeBundles, type Message, type MessageArgs } from "@scribant/ui/strings";

import { mainMenu, menuAction, menuBar, stepApp, type AppCommands, type MenuInput } from "./menu.ts";

const [english] = makeBundles(["en"], { en: [readFileSync(new URL("../locales/en/app.ftl", import.meta.url), "utf8")] }, (e) => {
  throw e;
});

function t(message: string | Message, args?: MessageArgs): string {
  const id = typeof message === "string" ? message : message.id;
  assert.ok(english);
  const found = english.getMessage(id);
  assert.ok(found?.value, `no message ${id}`);
  return english.formatPattern(found.value, (typeof message === "string" ? args : message.args) ?? null);
}

const input: MenuInput = {
  apps: [
    { id: "chat", name: "Chat" },
    { id: "mail", name: "Mail" },
    { id: "docs", name: "Docs" },
  ],
  columns: ["chat", "docs"],
  focused: "docs",
  mode: "split",
  orgs: [
    { id: "a", name: "Acme" },
    { id: "b", name: "Beta" },
  ],
  currentOrg: "b",
  commands: null,
  canGoTo: true,
};

function menu(bar: ReturnType<typeof menuBar>, label: string): readonly MenuEntry[] {
  const found = bar.menus.find((m) => m.label === label);
  assert.ok(found, `no ${label} menu`);
  return found.entries;
}

function items(entries: readonly MenuEntry[]): [string, string, string | null, boolean, boolean | null][] {
  return entries.flatMap((e) => (e.kind === "item" ? [[e.id, e.label, e.shortcut, e.enabled, e.checked]] : []));
}

test("the bar has the Mac's menus in their order, with the Window menu marked", () => {
  const bar = menuBar(input, t);
  assert.deepEqual(
    bar.menus.map((m) => m.label),
    ["Scribant", "File", "Edit", "View", "Apps", "Window"],
  );
  assert.deepEqual(
    bar.menus.filter((m) => m.windowMenu).map((m) => m.label),
    ["Window"],
  );
  assert.deepEqual(items(menu(bar, "Scribant")), [
    ["check-updates", "Check for Updates…", null, true, null],
    ["settings", "Settings…", "Meta+,", true, null],
  ]);
});

test("apps are numbered ⌘1 on in bar order, with the focused one checked", () => {
  const bar = menuBar(input, t);
  assert.deepEqual(items(menu(bar, "Apps")), [
    ["go-to", "Go To…", "Meta+K", true, null],
    ["app:chat", "Chat", "Meta+1", true, false],
    ["app:mail", "Mail", "Meta+2", true, false],
    ["app:docs", "Docs", "Meta+3", true, true],
    ["previous-app", "Previous App", "Shift+Meta+[", true, null],
    ["next-app", "Next App", "Shift+Meta+]", true, null],
  ]);
  const many = { ...input, apps: Array.from({ length: 11 }, (_, i) => ({ id: `a${i}`, name: `App ${i}` })) };
  assert.equal(items(menu(menuBar(many, t), "Apps"))[10]?.[2], null, "only nine have a digit, after Go To…");
});

test("with no apps the Apps menu says so, and stepping is off", () => {
  const bar = menuBar({ ...input, apps: [], columns: [], focused: null }, t);
  assert.deepEqual(items(menu(bar, "Apps")), [
    ["go-to", "Go To…", "Meta+K", true, null],
    ["no-apps", "No Apps Installed", null, false, null],
    ["previous-app", "Previous App", "Shift+Meta+[", false, null],
    ["next-app", "Next App", "Shift+Meta+]", false, null],
  ]);
});

test("⌘K, Go To…, opens the quick switcher, and is off until an org is showing", () => {
  assert.deepEqual(menuAction("go-to"), { kind: "goTo" });
  assert.deepEqual(items(menu(menuBar({ ...input, orgs: [], currentOrg: null, canGoTo: false }, t), "Apps"))[0], ["go-to", "Go To…", "Meta+K", false, null]);
});

test("⌘W closes the focused app by name, or the window with none", () => {
  assert.deepEqual(items(menu(menuBar(input, t), "File")).at(-1), ["close", "Close Docs", "Meta+W", true, null]);
  assert.deepEqual(items(menu(menuBar({ ...input, focused: null }, t), "File")).at(-1), ["close", "Close Window", "Meta+W", true, null]);
});

test("orgs are a submenu under File with ⌃⌘ digits and the current one checked; none, no submenu", () => {
  const file = menu(menuBar(input, t), "File");
  const orgs = file.find((e) => e.kind === "submenu");
  assert.ok(orgs?.kind === "submenu");
  assert.equal(orgs.label, "Organisations");
  assert.deepEqual(items(orgs.entries), [
    ["org:a", "Acme", "Control+Meta+1", true, false],
    ["org:b", "Beta", "Control+Meta+2", true, true],
  ]);
  assert.ok(!menu(menuBar({ ...input, orgs: [] }, t), "File").some((e) => e.kind === "submenu"));
});

test("the layout items are checked by the mode", () => {
  assert.deepEqual(items(menu(menuBar(input, t), "View")), [
    ["mode-focus", "Focus", "Alt+Meta+1", true, false],
    ["mode-split", "Split", "Alt+Meta+2", true, true],
  ]);
});

test("every id the bar gives is read back as its action", () => {
  const ids = menuBar(input, t).menus.flatMap((m) =>
    m.entries.flatMap((e) => (e.kind === "item" ? [e.id] : e.kind === "submenu" ? items(e.entries).map(([id]) => id) : [])),
  );
  for (const id of ids) {
    assert.ok(menuAction(id) !== null || id === "no-apps", id);
  }
  assert.deepEqual(menuAction("app:docs"), { kind: "app", id: "docs" });
  assert.deepEqual(menuAction("org:b"), { kind: "org", id: "b" });
  assert.equal(menuAction("app:"), null);
  assert.equal(menuAction("something"), null);
});

test("stepping between open apps wraps round", () => {
  assert.equal(stepApp(["a", "b", "c"], "c", 1), "a");
  assert.equal(stepApp(["a", "b", "c"], "a", -1), "c");
  assert.equal(stepApp(["a", "b", "c"], null, -1), "c");
  assert.equal(stepApp(["a"], "a", 1), null);
});

test("the focused app's commands lead the File menu and get a menu of its own after View", () => {
  const run = (): void => {};
  const commands: AppCommands = {
    file: [{ id: "new", label: "New Message", shortcut: "Meta+N", enabled: true, run }],
    menu: {
      label: "Message",
      items: [
        { id: "reply", label: "Reply", shortcut: "Meta+R", enabled: false, run },
        null,
        { id: "forward", label: "Forward", shortcut: "Shift+Meta+F", enabled: false, run },
      ],
    },
  };
  const bar = menuBar({ ...input, commands }, t);
  assert.deepEqual(
    bar.menus.map((m) => m.label),
    ["Scribant", "File", "Edit", "View", "Message", "Apps", "Window"],
  );
  const file = menu(bar, "File");
  assert.deepEqual(items(file)[0], ["cmd:new", "New Message", "Meta+N", true, null]);
  assert.equal(file[1]?.kind, "separator");
  assert.deepEqual(
    menu(bar, "Message").map((e) => (e.kind === "item" ? e.id : e.kind)),
    ["cmd:reply", "separator", "cmd:forward"],
  );
  assert.deepEqual(menuAction("cmd:reply"), { kind: "command", id: "reply" });
  assert.equal(menuAction("cmd:"), null);
});

test("on iOS the page gives the system's menu bar Settings, File's additions and its own menus, with the Mac's ids and shortcuts", () => {
  const run = (): void => {};
  const commands: AppCommands = {
    file: [{ id: "new", label: "New Message", shortcut: "Meta+N", enabled: true, run }],
    menu: {
      label: "Message",
      items: [
        { id: "reply", label: "Reply", shortcut: "Meta+R", enabled: false, run },
        null,
        { id: "forward", label: "Forward", shortcut: "Shift+Meta+F", enabled: true, run },
      ],
    },
  };
  const bar = mainMenu({ ...input, commands }, t);
  assert.deepEqual(
    bar.parts.map((p) => [p.place, p.title]),
    [
      ["app", ""],
      ["file", ""],
      ["own", "Message"],
      ["own", "Apps"],
    ],
  );
  const [app, file, message, apps] = bar.parts;
  assert.deepEqual(app?.items.map((i) => [i.id, i.shortcut]), [["settings", "Meta+,"]]);
  assert.deepEqual(file?.items.map((i) => [i.id, i.group]), [
    ["cmd:new", "app"],
    ["add-org", "orgs"],
    ["orgs", "orgs"],
  ]);
  assert.deepEqual(file?.items[2]?.items.map((i) => [i.id, i.shortcut, i.checked]), [
    ["org:a", "Control+Meta+1", false],
    ["org:b", "Control+Meta+2", true],
  ]);
  // The app's line between Reply and Forward is a line between groups.
  assert.deepEqual(message?.items.map((i) => [i.id, i.group, i.enabled]), [
    ["cmd:reply", "g0", false],
    ["cmd:forward", "g1", true],
  ]);
  assert.deepEqual(apps?.items.map((i) => [i.id, i.shortcut, i.checked]), [
    ["go-to", "Meta+K", false],
    ["app:chat", "Meta+1", false],
    ["app:mail", "Meta+2", false],
    ["app:docs", "Meta+3", true],
    ["previous-app", "Shift+Meta+[", false],
    ["next-app", "Shift+Meta+]", false],
  ]);
  // Only Go To acts in the list column, which the shell brings out for it.
  assert.deepEqual(bar.parts.flatMap((p) => p.items.flatMap((i) => [i, ...i.items])).filter((i) => i.inList).map((i) => i.id), ["go-to"]);
  // Every id comes back as the Mac's action; there is no Close, Focus, Split or update check.
  const ids = bar.parts.flatMap((p) => p.items.flatMap((i) => [i, ...i.items])).map((i) => i.id);
  for (const id of ids.filter((id) => id !== "orgs")) assert.notEqual(menuAction(id), null, id);
  for (const gone of ["close", "mode-focus", "mode-split", "check-updates"]) assert.ok(!ids.includes(gone), gone);
});

test("on iOS stepping goes round the tabs, and with one tab is off", () => {
  const bar = mainMenu({ ...input, apps: [{ id: "home", name: "Home" }], commands: null }, t);
  const apps = bar.parts.at(-1)?.items ?? [];
  assert.deepEqual(apps.filter((i) => i.group === "step").map((i) => i.enabled), [false, false]);
  assert.deepEqual(bar.parts.map((p) => p.place), ["app", "file", "own"]);
  assert.equal(stepApp(["home", "chat", "mail"], "mail", 1), "home");
});
