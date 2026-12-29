/**
 * iOS's own shell, over the bridge (spec 9.6, decision 0126): what the shell says is put in the
 * contract's words and sent, and what the system says is handed to whoever listens.
 *
 * The Rust gate refuses what is out of bounds, and a refused bar is a bar not drawn. So what
 * the shell says is brought within the bounds here: a title of any length is cut to fit, and a
 * count is a whole number the badge can show.
 */

import type {
  ShellBarItem,
  ShellCover,
  ShellMainMenu,
  ShellMenu,
  ShellMenuItem,
  ShellOverflowItem,
  ShellStripItem,
  ShellDrawn,
  ShellEvent,
  ShellGeometry,
  ShellGoTo,
  ShellHoldSwipe,
  ShellLevel,
  ShellStack,
  ShellTab,
  ShellTabs,
  ShellTint,
  ShellUndo,
  ShellRect,
  ShellShareFile,
} from "@scribant/bridge";
import type {
  PressMenuDescription,
  PressMenuItem,
  PressMenuSystem,
  RowSwipeSystem,
  PressStripItem,
  SystemChrome,
  SystemItem,
  SystemLevel,
  SystemMenuItem,
  SystemStack,
  SwitcherRows,
  SystemTab,
  SystemTabs,
  UndoState,
  UndoSystem,
} from "@scribant/ui";

import { appSymbol, GO_TO_SYMBOLS, ITEM_SYMBOLS, menuSymbol } from "./symbols.ts";

/** The gate's bounds (`src-tauri/src/shell.rs`). */
export const MAX_TITLE = 120;
export const MAX_COUNT = 999_999;
export const MAX_ID = 64;
export const MAX_LEVELS = 8;
export const MAX_ITEMS = 12;
export const MAX_OVERFLOW = 40;
export const MAX_MENU = 40;
export const MAX_STRIP = 4;
export const MAX_EMOJI = 64;
export const MAX_POINTS = 100_000;
export const MAX_GO_TO_ROWS = 100;
export const MAX_GO_TO_TEXT = 500;
export const MAX_GO_TO_SECTIONS = 4;

/**
 * `text` as an id the gate takes: letters, digits, `.`, `_` and `-`, at most 64 bytes. Two ids
 * that differ stay apart as long as they differ in what is kept, which an app's ids do: a word,
 * then the id of what is shown.
 */
export function safeId(text: string): string {
  const kept = text.replace(/[^A-Za-z0-9._-]/g, "_").slice(0, MAX_ID);
  return kept === "" ? "_" : kept;
}

/** `text` as a title the gate takes: on one line, with no control characters, and cut to fit. */
export function title(text: string): string {
  const plain = Array.from(text.replace(/\p{Cc}+/gu, " ").trim());
  return plain.length <= MAX_TITLE
    ? plain.join("")
    : `${plain.slice(0, MAX_TITLE - 1).join("")}…`;
}

function count(unread: number | null): number | null {
  if (unread === null || !Number.isFinite(unread) || unread < 1) return null;
  return Math.min(MAX_COUNT, Math.floor(unread));
}

function tab(from: SystemTab): ShellTab {
  return {
    id: from.id,
    title: title(from.title),
    symbol: appSymbol(from.id),
    count: count(from.count),
  };
}

/** The tabs in the contract's words. A tab left without a name is left out, as the gate asks. */
export function shellTabs(tabs: SystemTabs): ShellTabs {
  const named = tabs.tabs.map(tab).filter((t) => t.title !== "");
  return {
    tabs: named,
    front:
      tabs.front !== null && named.some((t) => t.id === tabs.front)
        ? tabs.front
        : null,
  };
}

