/**
 * The shell (spec 9.6): the app bar, and the workspace below it showing one app (Focus) or
 * several side by side (Split). There is no app-wide sidebar; each app owns its navigation.
 *
 * In Split, as many columns as fit at 440 px each are on screen, at most 4; the rest scroll
 * sideways, a column at a time. Fewer than two fit below about 900 px, and Split then shows the
 * focused app alone, as Focus does. The iPhone always shows one app, with the bar at the bottom.
 *
 * The state lives with the caller ([`useShellState`] or its own store), so that it can be kept
 * and restored; the shell reports every change as a [`ShellAction`].
 */

import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { Popover } from "react-aria-components";

import { useStrings } from "../l10n/Strings.tsx";
import { AppBar, AskPopover, type AskPanel } from "./AppBar.tsx";
import { Column, type ColumnSystem } from "./Column.tsx";
import {
  columnsThatFit,
  firstVisible,
  initialShell,
  layoutFor,
  shellReducer,
  type Mode,
  type ShellAction,
  type ShellState,
} from "./model.ts";
import { OrgSwitcherPanel, type OrgSwitcherProps } from "./OrgSwitcher.tsx";
import {
  detailStart,
  NO_TABS,
  systemTabs,
  type SystemChrome,
  type SystemItem,
  type SystemItemId,
  type SystemLevel,
  type SystemMenuItem,
  type SystemShell,
  type SystemStack,
  type SystemTabs,
} from "./system.ts";
import type { Device, ShellApp } from "./types.ts";
import { useHeight, useWidth } from "./useWidth.ts";

import "../overlay/floating.css";
import "../menu/menu.css";
import "./org-switcher.css";
import "./shell.css";

/** What an app shows in its column. */
export interface AppView {
  /** What the app shows: a channel, a folder, a record. */
  readonly title: string;
  /** Its navigation, for the title's panel in a narrow column. */
  readonly navigator?: ReactNode;
  /** The column width below which the navigation is the title's panel, if not 900 px. */
  readonly navigatorBelow?: number;
  /**
   * Whether the app draws its own bar across the top on the iPhone, with its screens in a
   * [`Stack`]. The column's header, with its title and close button, is then left out there:
   * the bar at the foot changes apps (decision 0120).
   */
  readonly ownBar?: boolean;
  readonly content: ReactNode;
  /**
   * Inside iOS's own shell (decision 0127): what the app shows as levels, each a screen of the
   * system's navigation stack, where its content would otherwise show its places as a panel.
   * Without them the app is one screen.
   */
  readonly levels?: AppLevels;
}

/** One of an app's levels: its places, a list, an item. */
export interface AppLevel {
  /** The same id is the same screen. An id that names what it shows, as `item.<id>`, makes
   * another item a screen of its own. Letters, digits, `.`, `_` and `-`. */
  readonly id: string;
  /** What the level shows, in the system's bar; the way back to it is named so. */
  readonly title: string;
  /** A state it is in, under the title in the system's bar: a document's "Suggesting" (decision 0149). */
  readonly subtitle?: string;
  readonly content: ReactNode;
  /** Something to do, such as a conversation or a document, rather than a place to choose from:
   * the tab bar gives way on it (decision 0124). */
  readonly task?: boolean;
  /**
   * The level's own items in the system's bar, for what is open on it, as a document's Share
   * (decision 0130). Close is shown only where there is no back button to close it by: in the
   * detail column of two.
   */
  readonly items?: readonly AppItem[];
  /** The commands of the level's "…" menu, which the system draws. */
  readonly menu?: readonly AppMenuItem[];
}

/** One of a level's own items of the system's bar. */
export interface AppItem {
  readonly id: Exclude<SystemItemId, "ask" | "account" | "compose" | "add">;
  /** Read by VoiceOver, and shown in the system's menu when the bar is short of room. */
  readonly title: string;
  readonly run: () => void;
}

/** One command of a level's "…" menu, or with `items` a submenu of them (decision 0146). */
export interface AppMenuItem {
  /** Letters, digits, `.`, `_` and `-`. */
  readonly id: string;
  readonly title: string;
  readonly enabled?: boolean;
  /** Whether it is on, shown with a checkmark, as Suggest Changes while suggesting (decision 0149). */
  readonly checked?: boolean;
  /** What choosing it does; a submenu's is never chosen. */
  readonly run?: () => void;
  /** A submenu's commands, which hold none of their own. */
  readonly items?: readonly AppMenuItem[];
}

