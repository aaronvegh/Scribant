/**
 * The shell's state (spec 9.6), kept apart from React so that every rule is tested on its own.
 *
 * - The bar holds tabs for pinned and open apps, in the order the person arranges them.
 * - Columns hold the open apps, in the order they were opened. "Open beside" puts a column to
 *   the right of the one it came from.
 * - Dragging a tab reorders the bar. When the dragged app is open, its column moves too: as
 *   many open apps come before it in the columns as come before it in the bar. Dragged to the
 *   end of the bar, it becomes the last column; to the start, the first.
 * - Closing an app closes its column. Its tab stays, dimmed, if the app is pinned.
 */

import type { Device } from "./types.ts";

export type Mode = "focus" | "split";

export interface ShellState {
  /** Pinned and open apps, in bar order. */
  readonly tabs: readonly string[];
  /** Apps kept in the bar when they are closed. */
  readonly pinned: readonly string[];
  /** Open apps, in column order. */
  readonly columns: readonly string[];
  /** The app last worked in: shown in Focus, outlined in Split. `null` when nothing is open. */
  readonly focused: string | null;
  readonly mode: Mode;
  /** Where an app was opened beside from: app → the app it came from. */
  readonly origins: Readonly<Record<string, string>>;
}

export type ShellAction =
  | { readonly type: "open"; readonly app: string; readonly beside?: string }
  | { readonly type: "close"; readonly app: string }
  | { readonly type: "focus"; readonly app: string }
  | { readonly type: "mode"; readonly mode: Mode }
  | { readonly type: "moveTab"; readonly app: string; readonly before: string | null };

/** A shell with `pinned` in the bar, and `open` (pinned or not) open in that order. */
export function initialShell(pinned: readonly string[], open: readonly string[] = [], mode: Mode = "focus"): ShellState {
  let state: ShellState = { tabs: [...pinned], pinned: [...pinned], columns: [], focused: null, mode, origins: {} };
  for (const app of open) {
    state = shellReducer(state, { type: "open", app });
  }
  return state;
}

export function shellReducer(state: ShellState, action: ShellAction): ShellState {
  switch (action.type) {
    case "open":
      return open(state, action.app, action.beside);
    case "close":
      return close(state, action.app);
    case "focus":
      return state.columns.includes(action.app) ? { ...state, focused: action.app } : open(state, action.app, undefined);
    case "mode":
      return { ...state, mode: action.mode };
    case "moveTab":
      return moveTab(state, action.app, action.before);
  }
}

function open(state: ShellState, app: string, beside: string | undefined): ShellState {
  if (state.columns.includes(app)) {
    return { ...state, focused: app };
  }
  const source = beside !== undefined && state.columns.includes(beside) ? beside : undefined;
  const columns = source === undefined ? [...state.columns, app] : insertAfter(state.columns, app, source);
  let tabs = state.tabs;
  if (!tabs.includes(app)) {
    tabs = source !== undefined && tabs.includes(source) ? insertAfter(tabs, app, source) : [...tabs, app];
  }
  const origins = { ...state.origins };
  delete origins[app];
  if (source !== undefined) {
    origins[app] = source;
  }
  return { ...state, tabs, columns, focused: app, origins };
}

function close(state: ShellState, app: string): ShellState {
  const index = state.columns.indexOf(app);
  if (index === -1) {
    return state;
  }
  const columns = state.columns.filter((column) => column !== app);
  const tabs = state.pinned.includes(app) ? state.tabs : state.tabs.filter((tab) => tab !== app);
  const origins: Record<string, string> = {};
  for (const [opened, from] of Object.entries(state.origins)) {
    if (opened !== app && from !== app) {
      origins[opened] = from;
    }
  }
  // Focus passes to the column that takes the closed one's place, or the one before it.
  const focused =
    state.focused !== app ? state.focused : (columns[Math.min(index, columns.length - 1)] ?? null);
  return { ...state, tabs, columns, focused, origins };
}