function item(from: SystemItem): ShellBarItem {
  const common = {
    id: from.id,
    title: title(from.title),
    symbol: ITEM_SYMBOLS[from.id],
    enabled: true,
  } as const;
  switch (from.id) {
    // Ask and the person are kept at the bar's end, together.
    case "ask":
    case "account":
      return {
        ...common,
        placement: "trailing",
        group: "end",
        priority: "standard",
        pinned: true,
      };
    // The app's way to make something new stands before them, on its own, and is the last to
    // give way.
    case "compose":
    case "add":
      return {
        ...common,
        placement: "trailing",
        group: "new",
        priority: "high",
        pinned: false,
      };
    // Closing what is open stands where going back would, at the start.
    case "close":
      return {
        ...common,
        placement: "leading",
        group: "close",
        priority: "high",
        pinned: false,
      };
    // What acts on what is open stands together before the rest. Share and what is known of it
    // stay longest; Share does in Apple's apps, as Archive and Delete do in its Mail.
    case "share":
    case "info":
    case "archive":
    case "inbox":
    case "delete":
      return {
        ...common,
        placement: "trailing",
        group: "open",
        priority: "high",
        pinned: false,
      };
    case "comments":
    case "versions":
    case "people":
    case "star":
    case "unstar":
      return {
        ...common,
        placement: "trailing",
        group: "open",
        priority: "standard",
        pinned: false,
      };
  }
}

function level(from: SystemLevel): ShellLevel {
  // Each id once, every entry with words, a submenu within a menu at most, and no more entries
  // than the gate takes, a submenu's counted (decision 0146). A submenu left empty goes.
  const seen = new Set<string>();
  let room = MAX_OVERFLOW;
  const keep = (entry: SystemMenuItem): ShellOverflowItem | null => {
    const id = safeId(entry.id);
    const words = title(entry.title);
    if (words === "" || seen.has(id) || room === 0) return null;
    seen.add(id);
    room -= 1;
    // Only an action is checked; a submenu never is.
    return { id, title: words, enabled: entry.enabled, checked: entry.checked === true && entry.items === undefined, items: [] };
  };
  const overflow: ShellOverflowItem[] = [];
  for (const entry of from.menu ?? []) {
    const kept = keep(entry);
    if (kept === null) continue;
    if (entry.items === undefined) {
      overflow.push(kept);
      continue;
    }
    const items = entry.items.map(keep).filter((i): i is ShellOverflowItem => i !== null);
    if (items.length > 0) overflow.push({ ...kept, items });
    else room += 1;
  }
  return {
    id: safeId(from.id),
    title: title(from.title),
    subtitle: title(from.subtitle ?? ""),
    items: from.items
      .map(item)
      .filter((i) => i.title !== "")
      .slice(0, MAX_ITEMS),
    overflow,
    task: from.task,
  };
}

/**
 * A stack in the contract's words. A stack deeper than the gate takes keeps its first level and
 * the ones nearest the front; two levels whose ids came out the same keep the first.
 */
export function shellStack(stack: SystemStack): ShellStack {
  const levels = stack.levels.map(level);
  const cut = levels.length > MAX_LEVELS ? levels.length - MAX_LEVELS : 0;
  const deep =
    cut > 0 ? [...levels.slice(0, 1), ...levels.slice(1 + cut)] : levels;
  const seen = new Set<string>();
  const kept = deep.filter(
    (l) => !seen.has(l.id) && seen.add(l.id) !== undefined,
  );
  // Where the detail column starts, among the levels kept: at its first level, or past them all
  // while nothing is chosen. Were that level cut, the list kept only its first.
  const first = stack.detail === null ? undefined : levels[stack.detail]?.id;
  const at =
    first === undefined ? kept.length : kept.findIndex((l) => l.id === first);
  const detail =
    stack.detail === null ? null : at === -1 ? Math.min(1, kept.length) : at;
  // The count wraps rather than leaving what the gate takes: only a change in it is read.
  const chosen =
    Number.isSafeInteger(stack.chosen) && stack.chosen >= 0
      ? stack.chosen % 2 ** 32
      : 0;
  return {
    tab: safeId(stack.tab),
    levels: kept,
    detail,
    nothing: title(stack.nothing),
    chosen,
    sidebar: title(stack.sidebar),
  };
}