/** An app's levels, the first at the bottom, and going back among them. */
export interface AppLevels {
  readonly levels: readonly AppLevel[];
  /**
   * The person went back, and `depth` levels are left: the app shows the one in front. With
   * `keepsChosen`, they went back in the list's column of two, and what is chosen stays in the
   * column beside it: the app keeps its item's levels after the `depth` it has left.
   */
  readonly back: (depth: number, keepsChosen: boolean) => void;
  /** What the app draws over whichever level is in front: its sheets and dialogs. */
  readonly around?: ReactNode;
  /**
   * Where the app is among its levels, written so that `go` can take the app there again in
   * another page: in two columns the detail column's page follows the main page by it, and the
   * main page follows the detail's (decision 0128). An app without it is one column.
   */
  readonly location?: string;
  /** Takes the app to a `location` it wrote. */
  readonly go?: (location: string) => void;
  /**
   * How many times the person has chosen something in the app's list, counted up on each
   * choice, the one already chosen included. Where the list lies over what is chosen, on an
   * iPad or the iPhone Duo held upright, each choice puts it away (decision 0131).
   */
  readonly chosen?: number;
  /** What the detail column says while nothing is chosen in it. */
  readonly nothing?: string;
  /**
   * The app's way to make something new, as an item of the system's bar: on iOS there is no
   * menu bar to hold it (decision 0128). A message is written, so `compose`; a document or an
   * issue is added, so `add`.
   */
  readonly create?: AppCreate;
}

/** Something new the app makes, from the system's bar. */
export interface AppCreate {
  /** What the item is called, as its menu command is: New Message, New Issue. */
  readonly title: string;
  readonly kind: "compose" | "add";
  readonly run: () => void;
}

export interface ShellProps {
  readonly apps: readonly ShellApp[];
  readonly state: ShellState;
  readonly onAction: (action: ShellAction) => void;
  readonly switcher: Omit<OrgSwitcherProps, "device">;
  readonly device: Device;
  /** Opens the Ask box (spec 8.9); without it the bar has none. */
  readonly onAsk?: () => void;
  /** What the Ask box shows while open: the quick switcher (decision 0078). */
  readonly askPanel?: AskPanel;
  readonly renderApp: (app: ShellApp) => AppView;
  /** Banners across the top of the workspace, under the bar: refused changes, a device signed out. */
  readonly notices?: ReactNode;
  /** On the Mac, whether the bar makes room for the window's controls: not in full screen. */
  readonly windowControls?: boolean;
  /**
   * On iOS and iPadOS, the system's own shell (decision 0126). The page then draws no bar and
   * one app: the shell tells the system its tabs and the bar of the app in front, and follows
   * what the person chooses there. `device` is only how the device is named.
   */
  readonly system?: SystemShell;
}

/** Shell state held in React, starting with `pinned` in the bar and `open` open. */
export function useShellState(
  pinned: readonly string[],
  open: readonly string[] = [],
  mode: Mode = "focus",
): [ShellState, (action: ShellAction) => void] {
  return useReducer(shellReducer, undefined, () =>
    initialShell(pinned, open, mode),
  );
}

export function Shell(props: ShellProps): ReactNode {
  return props.system === undefined ? (
    <OwnShell {...props} />
  ) : (
    <SystemsShell {...props} system={props.system} />
  );
}

/**
 * The shell inside iOS's own (decisions 0126 and 0127): one app, with no bar and no header of
 * the page's. The system's tab bar changes apps. Where the app would show its places as a
 * panel, its levels (its places, a list, an item) are the screens of the system's navigation
 * stack, each with its title and its way back in the system's bar; elsewhere it is one screen.
 * Every bar has two items: Ask, and the person, with their orgs.
 */
