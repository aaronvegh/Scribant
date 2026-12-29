import assert from "node:assert/strict";
import { test } from "node:test";

import type {
  ShellCover,
  ShellEvent,
  ShellGeometry,
  ShellStack,
  ShellTabs,
  ShellTint,
  ShellGoTo,
  ShellMainMenu,
  ShellMenu,
  ShellUndo,
  ShellShareFile,
} from "@scribant/bridge";
import type { PressMenuItem, SwitcherRow, SwitcherRows } from "@scribant/ui";
import { Pencil, Trash2, SmilePlus, Sparkles } from "lucide-react";
import { builtInFamilies, defaultFamily } from "@scribant/tokens";

import {
  hexColour,
  iosChrome,
  MAX_LEVELS,
  MAX_OVERFLOW,
  MAX_TITLE,
  safeId,
  shellDrawn,
  shellStack,
  shellTabs,
  tintOf,
  title,
  type ShellBridge,
  shellMenu,
  MAX_MENU,
  MAX_GO_TO_ROWS,
  shellGoTo,
  type GoToShown,
} from "./chrome.ts";

// Colours for the tests: a theme's own accent, as the tokens write it, and ones written wrongly.
// (They are put together here because a colour written out in the app's code is a fault that
// `scripts/ui-tokens-only.mjs` looks for, and these are not the app's colours.)
const accent = defaultFamily.light.tokens.accent;
const hex = (digits: string): string => `#${digits}`;
const css = (name: string, parts: string): string => `${name}(${parts})`;

void test("tabs are put in the contract's words, each with its app's symbol", () => {
  const tabs = shellTabs({
    tabs: [
      { id: "home", title: "Home", count: null },
      { id: "chat", title: "Chat", count: 5 },
      { id: "mail", title: "Mail", count: 0 },
      { id: "hiring", title: "Hiring", count: 2.9 },
    ],
    front: "chat",
  });
  assert.deepEqual(tabs, {
    tabs: [
      { id: "home", title: "Home", symbol: "house.fill", count: null },
      {
        id: "chat",
        title: "Chat",
        symbol: "bubble.left.and.bubble.right.fill",
        count: 5,
      },
      { id: "mail", title: "Mail", symbol: "envelope.fill", count: null },
      {
        id: "hiring",
        title: "Hiring",
        symbol: "square.grid.2x2.fill",
        count: 2,
      },
    ],
    front: "chat",
  });
});

void test("a count is one the gate takes", () => {
  const counted = (count: number | null): number | null =>
    shellTabs({ tabs: [{ id: "chat", title: "Chat", count }], front: null })
      .tabs[0]?.count ?? null;
  assert.equal(counted(-3), null);
  assert.equal(counted(Number.NaN), null);
  assert.equal(counted(Number.POSITIVE_INFINITY), null);
  assert.equal(counted(12_000_000), 999_999);
  assert.equal(counted(7), 7);
});

void test("a tab in front that is not among the tabs is no tab in front", () => {
  const tabs = shellTabs({
    tabs: [{ id: "home", title: "Home", count: null }],
    front: "calendar",
  });
  assert.equal(tabs.front, null);
});

void test("a tab with no name is left out, and is not in front", () => {
  const tabs = shellTabs({
    tabs: [
      { id: "home", title: " \n ", count: null },
      { id: "chat", title: "Chat", count: null },
    ],
    front: "home",
  });
  assert.deepEqual(
    tabs.tabs.map((t) => t.id),
    ["chat"],
  );
  assert.equal(tabs.front, null);
});

void test("a title is one line, without control characters, and cut to the gate's length", () => {
  assert.equal(title("  Release\n0.3\tplan\u0007 "), "Release 0.3 plan");
  const long = "é".repeat(200);
  const cut = title(long);
  assert.equal(Array.from(cut).length, MAX_TITLE);
  assert.ok(cut.endsWith("…"));
  // Counted in characters, as the gate counts: an emoji is one.
  assert.equal(Array.from(title("🎉".repeat(MAX_TITLE))).length, MAX_TITLE);
  assert.equal(title("🎉".repeat(MAX_TITLE)), "🎉".repeat(MAX_TITLE));
});