/** What the detail column's page has drawn, in the contract's words: the levels' ids. */
export function shellDrawn(stack: SystemStack): ShellDrawn {
  const seen = new Set<string>();
  const ids = stack.levels
    .map((l) => safeId(l.id))
    .filter((id) => !seen.has(id) && seen.add(id) !== undefined);
  return { tab: safeId(stack.tab), levels: ids.slice(-MAX_LEVELS) };
}

/** An empty menu, which takes the last one away. */
const NO_MENU: ShellMenu = { at: { x: 0, y: 0, width: 1, height: 1 }, strip: [], items: [] };

/**
 * A press's menu in the contract's words (decision 0133), within the gate's bounds: a title cut
 * to fit, at most forty actions, a submenu's own submenus left out, and the strip's first four.
 * Where the thing pressed has no area, or stands beyond the bounds, there is no menu.
 */
export function shellMenu(menu: PressMenuDescription): ShellMenu {
  const { x, y, width, height } = menu.at;
  const fits = [x, y, width, height].every((v) => Number.isFinite(v) && Math.abs(v) <= MAX_POINTS);
  if (!fits || width <= 0 || height <= 0) return NO_MENU;
  let left = MAX_MENU;
  const items = (from: readonly PressMenuItem[], within: boolean): ShellMenuItem[] =>
    from.flatMap((item): ShellMenuItem[] => {
      const named = title(item.title);
      if (named === "" || left === 0) return [];
      if (within && item.items.length > 0) return [];
      left -= 1;
      const inner = item.items.length > 0 ? items(item.items, true) : [];
      if (item.items.length > 0 && inner.length === 0) {
        left += 1;
        return [];
      }
      return [
        {
          id: safeId(item.id),
          title: named,
          symbol: item.icon === null ? null : menuSymbol(item.icon),
          group: item.group === "" ? "" : safeId(item.group),
          danger: item.danger,
          enabled: item.enabled,
          items: inner,
        },
      ];
    });
  const strip = menu.strip
    .flatMap((item: PressStripItem): ShellStripItem[] => {
      const named = title(item.title);
      const emoji = item.emoji ?? "";
      const symbol = emoji === "" && item.icon !== null ? menuSymbol(item.icon) : null;
      const shown = emoji !== "" ? new TextEncoder().encode(emoji).length <= MAX_EMOJI && !/[\p{Cc}\s]/u.test(emoji) : symbol !== null;
      return named === "" || !shown ? [] : [{ id: safeId(item.id), title: named, emoji, symbol, chosen: item.chosen }];
    })
    .slice(0, MAX_STRIP);
  return { at: { x, y, width, height }, strip, items: items(menu.items, false) };
}

/** What Go To shows, in the words the page's switcher has for it (decision 0135). */
export interface GoToShown {
  readonly text: string;
  /** The field's name, and what the empty field shows. */
  readonly label: string;
  readonly placeholder: string;
  readonly rows: SwitcherRows;
}

/** What the system tells the page of Go To. */
export interface GoToHandlers {
  /** The words in the field, as the person typed them. */
  readonly text: (text: string) => void;
  /** The key of the row the person chose. */
  readonly chosen: (key: string) => void;
  /** The person closed Go To without choosing. */
  readonly closed: () => void;
}

const COMMAND_ID = /^[A-Za-z0-9._:-]{1,64}$/;

/**
 * Go To as the gate takes it: at most a hundred rows, the search of everything always last, each
 * with an id the gate takes (its key, or else its place in the list), and the words cut to fit.
 * Returns it, and each id's row key.
 */