function SystemsShell({
  apps,
  state,
  onAction,
  switcher,
  device,
  onAsk,
  askPanel,
  renderApp,
  notices,
  system,
}: ShellProps & { readonly system: SystemShell }): ReactNode {
  const t = useStrings();
  const { chrome } = system;
  const byId = new Map(apps.map((app) => [app.id, app]));
  const app = state.focused === null ? undefined : byId.get(state.focused);
  const view = app === undefined ? undefined : renderApp(app);
  const anchor = useRef<HTMLSpanElement>(null);
  const [account, setAccount] = useState(false);
  // An app with levels is the system's stack at every width (decision 0127), in one column or
  // two (decision 0128). Never by the column's width, which changes as the bars do: the system
  // says how many columns the room allows, by the window's size.
  const stacked = view?.levels !== undefined;
  // Two columns where the room allows and the app can be followed into the other page
  // (decision 0128). The main page draws the list's levels and describes them all; the detail
  // column's page draws the rest.
  const split =
    system.columns === 2 && stacked && view?.levels?.location !== undefined;
  const column: ColumnSystem = useMemo(
    () => ({ stacked, beside: split }),
    [stacked, split],
  );
  const focused = state.focused;

  // The tab last in front. An app that is no tab, as Search is, shows under it.
  const [under, setUnder] = useState<string | null>(null);
  // The tabs. Sent when they differ, though they are described on every render.
  const tabs = systemTabs(apps, state, system.counts, under);
  const front = tabs.front;
  useEffect(() => {
    if (front !== null) setUnder(front);
  }, [front]);
  const tabsJson = JSON.stringify(tabs);
  useEffect(() => {
    chrome.tabs(JSON.parse(tabsJson) as SystemTabs);
  }, [chrome, tabsJson]);
  // Leaving, as when the last org is removed, takes the bar away.
  useEffect(() => () => chrome.tabs(NO_TABS), [chrome]);
  // The system always has a tab in front, so the shell has an app in front.
  const first = tabs.tabs[0]?.id;
  useEffect(() => {
    if (focused === null && first !== undefined) {
      onAction({ type: "focus", app: first });
    }
  }, [focused, first, onAction]);

  // Every screen's bar: the app's way to make something new, Ask, and the person.
  const person =
    switcher.person === ""
      ? (switcher.orgs.find((o) => o.id === switcher.current)?.name ?? "")
      : switcher.person;
  const create = view?.levels?.create;
  const items: SystemItem[] =
    create === undefined ? [] : [{ id: create.kind, title: create.title }];
  if (onAsk !== undefined) {
    items.push({ id: "ask", title: t("system-ask") });
  }
  if (person !== "") {
    items.push({ id: "account", title: person });
  }

  // The levels of the tab in front: the app's, or the app as one screen.
  // Each id names its app too: every app calls its first screen its places, and a screen of one
  // app must never be taken for another's, in a tab or in what is drawn (decision 0127).
  const levels: readonly AppLevel[] =
    app === undefined || view === undefined
      ? []
      : stacked && view.levels !== undefined
        ? view.levels.levels.map((level) => ({
            ...level,
            id: `${app.id}:${level.id}`,
          }))
        : [{ id: `app.${app.id}`, title: view.title, content: view.content }];
  const start = split ? detailStart(levels) : levels.length;
  const detailPage = system.role === "detail";
  const here = detailPage ? levels.slice(start) : levels.slice(0, start);
  const after = detailPage ? [] : levels.slice(start);
  const shown = useSystemStack(chrome, front, here, items, {
    after,
    split,
    nothing: view?.levels?.nothing ?? "",
    chosen: view?.levels?.chosen ?? 0,
  });

  // What the person chooses in the system's bars, against the shell as it is then.
  const chosen = useRef({
    onAction,
    onAsk,
    askPanel,
    front,
    back: view?.levels?.back,
    listLevels: start,
    split,
    create,
    here,
  });
  chosen.current = {
    onAction,
    onAsk,
    askPanel,
    front,
    back: view?.levels?.back,
    listLevels: start,
    split,
    create,
    here,
  };
  useEffect(
    () =>
      chrome.onTab((id) => {
        const now = chosen.current;
        // A tap on the system's bar never reaches the page, so what the page had open over
        // the app that was in front would stay: it is closed here.
        setAccount(false);
        if (now.askPanel?.isOpen === true) now.askPanel.onClose();
        now.onAction({ type: "focus", app: id });
      }),
    [chrome],
  );
  useEffect(
    () =>
      chrome.onItem((id) => {
        if (id === "ask") {
          setAccount(false);
          chosen.current.onAsk?.();
        } else if (id === "account") {
          const panel = chosen.current.askPanel;
          if (panel?.isOpen === true) panel.onClose();
          setAccount(true);
        } else if (id === chosen.current.create?.kind) {
          setAccount(false);
          chosen.current.create.run();
        } else {
          // A level's own item or command: the nearest the front that has it. Events of the
          // detail column's bar come to its page, so each page finds its own (decision 0130).
          for (const level of [...chosen.current.here].reverse()) {
            const run =
              level.items?.find((item) => item.id === id)?.run ??
              level.menu?.flatMap((entry) => [entry, ...(entry.items ?? [])]).find((entry) => entry.id === id)?.run;
            if (run !== undefined) {
              setAccount(false);
              run();
              return;
            }
          }
        }
      }),
    [chrome],
  );
  useEffect(
    () =>
      chrome.onBack((tab, depth) => {
        const now = chosen.current;
        // In two columns, going back in the list's column leaves what is chosen beside it, as
        // Apple's Mail does (decision 0128).
        if (tab === now.front)
          now.back?.(depth, now.split && depth < now.listLevels);
        setPeek(null);
      }),
    [chrome],
  );
  // A swipe back to a level the system has no picture of shows that level for now, as the
  // screen slides in, and goes back only once let go of (Aaron, 2026-11-29).
  const [peek, setPeek] = useState<{ readonly tab: string; readonly depth: number } | null>(null);
  useEffect(
    () =>
      chrome.onPeek((tab, depth) => {
        setPeek(depth === null || tab !== chosen.current.front ? null : { tab, depth });
      }),
    [chrome],
  );
  const closeAccount = useCallback(() => setAccount(false), []);
  // The levels' element as React gives it, so the guard below follows a new one.
  const [levelsElement, setLevelsElement] = useState<HTMLDivElement | null>(null);
  useTapsOnly(levelsElement, stacked);

  return (
    <div
      className="cl-shell"
      data-chrome="system"
      data-sidebar={(split && !detailPage) || undefined}
    >
      {/* Where the system's bar ends: what its items open hangs from here, clear of the bar. */}
      <span ref={anchor} className="cl-shell-anchor" />
      <main className="cl-workspace">
        {notices === undefined ? null : (
          <div className="cl-workspace-notices">{notices}</div>
        )}
        {app === undefined || view === undefined ? (
          <p className="cl-workspace-empty">
            {t(apps.length === 0 ? "workspace-no-apps" : "workspace-none-open")}
          </p>
        ) : (
          <div
            className="cl-workspace-columns"
            style={{ "--shell-fit": 1 } as CSSProperties}
          >
            <Column
              key={app.id}
              app={app}
              title={view.title}
              {...(view.navigator === undefined
                ? {}
                : { navigator: view.navigator })}
              {...(view.navigatorBelow === undefined
                ? {}
                : { navigatorBelow: view.navigatorBelow })}
              focused
              split={false}
              system={column}
              onFocus={() => {}}
              onClose={() => {}}
            >
              {stacked ? (
                <div ref={setLevelsElement} className="cl-levels">
                  {shown.map((level, index) => {
                    const ahead =
                      peek !== null && peek.tab === front && peek.depth <= shown.length
                        ? peek.depth - 1
                        : shown.length - 1;
                    const inFront = index === ahead;
                    // Each level stays drawn, so going back finds it as it was left: where it
                    // was scrolled to, and what was chosen in it. Only the one in front shows.
                    return (
                      <div
                        key={level.id}
                        className="cl-level"
                        data-front={inFront || undefined}
                        inert={!inFront}
                        aria-hidden={!inFront || undefined}
                      >
                        {level.content}
                      </div>
                    );
                  })}
                  {view.levels?.around}
                </div>
              ) : (
                view.content
              )}
            </Column>
          </div>
        )}
      </main>
      <AskPopover
        panel={askPanel}
        trigger={anchor}
        placement="bottom end"
        label={t("system-ask")}
      />
      <Popover
        className="cl-floating cl-menu-popover cl-org-switcher"
        aria-label={person}
        triggerRef={anchor}
        placement="bottom end"
        offset={4}
        isOpen={account}
        onOpenChange={setAccount}
      >
        <OrgSwitcherPanel
          {...switcher}
          device={device}
          onClose={closeAccount}
        />
      </Popover>
    </div>
  );
}