void test("a stack's levels each have Ask and the person, kept at the bar's end, together; and a task is told", () => {
  const stack = shellStack({
    tab: "chat",
    levels: [
      {
        id: "places",
        title: "Chat",
        items: [
          { id: "ask", title: "Ask" },
          { id: "account", title: "Sam Ortiz" },
        ],
        task: false,
      },
      {
        id: "list.0193a7c2-5b1e-7c3a-9f00-1d2e3f405162",
        title: "#platform-dev",
        items: [],
        task: true,
      },
    ],
    detail: null,
    nothing: "",
    chosen: 0,
    sidebar: "",
  });
  const expected: ShellStack = {
    tab: "chat",
    levels: [
      {
        id: "places",
        title: "Chat",
        subtitle: "",
        items: [
          {
            id: "ask",
            title: "Ask",
            symbol: "sparkles",
            placement: "trailing",
            group: "end",
            priority: "standard",
            pinned: true,
            enabled: true,
          },
          {
            id: "account",
            title: "Sam Ortiz",
            symbol: "person.crop.circle",
            placement: "trailing",
            group: "end",
            priority: "standard",
            pinned: true,
            enabled: true,
          },
        ],
        overflow: [],
        task: false,
      },
      {
        id: "list.0193a7c2-5b1e-7c3a-9f00-1d2e3f405162",
        title: "#platform-dev",
        subtitle: "",
        items: [],
        overflow: [],
        task: true,
      },
    ],
    detail: null,
    nothing: "",
    chosen: 0,
    sidebar: "",
  };
  assert.deepEqual(stack, expected);
});

void test("a document's own items stand together before the rest, Close at the start, and its menu is told in order, once each", () => {
  const stack = shellStack({
    tab: "docs",
    levels: [
      {
        id: "open.d",
        title: "Plan",
        subtitle: "Suggesting\n",
        items: [
          { id: "close", title: "Close Document" },
          { id: "share", title: "Share…" },
          { id: "comments", title: "Show Comments" },
          { id: "versions", title: "Show Versions" },
          { id: "info", title: "Details" },
        ],
        menu: [
          { id: "suggest", title: "Suggest Changes", enabled: true, checked: true },
          { id: "rename", title: "Rename…", enabled: true },
          { id: "duplicate", title: "Duplicate", enabled: false },
          { id: "rename", title: "Rename again", enabled: true },
          { id: "trash", title: "", enabled: true },
        ],
        task: true,
      },
    ],
    detail: null,
    nothing: "",
    chosen: 0,
    sidebar: "",
  });
  const [only] = stack.levels;
  assert.deepEqual(
    only?.items.map((i) => [
      i.id,
      i.symbol,
      i.placement,
      i.group,
      i.priority,
      i.pinned,
    ]),
    [
      ["close", "xmark", "leading", "close", "high", false],
      ["share", "square.and.arrow.up", "trailing", "open", "high", false],
      ["comments", "text.bubble", "trailing", "open", "standard", false],
      [
        "versions",
        "clock.arrow.circlepath",
        "trailing",
        "open",
        "standard",
        false,
      ],
      ["info", "info.circle", "trailing", "open", "high", false],
    ],
  );
  // A command without words is left out, and a second with the same id: the first stands. A
  // switch that is on is ticked, and what is on is said under the title, on one line (decision
  // 0149).
  assert.deepEqual(only?.overflow, [
    { id: "suggest", title: "Suggest Changes", enabled: true, checked: true, items: [] },
    { id: "rename", title: "Rename…", enabled: true, checked: false, items: [] },
    { id: "duplicate", title: "Duplicate", enabled: false, checked: false, items: [] },
  ]);
  assert.equal(only?.subtitle, "Suggesting");
});

