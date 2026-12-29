/**
 * iOS's own shell round the page (spec 9.6, decisions 0125 and 0126), as the shell sees it.
 *
 * On iOS and iPadOS the tab bar and the navigation bar are the system's. The page draws no bar
 * of its own there: the shell says what the bars show, and hears what the person chose in them.
 * The app gives the shell this over its bridge; the stories give it a stand-in.
 */

import type { ShellState } from "./model.ts";
import type { ShellApp } from "./types.ts";

/** One tab: an app as a place. */
export interface SystemTab {
  readonly id: string;
  readonly title: string;
  /** What is unread there, or `null` for no badge. */
  readonly count: number | null;
}

/** The tab bar. With no tabs there is no bar. */
export interface SystemTabs {
  readonly tabs: readonly SystemTab[];
  /** The tab in front. */
  readonly front: string | null;
}

/**
 * The items the shell puts in a navigation bar. The app names a symbol for each. Ask is one of
 * them and not a tab: an iPhone's tab bar shows five tabs, and the org's apps are five. The
 * others after `add` are a level's own, for what is open on it: a document's Share, comments,
 * versions, details and Close; a conversation's people, its star, and its details; a mail
 * conversation's Archive, or Move to Inbox once filed, and Delete (decision 0146).
 */
export type SystemItemId = "ask" | "account" | "compose" | "add" | "share" | "comments" | "versions" | "info" | "close" | "people" | "star" | "unstar" | "archive" | "inbox" | "delete";

/** One command of a level's "…" menu, which the system draws, or with `items` a submenu. */
export interface SystemMenuItem {
  /** Letters, digits, `.`, `_` and `-`; unlike the bar's items' ids, the app's own. */
  readonly id: string;
  readonly title: string;
  readonly enabled: boolean;
  /** Whether it is on, shown with a checkmark (decision 0149). */
  readonly checked?: boolean;
  /** A submenu's commands, which hold none of their own (decision 0146). */
  readonly items?: readonly SystemMenuItem[];
}

/** One item of the navigation bar. */
export interface SystemItem {
  readonly id: SystemItemId;
  /** Read by VoiceOver, and shown where the system has room for words. */
  readonly title: string;
}

/** One level of a tab's stack: a screen of the system's, with its navigation bar. */
export interface SystemLevel {
  /** The same id is the same screen; a new id is a new screen, pushed. */
  readonly id: string;
  /** What the screen shows: a channel, a folder, a record. The way back to it is named so. */
  readonly title: string;
  /** A state the screen is in, under its title: a document's "Suggesting" (decision 0149). */
  readonly subtitle?: string;
  readonly items: readonly SystemItem[];
  /** The commands of the level's "…" menu, if it has one. */
  readonly menu?: readonly SystemMenuItem[];
  /** A screen pushed to do something in, such as a conversation or a document: the tab bar
   * gives way on it until the person goes back (decision 0124). */
  readonly task: boolean;
}

/** One tab's stack of screens, the first at the bottom (decision 0127). */
export interface SystemStack {
  readonly tab: string;
  readonly levels: readonly SystemLevel[];
  /**
   * In two columns, the first of `levels` in the detail column; those before it are the
   * list's. As many as there are levels leaves the detail column with nothing chosen. `null` is
   * one column (decision 0128).
   */
  readonly detail: number | null;
  /** What the detail column says while nothing is chosen in it. */
  readonly nothing: string;
  /**
   * How many times the person has chosen something in the list. Where the list lies over what
   * is chosen, a new count puts it away, though what is chosen is what was (decision 0131).
   */
  readonly chosen: number;
  /** The name of the button that brings the list over what is chosen, for VoiceOver. */
  readonly sidebar: string;
}

export interface SystemChrome {
  /** Tells the system its tabs, what is unread in each, and which is in front. */
  readonly tabs: (tabs: SystemTabs) => void;
  /** Tells the system one tab's stack. It pushes and pops to match. */
  readonly stack: (stack: SystemStack) => void;
  /**
   * Asks the system to lay a picture of what the page shows over it, before the page shows
   * another level of `tab`. Settles once the picture is in place, or if it could not be.
   */
  readonly cover: (tab: string) => Promise<void>;
  /** Calls `handler` when the person chooses a tab. Returns what stops it. */
  readonly onTab: (handler: (id: string) => void) => () => void;
  /** Calls `handler` when the person chooses an item of the bar. Returns what stops it. */
  readonly onItem: (handler: (id: string) => void) => () => void;
  /**
   * Calls `handler` when the person goes back in a tab, by the back button or the edge swipe,
   * with how many levels are left. Returns what stops it.
   */
  readonly onBack: (handler: (tab: string, depth: number) => void) => () => void;
  /**
   * Calls `handler` as a swipe back begins to a screen the system has no picture of, with the
   * depth of the level to show in front for now, and with null if the swipe is called off.
   * Nothing goes back until `onBack`. Returns what stops it.
   */
  readonly onPeek: (handler: (tab: string, depth: number | null) => void) => () => void;
}

/** What the shell needs to stand inside the system's. */
export interface SystemShell {
  readonly chrome: SystemChrome;
  /** What is unread in each app, by its id. */
  readonly counts?: Readonly<Record<string, number>>;
  /** How many columns the room allows, as the system says: two from 700 by 500 points. */
  readonly columns?: 1 | 2;
  /**
   * Which page this is (decision 0128): the main one, which draws one column or the list's
   * and describes the tabs and every level; or the detail column's, which draws what is chosen
   * and describes nothing but what it has drawn. One column has the main page alone.
   */
  readonly role?: "main" | "detail";
}

/**
 * Where an app's detail column starts among its levels: at the first that is something to do,
 * as a conversation or a document is, or past them all while nothing is chosen.
 */
export function detailStart(levels: readonly { readonly task?: boolean }[]): number {
  const first = levels.findIndex((level) => level.task === true);
  return first === -1 ? levels.length : first;
}

/** No tabs: what the shell says as it leaves, so the bar goes with it. */
export const NO_TABS: SystemTabs = { tabs: [], front: null };

/**
 * What the shell tells the system's tab bar: the apps kept in the bar, in the bar's order, each
 * a place. An app that is only open, as Search is once Ask has opened it, is no tab: it shows
 * under the tab that was in front, `under`, until the person chooses a tab.
 */
export function systemTabs(apps: readonly ShellApp[], state: ShellState, counts: Readonly<Record<string, number>> | undefined, under: string | null): SystemTabs {
  const byId = new Map(apps.map((app) => [app.id, app]));
  const tabs = state.tabs.flatMap((id): SystemTab[] => {
    const app = byId.get(id);
    return app === undefined || !state.pinned.includes(id) ? [] : [{ id, title: app.name, count: counts?.[id] ?? null }];
  });
  const has = (id: string | null): id is string => id !== null && tabs.some((tab) => tab.id === id);
  return { tabs, front: has(state.focused) ? state.focused : has(under) ? under : null };
}