/** How far a finger may move and still tap, in CSS pixels: about the system's own allowance. */
const TAP_SLOP = 10;

/**
 * Sent to the page by iOS's shell as a swipe of the system's begins, as a swipe back does. WebKit
 * calls the page's touch off only some time after, and meanwhile a slow swipe back held on a row
 * for a long press, which chose it (Aaron, 2026-11-29). A touch in progress is called off.
 */
export const SYSTEM_GESTURE = "scribant:system-gesture";

/**
 * A finger that moves further than a tap allows is scrolling or swiping, and what it began on
 * is not pressed (Aaron, 2026-11-26). The lists press a row when a touch lifts inside it, however
 * far it moved; and a swipe across a page that does not scroll that way is never called off by
 * the browser. So once a touch has moved too far, its lifting is turned into a cancel before
 * anything inside sees it. A mouse is left alone: it drags.
 */
function useTapsOnly(element: HTMLElement | null, on: boolean): void {
  useEffect(() => {
    if (!on || element === null) return;
    const starts = new Map<
      number,
      {
        readonly x: number;
        readonly y: number;
        readonly target: EventTarget | null;
        readonly primary: boolean;
        moved: boolean;
      }
    >();
    const down = (event: PointerEvent): void => {
      if (event.pointerType === "touch")
        starts.set(event.pointerId, {
          x: event.clientX,
          y: event.clientY,
          target: event.target,
          primary: event.isPrimary,
          moved: false,
        });
    };
    const callOff = (
      target: EventTarget,
      pointerId: number,
      primary: boolean,
      x: number,
      y: number,
    ): void => {
      target.dispatchEvent(
        new PointerEvent("pointercancel", {
          bubbles: true,
          composed: true,
          pointerId,
          pointerType: "touch",
          isPrimary: primary,
          clientX: x,
          clientY: y,
        }),
      );
    };
    const move = (event: PointerEvent): void => {
      const start = starts.get(event.pointerId);
      if (
        start !== undefined &&
        Math.hypot(event.clientX - start.x, event.clientY - start.y) > TAP_SLOP
      )
        start.moved = true;
    };
    const up = (event: PointerEvent): void => {
      const start = starts.get(event.pointerId);
      starts.delete(event.pointerId);
      if (start?.moved !== true || event.target === null) return;
      event.stopPropagation();
      event.preventDefault();
      callOff(event.target, event.pointerId, event.isPrimary, event.clientX, event.clientY);
    };
    const cancel = (event: PointerEvent): void => {
      starts.delete(event.pointerId);
    };
    // The system has the touch: what it began on is called off at once. WebKit calls it off only
    // later, and a press held that long had become a long press, which chose the row.
    const swiped = (): void => {
      for (const [pointerId, start] of [...starts]) {
        start.moved = true;
        if (start.target !== null)
          callOff(start.target, pointerId, start.primary, start.x, start.y);
      }
    };
    window.addEventListener(SYSTEM_GESTURE, swiped);
    element.addEventListener("pointerdown", down, true);
    element.addEventListener("pointermove", move, true);
    element.addEventListener("pointerup", up, true);
    element.addEventListener("pointercancel", cancel, true);
    return () => {
      element.removeEventListener("pointerdown", down, true);
      element.removeEventListener("pointermove", move, true);
      element.removeEventListener("pointerup", up, true);
      element.removeEventListener("pointercancel", cancel, true);
      window.removeEventListener(SYSTEM_GESTURE, swiped);
    };
  }, [element, on]);
}