export function shellGoTo(shown: GoToShown | null): { readonly goTo: ShellGoTo; readonly keys: ReadonlyMap<string, string> } {
  const keys = new Map<string, string>();
  if (shown === null) {
    return { goTo: { open: false, text: "", label: "…", placeholder: "", sections: [], defaultRow: "", finding: false }, keys };
  }
  // There are at most three sections. The last, the search of everything, is kept whole, and
  // the others take what room is left, in order.
  const given = shown.rows.sections.slice(-MAX_GO_TO_SECTIONS);
  let room = MAX_GO_TO_ROWS - (given.at(-1)?.rows.length ?? 0);
  let n = 0;
  const sections = given.map((section, index) => {
    const kept = index === given.length - 1 ? section.rows : section.rows.slice(0, Math.max(0, room));
    room -= index === given.length - 1 ? 0 : kept.length;
    return {
      title: section.heading === null ? "" : title(section.heading),
      rows: kept.map((row) => {
        const id = COMMAND_ID.test(row.key) && !keys.has(row.key) ? row.key : `row-${String(n)}`;
        n += 1;
        keys.set(id, row.key);
        return { id, title: title(row.title) || "…", detail: row.place === null ? "" : title(row.place), symbol: GO_TO_SYMBOLS[row.icon] };
      }),
    };
  });
  const idOf = (key: string): string => [...keys].find(([, k]) => k === key)?.[0] ?? "";
  const first = idOf(shown.rows.first);
  return {
    goTo: {
      open: true,
      text: Array.from(shown.text.replace(/\p{Cc}+/gu, " ")).slice(0, MAX_GO_TO_TEXT).join(""),
      label: title(shown.label) || "…",
      placeholder: title(shown.placeholder),
      sections: sections.filter((section) => section.rows.length > 0),
      defaultRow: first === "" ? (sections.at(-1)?.rows[0]?.id ?? "") : first,
      finding: shown.rows.finding,
    },
    keys,
  };
}

/** The part of the bridge the shell's side uses, so that a test can stand in for it. */
export interface ShellBridge {
  readonly shellSetTabs: (tabs: ShellTabs) => Promise<null>;
  readonly shellSetStack: (stack: ShellStack) => Promise<null>;
  readonly shellCover: (cover: ShellCover) => Promise<null>;
  readonly shellSetTint: (tint: ShellTint) => Promise<null>;
  readonly shellWatch: (handler: (event: ShellEvent) => void) => Promise<null>;
  readonly shellMenu: (menu: ShellMenu) => Promise<null>;
  readonly shellMainMenu: (menu: ShellMainMenu) => Promise<null>;
  readonly shellGoTo: (goTo: ShellGoTo) => Promise<null>;
  readonly shellHoldSwipe: (hold: ShellHoldSwipe) => Promise<null>;
  readonly shellSetUndo: (undo: ShellUndo) => Promise<null>;
  readonly shellShareFile: (share: ShellShareFile) => Promise<null>;
}

/** The part of the bridge the detail column's page uses. */
export interface DetailBridge {
  readonly shellDetailWatch: (
    handler: (event: ShellEvent) => void,
  ) => Promise<null>;
  readonly shellDetailCover: (cover: ShellCover) => Promise<null>;
  readonly shellDetailDrawn: (drawn: ShellDrawn) => Promise<null>;
  readonly shellDetailMenu: (menu: ShellMenu) => Promise<null>;
  readonly shellDetailSetUndo: (undo: ShellUndo) => Promise<null>;
  readonly shellDetailShareFile: (share: ShellShareFile) => Promise<null>;
}