void test("a mail conversation's Archive and Delete stand with what acts on it, and its menu's submenus are told within it, counted to the gate's bound", () => {
  const folders = Array.from({ length: 45 }, (_, i) => ({ id: `folder.f${i}`, title: `Folder ${i}`, enabled: true }));
  const stack = shellStack({
    tab: "mail",
    levels: [
      {
        id: "item.c",
        title: "Contract renewal",
        items: [
          { id: "archive", title: "Archive" },
          { id: "delete", title: "Delete" },
        ],
        menu: [
          { id: "forward", title: "Forward", enabled: true },
          { id: "labels", title: "Labels", enabled: true, items: [] },
          { id: "move", title: "Move To", enabled: true, items: [{ id: "forward", title: "Again", enabled: true }, ...folders] },
        ],
        task: true,
      },
    ],
    detail: null,
    nothing: "",
    chosen: 0,
    sidebar: "",
  });
  const [only] = stack.levels;
  assert.deepEqual(
    only?.items.map((i) => [i.id, i.symbol, i.placement, i.group, i.priority]),
    [
      ["archive", "archivebox", "trailing", "open", "high"],
      ["delete", "trash", "trailing", "open", "high"],
    ],
  );
  // An empty submenu goes; a submenu's item with an id already told goes; and the entries stop
  // at the gate's bound, the submenu's counted.
  const [forward, move] = only?.overflow ?? [];
  assert.equal(only?.overflow.length, 2);
  assert.deepEqual(forward, { id: "forward", title: "Forward", enabled: true, checked: false, items: [] });
  assert.equal(move?.id, "move");
  assert.equal(move?.items[0]?.id, "folder.f0");
  assert.equal(1 + 1 + (move?.items.length ?? 0), MAX_OVERFLOW);
});

void test("a level's id is one the gate takes, and a stack is never deeper than it takes", () => {
  assert.equal(safeId("item.a/b c"), "item.a_b_c");
  assert.equal(safeId(""), "_");
  assert.equal(safeId("x".repeat(100)).length, 64);
  const deep = shellStack({
    tab: "docs",
    levels: Array.from({ length: 12 }, (_, i) => ({
      id: `l${i}`,
      title: `Folder ${i}`,
      items: [],
      task: false,
    })),
    detail: null,
    nothing: "",
    chosen: 0,
    sidebar: "",
  });
  assert.equal(deep.levels.length, MAX_LEVELS);
  // The first, and those nearest the front.
  assert.deepEqual(
    deep.levels.map((l) => l.id),
    ["l0", "l5", "l6", "l7", "l8", "l9", "l10", "l11"],
  );
  // Two ids that come out the same: the first is kept.
  assert.deepEqual(
    shellStack({
      tab: "docs",
      levels: [
        { id: "a b", title: "A", items: [], task: false },
        { id: "a_b", title: "B", items: [], task: false },
      ],
      detail: null,
      nothing: "",
      chosen: 0,
      sidebar: "",
    }).levels.map((l) => l.title),
    ["A"],
  );
});

void test("in two columns the detail column starts at the same level after a deep stack is cut, and the detail page says what it drew", () => {
  const level = (
    i: number,
  ): { id: string; title: string; items: never[]; task: boolean } => ({
    id: `l${i}`,
    title: `L${i}`,
    items: [],
    task: i === 11,
  });
  const levels = Array.from({ length: 12 }, (_, i) => level(i));
  const two = shellStack({
    tab: "docs",
    levels,
    detail: 11,
    nothing: "Nothing chosen",
    chosen: 0,
    sidebar: "",
  });
  assert.equal(two.levels[two.detail ?? -1]?.id, "l11");
  assert.equal(two.nothing, "Nothing chosen");
  // Nothing chosen: the detail column starts past every level kept.
  assert.equal(
    shellStack({
      tab: "docs",
      levels: levels.slice(0, 11),
      detail: 11,
      nothing: "",
      chosen: 0,
      sidebar: "",
    }).detail,
    MAX_LEVELS,
  );
  assert.equal(
    shellStack({
      tab: "docs",
      levels: levels.slice(0, 3),
      detail: 3,
      nothing: "",
      chosen: 0,
      sidebar: "",
    }).detail,
    3,
  );
  assert.deepEqual(
    shellDrawn({
      tab: "mail",
      levels: [level(1), level(2)],
      detail: null,
      nothing: "",
      chosen: 0,
      sidebar: "",
    }),
    { tab: "mail", levels: ["l1", "l2"] },
  );
});