/**
 * Keeps a tab's stack in the system's in step with the levels the app shows (decision 0127),
 * and returns the levels to draw.
 *
 * When the level in front is to change, the levels drawn stay as they were until the system
 * has laid a picture of them over the page; then the new ones are drawn, and once they are on
 * the screen the system is told, and pushes or pops. So a screen the person leaves keeps a
 * picture of itself, and the screen that comes in shows its own level from the first frame.
 */
/** In two columns, what the main page describes beyond what it draws (decision 0128). */
interface Beyond {
  /** The detail column's levels, which the other page draws. */
  readonly after: readonly AppLevel[];
  /** Whether there are two columns. */
  readonly split: boolean;
  /** What the detail column says while nothing is chosen in it. */
  readonly nothing: string;
  /** How many times the person has chosen something in the list. */
  readonly chosen: number;
}

/**
 * A level as the system is told it: its own items, then the shell's, and its menu (decision
 * 0130). The shell's are where they are wanted and leave room elsewhere, as the title needs
 * (Aaron, 2026-11-26): Ask and the person on the app's first screen alone, and the way to make
 * something new on its places and lists, not on something open. Close is kept only in the
 * detail column of two, where there is no back button.
 */
function described(
  level: AppLevel,
  items: readonly SystemItem[],
  at: number | null,
): SystemLevel {
  const beside = at === null;
  const own = (level.items ?? [])
    .filter((item) => beside || item.id !== "close")
    .map((item) => ({ id: item.id, title: item.title }));
  const shell = items.filter((item) =>
    item.id === "ask" || item.id === "account"
      ? at === 0
      : level.task !== true && !beside,
  );
  const entry = (from: AppMenuItem): SystemMenuItem => ({
    id: from.id,
    title: from.title,
    enabled: from.enabled !== false,
    ...(from.checked === true ? { checked: true } : {}),
    ...(from.items === undefined || from.items.length === 0 ? {} : { items: from.items.map(entry) }),
  });
  const menu = (level.menu ?? []).map(entry);
  return {
    id: level.id,
    title: level.title,
    ...(level.subtitle === undefined || level.subtitle === "" ? {} : { subtitle: level.subtitle }),
    items: [...own, ...shell],
    ...(menu.length === 0 ? {} : { menu }),
    task: level.task === true,
  };
}