/** iOS's shell, for the page's shell to talk to and the app to watch. */
export interface IosChrome extends SystemChrome {
  /** Calls `handler` with the page's surroundings: the latest at once if known, then each change. */
  readonly onGeometry: (
    handler: (geometry: ShellGeometry) => void,
  ) => () => void;
  /** Gives the system's bars the theme's accent, and the page's light or dark. */
  readonly tint: (tint: ShellTint) => void;
  /** Gives iOS's own context menu what a press began on (decision 0133). */
  readonly press: PressMenuSystem;
  /**
   * Holds the system's swipe back while a touch is on a row that swipes (decision 0146). The
   * main page's alone: the detail column's page has no such rows.
   */
  readonly swipe: RowSwipeSystem;
  /**
   * The system's undo, which a shake asks (decision 0149): told what the page's editor can undo,
   * it hands back the person's answer. Each page's for its own editor.
   */
  readonly undo: UndoSystem;
  /**
   * Shows the system's share sheet for the plain copy `shareCopy` wrote under `copy`, pointing
   * at `at` on the iPad (decision 0150). Each page's, over its own column.
   */
  readonly share: (copy: string, at: ShellRect) => Promise<void>;
  /**
   * Gives the system's menu bar the page's menus and commands (decision 0134). The main page's
   * alone: the detail column's page has none.
   */
  readonly mainMenu: (menu: ShellMainMenu) => void;
  /** Calls `handler` with the id of each command of the menu bar the person chooses. */
  readonly onCommand: (handler: (id: string) => void) => () => void;
  /**
   * Shows Go To in the system's own search field and list, as `shown` has it, or with none
   * takes it away (decision 0135). The main page's alone.
   */
  readonly goTo: (shown: GoToShown | null) => void;
  /** Calls `handlers` with what the person does in Go To. */
  readonly onGoTo: (handlers: GoToHandlers) => () => void;
}

/**
 * The press menu over `send`: the last menu's `choose` hears what the person chose from it.
 * Returns it, and what to call with each id the system tells.
 */
function pressMenu(send: (menu: ShellMenu) => void): { readonly press: PressMenuSystem; readonly chosen: (id: string) => void } {
  let choose: ((id: string) => void) | null = null;
  return {
    press: {
      arm: (menu, chosen) => {
        choose = menu === null ? null : chosen;
        send(menu === null ? NO_MENU : shellMenu(menu));
      },
    },
    chosen: (id) => choose?.(id),
  };
}

/**
 * `at` as a rectangle the gate takes: within its bounds, with an area. A share sheet must point
 * at something on the iPad, so one with none points at a point.
 */
export function shellRect(at: ShellRect): ShellRect {
  const within = (v: number): number => (Number.isFinite(v) ? Math.max(-MAX_POINTS, Math.min(MAX_POINTS, v)) : 0);
  return { x: within(at.x), y: within(at.y), width: Math.max(1, within(at.width)), height: Math.max(1, within(at.height)) };
}

/** What the editor can undo, in the contract's words; none when the words would be refused. */
export function shellUndo(state: UndoState): ShellUndo | null {
  const words = { undo: title(state.undo), redo: title(state.redo), cancel: title(state.cancel) };
  if (words.undo === "" || words.redo === "" || words.cancel === "") return null;
  return { canUndo: state.canUndo, canRedo: state.canRedo, ...words };
}

/**
 * The system's undo over `send`: what the page says it can undo goes to the shell, and the
 * answer to a shake comes back through `answered`.
 */
function undoSystem(send: (undo: ShellUndo) => void): { readonly undo: UndoSystem; readonly answered: (redo: boolean) => void } {
  const handlers = new Set<(redo: boolean) => void>();
  return {
    undo: {
      set: (state) => {
        const described = shellUndo(state);
        if (described !== null) send(described);
      },
      onAnswer: (handler) => {
        handlers.add(handler);
        return () => {
          handlers.delete(handler);
        };
      },
    },
    answered: (redo) => handlers.forEach((handler) => handler(redo)),
  };
}

/**
 * Starts watching iOS's shell. `failed` hears of a message the system would not take, which is
 * a fault of ours: the page's shell keeps working, with the bar as it was.
 */