/** A bridge that keeps what it is sent, and lets a test speak as the system. */
function fakeBridge(): {
  bridge: ShellBridge;
  sent: {
    tabs: ShellTabs[];
    stacks: ShellStack[];
    covers: ShellCover[];
    tints: ShellTint[];
    menus: ShellMenu[];
    mainMenus: ShellMainMenu[];
    goTos: ShellGoTo[];
    holds: boolean[];
    undos: ShellUndo[];
    shares: ShellShareFile[];
  };
  say: (event: ShellEvent) => void;
  fail: (error: Error) => void;
} {
  const sent = {
    tabs: [] as ShellTabs[],
    stacks: [] as ShellStack[],
    covers: [] as ShellCover[],
    tints: [] as ShellTint[],
    menus: [] as ShellMenu[],
    mainMenus: [] as ShellMainMenu[],
    goTos: [] as ShellGoTo[],
    holds: [] as boolean[],
    undos: [] as ShellUndo[],
    shares: [] as ShellShareFile[],
  };
  let handler: ((event: ShellEvent) => void) | null = null;
  let failure: Error | null = null;
  const answer = (): Promise<null> =>
    failure === null ? Promise.resolve(null) : Promise.reject(failure);
  return {
    sent,
    say: (event) => handler?.(event),
    fail: (error) => {
      failure = error;
    },
    bridge: {
      shellSetTabs: (tabs) => {
        sent.tabs.push(tabs);
        return answer();
      },
      shellSetStack: (stack) => {
        sent.stacks.push(stack);
        return answer();
      },
      shellCover: (cover) => {
        sent.covers.push(cover);
        return answer();
      },
      shellSetTint: (tint) => {
        sent.tints.push(tint);
        return answer();
      },
      shellWatch: (h) => {
        handler = h;
        return answer();
      },
      shellMenu: (menu) => {
        sent.menus.push(menu);
        return answer();
      },
      shellMainMenu: (menu) => {
        sent.mainMenus.push(menu);
        return answer();
      },
      shellGoTo: (goTo) => {
        sent.goTos.push(goTo);
        return answer();
      },
      shellHoldSwipe: (hold) => {
        sent.holds.push(hold.held);
        return answer();
      },
      shellSetUndo: (undo) => {
        sent.undos.push(undo);
        return answer();
      },
      shellShareFile: (share) => {
        sent.shares.push(share);
        return answer();
      },
    },
  };
}

const closedDuo: ShellGeometry = {
  width: 466,
  height: 678,
  safeTop: 0,
  safeRight: 84,
  safeBottom: 21,
  safeLeft: 0,
  barEdge: "trailing",
  horizontal: "compact",
  vertical: "regular",
  regions: [],
  device: "phone",
  columns: 1,
};

void test("the stack counts the choices in the list as the gate takes them, and names the sidebar button in one line", () => {
  const stack = (chosen: number, sidebar = "Show Sidebar") =>
    shellStack({
      tab: "chat",
      levels: [],
      detail: null,
      nothing: "",
      chosen,
      sidebar,
    });
  assert.equal(stack(3).chosen, 3);
  assert.equal(stack(2 ** 32 + 5).chosen, 5);
  assert.equal(stack(-1).chosen, 0);
  assert.equal(stack(1.5).chosen, 0);
  assert.equal(stack(Number.NaN).chosen, 0);
  assert.equal(stack(0).sidebar, "Show Sidebar");
  assert.equal(stack(0, "Show\nSidebar").sidebar.includes("\n"), false);
});