function useSystemStack(
  chrome: SystemChrome,
  tab: string | null,
  levels: readonly AppLevel[],
  items: readonly SystemItem[],
  beyond: Beyond,
): readonly AppLevel[] {
  const t = useStrings();
  const ids = levels.map((level) => level.id);
  const key = `${tab ?? ""}|${ids.join("/")}`;
  const [shown, setShown] = useState<{
    readonly tab: string | null;
    readonly ids: readonly string[];
  }>({ tab, ids });
  // Each level's content as last given: a level the app has let go of is still drawn until the
  // system has covered it.
  const known = useRef(new Map<string, AppLevel>());
  for (const level of levels) known.current.set(level.id, level);

  const latest = useRef({ tab, ids, shown });
  latest.current = { tab, ids, shown };
  useEffect(() => {
    const { tab: wantedTab, ids: wanted, shown: now } = latest.current;
    if (now.tab === wantedTab && now.ids.join("/") === wanted.join("/")) return;
    let current = true;
    const show = (): void => {
      if (current) setShown({ tab: wantedTab, ids: wanted });
    };
    // Another level in front of the same tab: covered first. Another tab, or its first
    // levels, are drawn at once: the system moves the page to that tab's screen itself.
    if (
      wantedTab !== null &&
      now.tab === wantedTab &&
      now.ids.length > 0 &&
      now.ids.at(-1) !== wanted.at(-1)
    ) {
      chrome.cover(wantedTab).then(show, show);
    } else {
      show();
    }
    return () => {
      current = false;
    };
  }, [chrome, key]);

  const drawn = shown.ids.flatMap((id) => {
    const level =
      levels.find((l) => l.id === id) ??
      (shown.tab === tab ? known.current.get(id) : undefined);
    return level === undefined ? [] : [level];
  });
  // What is no longer drawn or wanted is let go.
  useEffect(() => {
    const keep = new Set([...shown.ids, ...ids]);
    for (const id of known.current.keys()) {
      if (!keep.has(id)) known.current.delete(id);
    }
  });

  // Once drawn, the system is told: after the frame is on the screen, so that the screen it
  // pushes shows the level drawn and not the one before. A title that changes is told too. In
  // two columns the detail column's levels follow, with no items: the bar's items stand once,
  // over the list.
  const now = shown.tab === tab;
  const after = now ? beyond.after : [];
  const description =
    shown.tab === null
      ? null
      : JSON.stringify({
          tab: shown.tab,
          levels: [
            ...drawn.map((level, at) => described(level, items, at)),
            ...after.map((level) => described(level, [], null)),
          ],
          detail: now && beyond.split ? drawn.length : null,
          nothing: beyond.nothing,
          chosen: beyond.chosen,
          sidebar: t("system-show-sidebar"),
        } satisfies SystemStack);
  useEffect(() => {
    if (description === null) return;
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() =>
        chrome.stack(JSON.parse(description) as SystemStack),
      );
    });
    return () => cancelAnimationFrame(frame);
  }, [chrome, description]);
  return drawn;
}