function moveTab(state: ShellState, app: string, before: string | null): ShellState {
  if (!state.tabs.includes(app) || app === before || (before !== null && !state.tabs.includes(before))) {
    return state;
  }
  const without = state.tabs.filter((tab) => tab !== app);
  const at = before === null ? without.length : without.indexOf(before);
  const tabs = [...without.slice(0, at), app, ...without.slice(at)];
  if (!state.columns.includes(app)) {
    return { ...state, tabs };
  }
  const openBefore = tabs.slice(0, tabs.indexOf(app)).filter((tab) => state.columns.includes(tab)).length;
  const others = state.columns.filter((column) => column !== app);
  const columns = [...others.slice(0, openBefore), app, ...others.slice(openBefore)];
  return { ...state, tabs, columns };
}

/**
 * The move for a tab dropped before or after another: `moveTab`'s `before` is the tab it should
 * precede, or `null` for the end.
 */
export function dropMove(tabs: readonly string[], app: string, target: string, position: "before" | "after" | "on"): ShellAction {
  if (position === "before") {
    return { type: "moveTab", app, before: target };
  }
  const others = tabs.filter((tab) => tab !== app);
  const at = others.indexOf(target);
  return { type: "moveTab", app, before: at === -1 ? null : (others[at + 1] ?? null) };
}

function insertAfter(list: readonly string[], item: string, after: string): string[] {
  const without = list.filter((entry) => entry !== item);
  const at = without.indexOf(after) + 1;
  return [...without.slice(0, at), item, ...without.slice(at)];
}

/** The narrowest a column may be (spec 9.6). */
export const MIN_COLUMN_WIDTH = 440;
/** The most columns on screen at once. */
export const MAX_COLUMNS = 4;

/**
 * How many columns fit side by side in a workspace `width` pixels wide: floor(width ÷ 440), at
 * most 4. Fewer than 2 means Split shows one app, as Focus does.
 */
export function columnsThatFit(width: number): number {
  return Math.max(1, Math.min(MAX_COLUMNS, Math.floor(width / MIN_COLUMN_WIDTH)));
}

/** A column narrower than this shows its navigation as a panel opened from its title (spec 9.6). */
export const NARROW_COLUMN = 900;

/**
 * Which columns are on screen: the first visible column's index, moved as little as possible so
 * that the focused column is among the `fit` shown.
 */
export function firstVisible(columns: number, fit: number, current: number, focusedIndex: number): number {
  const last = Math.max(0, columns - fit);
  let first = Math.min(Math.max(0, current), last);
  if (focusedIndex >= 0) {
    if (focusedIndex < first) {
      first = focusedIndex;
    } else if (focusedIndex >= first + fit) {
      first = focusedIndex - fit + 1;
    }
  }
  return Math.min(first, last);
}

/**
 * Below this width an iPad (in Slide Over or a narrow Split View) lays out as an iPhone does,
 * and from it an iPhone lays out as an iPad does, if it is tall enough: the iPhone Duo, open and
 * turned sideways. Open and upright it is 669 px wide, which is one pane (decision 0123).
 */
export const COMPACT_WIDTH = 700;

/**
 * Below this height an iPhone keeps the iPhone's layout however wide it is: an ordinary iPhone
 * turned sideways is wide and at most 440 px tall. The open Duo sideways is 669 px tall.
 */
export const COMPACT_HEIGHT = 500;

/**
 * How a window lays out: by its size, as size classes do on iOS, and not by what the device is
 * called. A Mac window has a minimum width (tauri.conf.json), so it is never compact.
 */
export function layoutFor(platform: Device, width: number, height: number): Device {
  if (platform === "mac" || width <= 0) {
    return platform;
  }
  if (width < COMPACT_WIDTH) {
    return "iphone";
  }
  return platform === "iphone" && height > 0 && height < COMPACT_HEIGHT ? "iphone" : "ipad";
}