void test("what the system says reaches whoever listens, until they stop", () => {
  const { bridge, say } = fakeBridge();
  const chrome = iosChrome(bridge, () => assert.fail("nothing fails here"));
  const tabs: string[] = [];
  const items: string[] = [];
  const backs: [string, number][] = [];
  const peeks: [string, number | null][] = [];
  const stopTabs = chrome.onTab((id) => tabs.push(id));
  chrome.onItem((id) => items.push(id));
  chrome.onBack((tab, depth) => backs.push([tab, depth]));
  chrome.onPeek((tab, depth) => peeks.push([tab, depth]));
  say({ kind: "tab", id: "mail" });
  say({ kind: "item", id: "ask" });
  say({ kind: "peek", tab: "mail", depth: 1 });
  say({ kind: "peek", tab: "mail", depth: null });
  say({ kind: "back", tab: "mail", depth: 1 });
  stopTabs();
  say({ kind: "tab", id: "docs" });
  assert.deepEqual(tabs, ["mail"]);
  assert.deepEqual(items, ["ask"]);
  assert.deepEqual(backs, [["mail", 1]]);
  assert.deepEqual(peeks, [["mail", 1], ["mail", null]]);
});

void test("someone who asks for the surroundings late is told the latest at once", () => {
  const { bridge, say } = fakeBridge();
  const chrome = iosChrome(bridge, () => assert.fail("nothing fails here"));
  say({ kind: "geometry", geometry: closedDuo });
  const heard: ShellGeometry[] = [];
  chrome.onGeometry((geometry) => heard.push(geometry));
  assert.deepEqual(heard, [closedDuo]);
  say({
    kind: "geometry",
    geometry: { ...closedDuo, barEdge: "none", safeRight: 0 },
  });
  assert.equal(heard.length, 2);
  assert.equal(heard[1]?.barEdge, "none");
});

void test("what the shell says is sent in the contract's words", async () => {
  const { bridge, sent } = fakeBridge();
  const chrome = iosChrome(bridge, () => assert.fail("nothing fails here"));
  chrome.tabs({
    tabs: [{ id: "home", title: "Home", count: null }],
    front: "home",
  });
  chrome.stack({
    tab: "home",
    levels: [
      { id: "app.home", title: "Good morning, Sam", items: [], task: false },
    ],
    detail: null,
    nothing: "",
    chosen: 0,
    sidebar: "",
  });
  // A stack with no levels is not one the system takes, and is not sent.
  chrome.stack({
    tab: "home",
    levels: [],
    detail: null,
    nothing: "",
    chosen: 0,
    sidebar: "",
  });
  await chrome.cover("home");
  chrome.tint({
    accent: accent.toLowerCase(),
    ground: hex("ffffff"),
    sidebar: hex("d7e3e8"),
    dark: false,
  });
  assert.equal(sent.tabs[0]?.tabs[0]?.symbol, "house.fill");
  assert.equal(sent.stacks.length, 1);
  assert.equal(sent.stacks[0]?.levels[0]?.title, "Good morning, Sam");
  assert.deepEqual(sent.covers, [{ tab: "home" }]);
  assert.deepEqual(sent.tints, [
    {
      accent: accent.toLowerCase(),
      ground: hex("ffffff"),
      sidebar: hex("d7e3e8"),
      dark: false,
    },
  ]);
});

void test("a message the system refuses is reported, and the shell carries on", async () => {
  const { bridge, fail } = fakeBridge();
  fail(new Error("too many tabs"));
  const failures: unknown[] = [];
  const chrome = iosChrome(bridge, (error) => failures.push(error));
  chrome.tabs({ tabs: [], front: null });
  // A cover refused settles all the same, so the page goes on to show the next level.
  await chrome.cover("chat");
  await new Promise((done) => setTimeout(done, 0));
  // The watch, the tabs and the cover were refused.
  assert.equal(failures.length, 3);
});