function OwnShell({
  apps,
  state,
  onAction,
  switcher,
  device: platform,
  onAsk,
  askPanel,
  renderApp,
  notices,
  windowControls = true,
}: ShellProps): ReactNode {
  const t = useStrings();
  const root = useRef<HTMLDivElement>(null);
  const rootWidth = useWidth(root);
  const rootHeight = useHeight(root);
  const device = layoutFor(platform, rootWidth, rootHeight);
  // An iPhone wide enough for the iPad's layout shows two panes and no more: what an app lists
  // beside what is chosen, with the app's places in its title (Aaron, decision 0123).
  const pair = platform === "iphone" && device === "ipad";
  const workspace = useRef<HTMLDivElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const width = useWidth(workspace);
  const fit =
    state.mode === "split" && device !== "iphone" && width > 0
      ? columnsThatFit(width)
      : 1;
  const split = fit > 1 && state.columns.length > 1;
  const [first, setFirst] = useState(0);

  const byId = new Map(apps.map((app) => [app.id, app]));
  const focusedIndex =
    state.focused === null ? -1 : state.columns.indexOf(state.focused);
  const shown = split
    ? firstVisible(state.columns.length, fit, first, focusedIndex)
    : 0;
  const onScreen = split
    ? state.columns.slice(shown, shown + fit)
    : state.focused === null
      ? []
      : [state.focused];

  // Keep the focused column on screen: scroll by whole columns, as little as needed.
  useLayoutEffect(() => {
    const element = scroller.current;
    if (!split || element === null) {
      return;
    }
    const step = element.scrollWidth / state.columns.length;
    if (Math.round(element.scrollLeft / step) !== shown) {
      element.scrollTo({ left: shown * step, behavior: "instant" });
    }
    if (shown !== first) {
      setFirst(shown);
    }
  }, [split, shown, first, state.columns.length]);

  // Scrolling moves the columns on screen. A focused column scrolled off screen hands focus to
  // the nearest one still on screen, so the focused app is always one the person can see.
  const onScroll = (): void => {
    const element = scroller.current;
    if (element === null || state.columns.length === 0) {
      return;
    }
    const last = Math.max(0, state.columns.length - fit);
    const scrolled = Math.min(
      last,
      Math.round(
        element.scrollLeft / (element.scrollWidth / state.columns.length),
      ),
    );
    if (scrolled === first) {
      return;
    }
    if (
      focusedIndex >= 0 &&
      (focusedIndex < scrolled || focusedIndex >= scrolled + fit)
    ) {
      const nearest =
        state.columns[focusedIndex < scrolled ? scrolled : scrolled + fit - 1];
      if (nearest !== undefined) {
        onAction({ type: "focus", app: nearest });
      }
    }
    setFirst(scrolled);
  };

  const columns = split ? state.columns : onScreen;
  const bar = (
    <AppBar
      apps={apps}
      state={state}
      onScreen={onScreen}
      onAction={onAction}
      switcher={switcher}
      device={device}
      windowControls={windowControls}
      {...(onAsk === undefined ? {} : { onAsk })}
      {...(askPanel === undefined ? {} : { askPanel })}
    />
  );

  return (
    <div
      ref={root}
      className="cl-shell"
      data-device={device}
    >
      {device !== "iphone" && bar}
      <main ref={workspace} className="cl-workspace">
        {notices === undefined ? null : (
          <div className="cl-workspace-notices">{notices}</div>
        )}
        {columns.length === 0 ? (
          <p className="cl-workspace-empty">
            {t(apps.length === 0 ? "workspace-no-apps" : "workspace-none-open")}
          </p>
        ) : (
          <div
            ref={scroller}
            className="cl-workspace-columns"
            style={{ "--shell-fit": split ? fit : 1 } as CSSProperties}
            onScroll={split ? onScroll : undefined}
          >
            {columns.map((id) => {
              const app = byId.get(id);
              if (app === undefined) {
                return null;
              }
              const view = renderApp(app);
              const origin = state.origins[id];
              const from =
                origin === undefined ? undefined : byId.get(origin)?.name;
              return (
                <Column
                  key={id}
                  app={app}
                  title={view.title}
                  {...(view.navigator === undefined
                    ? {}
                    : { navigator: view.navigator })}
                  {...(from === undefined ? {} : { from })}
                  focused={state.focused === id}
                  split={split}
                  pair={pair}
                  {...(view.navigatorBelow === undefined
                    ? {}
                    : { navigatorBelow: view.navigatorBelow })}
                  bare={device === "iphone" && view.ownBar === true}
                  onFocus={() => {
                    if (state.focused !== id) {
                      onAction({ type: "focus", app: id });
                    }
                  }}
                  onClose={() => onAction({ type: "close", app: id })}
                >
                  {view.content}
                </Column>
              );
            })}
          </div>
        )}
      </main>
      {device === "iphone" && bar}
    </div>
  );
}