export function iosChrome(
  bridge: ShellBridge,
  failed: (error: unknown) => void,
): IosChrome {
  const tabHandlers = new Set<(id: string) => void>();
  const itemHandlers = new Set<(id: string) => void>();
  const geometryHandlers = new Set<(geometry: ShellGeometry) => void>();
  const backHandlers = new Set<(tab: string, depth: number) => void>();
  const peekHandlers = new Set<(tab: string, depth: number | null) => void>();
  const commandHandlers = new Set<(id: string) => void>();
  const goToHandlers = new Set<GoToHandlers>();
  // The row keys of the Go To last given, by the ids the system knows them by.
  let goToKeys: ReadonlyMap<string, string> = new Map();
  let geometry: ShellGeometry | null = null;
  const menu = pressMenu((described) => void bridge.shellMenu(described).catch(failed));
  const undo = undoSystem((described) => void bridge.shellSetUndo(described).catch(failed));
  const listen = <T>(handlers: Set<T>, handler: T): (() => void) => {
    handlers.add(handler);
    return () => {
      handlers.delete(handler);
    };
  };
  bridge
    .shellWatch((event) => {
      switch (event.kind) {
        case "tab":
          tabHandlers.forEach((handler) => handler(event.id));
          return;
        case "item":
          itemHandlers.forEach((handler) => handler(event.id));
          return;
        case "geometry":
          geometry = event.geometry;
          geometryHandlers.forEach((handler) => handler(event.geometry));
          return;
        case "back":
          backHandlers.forEach((handler) => handler(event.tab, event.depth));
          return;
        case "peek":
          peekHandlers.forEach((handler) => handler(event.tab, event.depth));
          return;
        case "menu":
          menu.chosen(event.id);
          return;
        case "command":
          commandHandlers.forEach((handler) => handler(event.id));
          return;
        case "goToText":
          goToHandlers.forEach((handlers) => handlers.text(event.text));
          return;
        case "goToChosen": {
          const key = goToKeys.get(event.id);
          if (key !== undefined) goToHandlers.forEach((handlers) => handlers.chosen(key));
          return;
        }
        case "goToClosed":
          goToHandlers.forEach((handlers) => handlers.closed());
          return;
        case "undo":
          undo.answered(false);
          return;
        case "redo":
          undo.answered(true);
          return;
      }
    })
    .catch(failed);
  return {
    tabs: (tabs) => void bridge.shellSetTabs(shellTabs(tabs)).catch(failed),
    stack: (stack) => {
      const described = shellStack(stack);
      if (described.levels.length > 0)
        bridge.shellSetStack(described).catch(failed);
    },
    // A cover the system could not lay is no reason not to go on: the page shows the next level
    // all the same, without a picture of this one behind it.
    cover: (tab) =>
      bridge.shellCover({ tab: safeId(tab) }).then(
        () => undefined,
        (error: unknown) => failed(error),
      ),
    tint: (tint) => void bridge.shellSetTint(tint).catch(failed),
    press: menu.press,
    swipe: { hold: (held) => void bridge.shellHoldSwipe({ held }).catch(failed) },
    undo: undo.undo,
    share: (copy, at) => bridge.shellShareFile({ id: copy, at: shellRect(at) }).then(() => undefined),
    mainMenu: (described) => void bridge.shellMainMenu(described).catch(failed),
    onCommand: (handler) => listen(commandHandlers, handler),
    goTo: (shown) => {
      const { goTo, keys } = shellGoTo(shown);
      goToKeys = keys;
      bridge.shellGoTo(goTo).catch(failed);
    },
    onGoTo: (handlers) => listen(goToHandlers, handlers),
    onTab: (handler) => listen(tabHandlers, handler),
    onItem: (handler) => listen(itemHandlers, handler),
    onBack: (handler) => listen(backHandlers, handler),
    onPeek: (handler) => listen(peekHandlers, handler),
    onGeometry: (handler) => {
      if (geometry !== null) handler(geometry);
      return listen(geometryHandlers, handler);
    },
  };
}