void test("a token's colour becomes the tint's six hex digits", () => {
  assert.match(accent, /^#[0-9A-Fa-f]{6}$/);
  assert.equal(hexColour(` ${accent.toUpperCase()} `), accent.toLowerCase());
  assert.equal(hexColour(hex("abc")), hex("aabbcc"));
  assert.equal(hexColour(css("rgb", "15 118 110")), null);
  assert.equal(hexColour(hex("0f766eff")), null);
  assert.equal(hexColour(hex("0f766g")), null);
  assert.equal(hexColour(""), null);
});

void test("the tint is the theme's own accent, or the one chosen in its place, with the mode", () => {
  const theme = defaultFamily.dark;
  const own = theme.tokens.accent.toLowerCase();
  const screen = {
    ground: theme.tokens.tile.toLowerCase(),
    sidebar: theme.tokens.workspace.toLowerCase(),
  };
  assert.deepEqual(tintOf({ accent: null, theme }), {
    accent: own,
    ...screen,
    dark: true,
  });
  // Another accent, as this theme's dark mode tunes it.
  const other = Object.entries(theme.accents).find(
    ([, tokens]) => tokens !== null,
  );
  assert.ok(other !== undefined && other[1] !== null);
  assert.deepEqual(tintOf({ accent: other[0], theme }), {
    accent: other[1].accent.toLowerCase(),
    ...screen,
    dark: true,
  });
  // The theme's own accent chosen by name is the theme's own.
  assert.deepEqual(tintOf({ accent: theme.accent, theme }), {
    accent: own,
    ...screen,
    dark: true,
  });
  const light = defaultFamily.light.tokens;
  assert.deepEqual(tintOf({ accent: null, theme: defaultFamily.light }), {
    accent: light.accent.toLowerCase(),
    ground: light.tile.toLowerCase(),
    sidebar: light.workspace.toLowerCase(),
    dark: false,
  });
  // A colour the bars cannot take is no tint, and the bars keep the one they have.
  assert.equal(
    tintOf({
      accent: null,
      theme: {
        scheme: "dark",
        tokens: {
          accent: css("oklch", "60% 0.1 180"),
          tile: light.tile,
          workspace: light.workspace,
        },
        accents: {},
      },
    }),
    null,
  );
  assert.equal(
    tintOf({
      accent: null,
      theme: {
        scheme: "dark",
        tokens: {
          accent: light.accent,
          tile: css("oklch", "99% 0 0"),
          workspace: light.workspace,
        },
        accents: {},
      },
    }),
    null,
  );
});

void test("every theme's screen colours are ones the bars can take", () => {
  for (const family of builtInFamilies) {
    for (const theme of [family.light, family.dark]) {
      assert.notEqual(tintOf({ accent: null, theme }), null, theme.name);
    }
  }
});

const action = (id: string, title: string, items: PressMenuItem[] = []): PressMenuItem => ({
  id,
  title,
  icon: null,
  group: "g0",
  danger: false,
  enabled: true,
  items,
});

void test("a press's menu is put in the gate's words: symbols for the icons the system has, and none for others", () => {
  const menu = shellMenu({
    at: { x: 0, y: 40.5, width: 402, height: 64 },
    strip: [
      { id: "r0", title: "React with 👍", emoji: "👍", icon: null, chosen: true },
      { id: "r1", title: "Add Reaction", emoji: null, icon: SmilePlus, chosen: false },
      // An icon the system has no symbol for is left out of the strip, which shows only pictures.
      { id: "r2", title: "Ask", emoji: null, icon: Sparkles, chosen: false },
      { id: "r3", title: "Line", emoji: "👍\n", icon: null, chosen: false },
    ],
    items: [
      { ...action("m0", "Edit"), icon: Pencil },
      { ...action("m1", "Ask"), icon: Sparkles },
      { ...action("m2", "Delete"), icon: Trash2, danger: true, group: "g1" },
    ],
  });
  assert.deepEqual(
    menu.strip.map((s) => [s.id, s.emoji, s.symbol, s.chosen]),
    [
      ["r0", "👍", null, true],
      ["r1", "", "face.smiling", false],
    ],
  );
  assert.deepEqual(
    menu.items.map((i) => [i.id, i.symbol, i.group, i.danger]),
    [
      ["m0", "pencil", "g0", false],
      ["m1", null, "g0", false],
      ["m2", "trash", "g1", true],
    ],
  );
});

void test("a press's menu keeps within the gate's bounds: forty actions, one level of submenus, and some area", () => {
  const many = Array.from({ length: 50 }, (_, i) => action(`m${String(i)}`, "Do"));
  assert.equal(shellMenu({ at: { x: 0, y: 0, width: 1, height: 1 }, strip: [], items: many }).items.length, MAX_MENU);
  const deep = shellMenu({
    at: { x: 0, y: 0, width: 1, height: 1 },
    strip: [],
    items: [action("s", "Move", [action("a", "Inbox"), action("t", "Deeper", [action("b", "Here")])]), action("e", "Empty", [action("x", "", [])])],
  });
  assert.deepEqual(
    deep.items.map((i) => [i.id, i.items.map((j) => j.id)]),
    [["s", ["a"]]],
  );
  const flat = shellMenu({ at: { x: 0, y: 0, width: 0, height: 10 }, strip: [], items: [action("m0", "Edit")] });
  assert.deepEqual(flat.items, []);
  assert.deepEqual(shellMenu({ at: { x: Number.NaN, y: 0, width: 1, height: 1 }, strip: [], items: [action("m0", "Edit")] }).items, []);
});

void test("what the person chooses from the system's menu reaches the menu that was given last", async () => {
  const fake = fakeBridge();
  const chrome = iosChrome(fake.bridge, () => {});
  const chose: string[] = [];
  chrome.press.arm({ at: { x: 0, y: 0, width: 10, height: 10 }, strip: [], items: [action("m0", "Edit")] }, (id) => chose.push(`first ${id}`));
  chrome.press.arm({ at: { x: 0, y: 20, width: 10, height: 10 }, strip: [], items: [action("m0", "Edit")] }, (id) => chose.push(`second ${id}`));
  fake.say({ kind: "menu", id: "m0" });
  chrome.press.arm(null, () => {});
  fake.say({ kind: "menu", id: "m0" });
  await Promise.resolve();
  assert.deepEqual(chose, ["second m0"]);
  assert.equal(fake.sent.menus.length, 3);
  assert.deepEqual(fake.sent.menus[2]?.items, []);
});

void test("the menu bar is given to the system, and its commands reach the main page's handlers until they stop", () => {
  const fake = fakeBridge();
  const chrome = iosChrome(fake.bridge, () => {});
  const bar: ShellMainMenu = { parts: [{ place: "own", title: "Apps", items: [] }] };
  chrome.mainMenu(bar);
  assert.deepEqual(fake.sent.mainMenus, [bar]);
  const chose: string[] = [];
  const stop = chrome.onCommand((id) => chose.push(id));
  fake.say({ kind: "command", id: "app:chat" });
  // A command is not a context menu's choice, nor the reverse.
  fake.say({ kind: "menu", id: "app:mail" });
  stop();
  fake.say({ kind: "command", id: "go-to" });
  assert.deepEqual(chose, ["app:chat"]);
});

const match = (id: string, name: string, place: string | null = null): SwitcherRow => ({
  key: `container:${id}`,
  title: name,
  place,
  icon: "channel",
  kind: "item",
  item: { kind: "container", id, name, typeName: null, parent: null },
});
const searchAll: SwitcherRow = { key: "search-all", title: "Search everything for “pla”", place: null, icon: "search", kind: "all", text: "pla" };
const goToOf = (rows: SwitcherRows): GoToShown => ({ text: "pla", label: "Go to or search", placeholder: "Go to a conversation, person or search", rows });

void test("Go To is given to the system with the gate's ids, and what the person does there comes back by the rows' keys", () => {
  const fake = fakeBridge();
  const chrome = iosChrome(fake.bridge, () => {});
  // A key the gate would not take as an id is known by its place in the list.
  const odd: SwitcherRow = { ...match("x", "Odd"), key: "container:a b" };
  chrome.goTo(goToOf({ sections: [{ heading: null, rows: [match("c1", "#platform-dev", "Engineering"), odd] }, { heading: null, rows: [searchAll] }], first: "container:c1", finding: true }));
  const [given] = fake.sent.goTos;
  assert.deepEqual(given?.sections.map((s) => s.rows.map((r) => [r.id, r.title, r.detail, r.symbol])), [
    [
      ["container:c1", "#platform-dev", "Engineering", "number"],
      ["row-1", "Odd", "", "number"],
    ],
    [["search-all", "Search everything for “pla”", "", "magnifyingglass"]],
  ]);
  assert.equal(given?.open, true);
  assert.equal(given?.defaultRow, "container:c1");
  assert.equal(given?.finding, true);

  const heard: string[] = [];
  const stop = chrome.onGoTo({ text: (text) => heard.push(`text ${text}`), chosen: (key) => heard.push(`chose ${key}`), closed: () => heard.push("closed") });
  fake.say({ kind: "goToText", text: "plat" });
  fake.say({ kind: "goToChosen", id: "row-1" });
  fake.say({ kind: "goToChosen", id: "row-9" });
  fake.say({ kind: "goToClosed" });
  stop();
  fake.say({ kind: "goToClosed" });
  assert.deepEqual(heard, ["text plat", "chose container:a b", "closed"]);

  chrome.goTo(null);
  assert.equal(fake.sent.goTos[1]?.open, false);
});

void test("Go To keeps the search of everything whole within a hundred rows, and its words within bounds", () => {
  const many = Array.from({ length: MAX_GO_TO_ROWS + 20 }, (_, i) => match(`c${String(i)}`, `Room ${String(i)}`));
  const { goTo } = shellGoTo({ ...goToOf({ sections: [{ heading: "Recent searches", rows: many }, { heading: null, rows: [searchAll] }], first: "container:c0", finding: false }), text: "x\u0007".repeat(400) });
  assert.equal(goTo.sections.flatMap((s) => s.rows).length, MAX_GO_TO_ROWS);
  assert.deepEqual(goTo.sections.at(-1)?.rows.map((r) => r.id), ["search-all"]);
  assert.equal(goTo.sections[0]?.title, "Recent searches");
  assert.equal(Array.from(goTo.text).length, 500);
  assert.ok(!/\p{Cc}/u.test(goTo.text));
  // A default the list no longer holds falls to the search of everything.
  const cut = shellGoTo(goToOf({ sections: [{ heading: null, rows: [searchAll] }], first: "container:gone", finding: false }));
  assert.equal(cut.goTo.defaultRow, "search-all");
});

test("a touch on a row that swipes holds the system's swipe back, and one elsewhere lets it go (decision 0146)", async () => {
  const fake = fakeBridge();
  const chrome = iosChrome(fake.bridge, () => {});
  chrome.swipe.hold(true);
  chrome.swipe.hold(false);
  await Promise.resolve();
  assert.deepEqual(fake.sent.holds, [true, false]);
});

test("a copy is shared from where it was pressed, in a rectangle the gate takes (decision 0150)", async () => {
  const fake = fakeBridge();
  const chrome = iosChrome(fake.bridge, () => {});
  const copy = "0193a7c2-5b1e-7c3a-9f00-1d2e3f405162";
  await chrome.share(copy, { x: 16, y: 300, width: 120, height: 44 });
  // A press on nothing measured, as a menu item gone once chosen: a point, never no area.
  await chrome.share(copy, { x: 16, y: Number.NaN, width: 0, height: 0 });
  assert.deepEqual(fake.sent.shares, [
    { id: copy, at: { x: 16, y: 300, width: 120, height: 44 } },
    { id: copy, at: { x: 16, y: 0, width: 1, height: 1 } },
  ]);
});

test("the editor tells the shell what a shake can undo, and hears the person's answer (decision 0149)", async () => {
  const fake = fakeBridge();
  const chrome = iosChrome(fake.bridge, () => {});
  const answers: boolean[] = [];
  const stop = chrome.undo.onAnswer((redo) => answers.push(redo));
  chrome.undo.set({ canUndo: true, canRedo: false, undo: "Undo Typing", redo: "Redo", cancel: "Cancel" });
  // Words the gate would refuse are not sent: the shell keeps what it had.
  chrome.undo.set({ canUndo: false, canRedo: true, undo: "", redo: "Redo", cancel: "Cancel" });
  await Promise.resolve();
  assert.deepEqual(fake.sent.undos, [{ canUndo: true, canRedo: false, undo: "Undo Typing", redo: "Redo", cancel: "Cancel" }]);
  fake.say({ kind: "undo" });
  fake.say({ kind: "redo" });
  stop();
  fake.say({ kind: "undo" });
  assert.deepEqual(answers, [false, true]);
});