/**
 * iOS's shell for the detail column's page (decision 0128). It sets no tabs and hears of no
 * tab or going back: those are the main page's. It hears the items of its own column's bar, as
 * a document's Share, which act on what it draws. It covers its column before it shows another
 * level, says what it has drawn, and hears its column's surroundings.
 */
export function iosDetailChrome(
  bridge: DetailBridge,
  failed: (error: unknown) => void,
): IosChrome {
  const geometryHandlers = new Set<(geometry: ShellGeometry) => void>();
  const itemHandlers = new Set<(id: string) => void>();
  let geometry: ShellGeometry | null = null;
  const menu = pressMenu((described) => void bridge.shellDetailMenu(described).catch(failed));
  const undo = undoSystem((described) => void bridge.shellDetailSetUndo(described).catch(failed));
  bridge
    .shellDetailWatch((event) => {
      if (event.kind === "geometry") {
        geometry = event.geometry;
        geometryHandlers.forEach((handler) => handler(event.geometry));
      } else if (event.kind === "item") {
        itemHandlers.forEach((handler) => handler(event.id));
      } else if (event.kind === "menu") {
        menu.chosen(event.id);
      } else if (event.kind === "undo" || event.kind === "redo") {
        undo.answered(event.kind === "redo");
      }
    })
    .catch(failed);
  const never = (): (() => void) => () => {};
  return {
    tabs: () => {},
    stack: (stack) =>
      void bridge.shellDetailDrawn(shellDrawn(stack)).catch(failed),
    cover: (tab) =>
      bridge.shellDetailCover({ tab: safeId(tab) }).then(
        () => undefined,
        (error: unknown) => failed(error),
      ),
    tint: () => {},
    press: menu.press,
    swipe: { hold: () => {} },
    undo: undo.undo,
    share: (copy, at) => bridge.shellDetailShareFile({ id: copy, at: shellRect(at) }).then(() => undefined),
    mainMenu: () => {},
    onCommand: never,
    goTo: () => {},
    onGoTo: never,
    onTab: never,
    onItem: (handler) => {
      itemHandlers.add(handler);
      return () => {
        itemHandlers.delete(handler);
      };
    },
    onBack: never,
    onPeek: never,
    onGeometry: (handler) => {
      if (geometry !== null) handler(geometry);
      geometryHandlers.add(handler);
      return () => {
        geometryHandlers.delete(handler);
      };
    },
  };
}

/** The part of a resolved appearance the tint is taken from. */
export interface Shown {
  readonly accent: string | null;
  readonly theme: {
    readonly scheme: "light" | "dark";
    readonly tokens: {
      readonly accent: string;
      readonly tile: string;
      readonly workspace: string;
    };
    readonly accents: Readonly<
      Record<string, { readonly accent: string } | null>
    >;
  };
}

/**
 * The tint of what the window shows: its accent, the theme's own unless another is chosen, and the
 * screen's colours (decision 0131). The ground is what is chosen is drawn on, the tile, and the
 * sidebar is the workspace's colour, which contrasts with it.
 */
export function tintOf(shown: Shown): ShellTint | null {
  const chosen =
    shown.accent === null ? null : (shown.theme.accents[shown.accent] ?? null);
  const accent = hexColour((chosen ?? shown.theme.tokens).accent);
  const ground = hexColour(shown.theme.tokens.tile);
  const sidebar = hexColour(shown.theme.tokens.workspace);
  if (accent === null || ground === null || sidebar === null) return null;
  return { accent, ground, sidebar, dark: shown.theme.scheme === "dark" };
}

/** `colour`, as CSS gives a token's value, as the `#rrggbb` the bars' tint takes; else `null`. */
export function hexColour(colour: string): string | null {
  const text = colour.trim().toLowerCase();
  const short = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/.exec(text);
  if (short !== null)
    return `#${short[1]}${short[1]}${short[2]}${short[2]}${short[3]}${short[3]}`;
  return /^#[0-9a-f]{6}$/.test(text) ? text : null;
}
