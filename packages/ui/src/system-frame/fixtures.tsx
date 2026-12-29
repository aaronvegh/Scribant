/**
 * A stand-in for iOS's own bars, for the mockups (decision 0132). On iOS the system draws the
 * status bar, the navigation bar and the tab bar, in Liquid Glass, over the page; the page draws
 * none of them, and tells the system what they show (decisions 0126 to 0129). A story has no
 * system round it, so this draws them as iOS 26 does, from the very description the shell gives
 * the system, so that a mockup shows the page under bars that look like the real ones.
 *
 * In two columns there are two pages, as in the app: the main page in the list's column, a
 * panel of its own, and the detail column's page beside it or under it (decision 0131).
 *
 * It is a picture, not the system: glass is a blur and a tint here, the sizes are the iPhone 17's
 * as its simulator measures them, and the symbols are Lucide's in place of SF Symbols. What the
 * system really does is seen on a device.
 */

import {
  Archive,
  BatteryFull,
  ChevronLeft,
  ChevronRight,
  CircleUserRound,
  Ellipsis,
  History,
  MessageSquare,
  PanelLeft,
  Info,
  Plus,
  Share,
  Signal,
  Sparkles,
  SquarePen,
  Star,
  Trash2,
  Users,
  Wifi,
  X,
  type LucideIcon,
} from "lucide-react";
import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";

import type {
  SystemChrome,
  SystemItem,
  SystemLevel,
  SystemStack,
  SystemTabs,
} from "../shell/system.ts";
import type { ShellApp } from "../shell/types.ts";

import "./system-frame.css";

/**
 * Where the system stands its bars: along the top and bottom (an iPhone, and the iPhone Duo's
 * inner display upright), down the trailing side (the Duo closed, and its inner display held
 * sideways), or at the top (an iPad).
 */
export type FrameBars = "bottom" | "side" | "top";

/**
 * How the room lays out the list and what is chosen (decisions 0128 and 0131): one column (the
 * iPhone, the Duo closed); the list beside what is chosen, as a panel of its own (the Duo held
 * sideways, the iPad on its side); or what is chosen at the whole width, the list sliding over it
 * (the Duo's inner display upright, the iPad upright).
 */
export type FrameArrangement = "one" | "beside" | "over";

/** An item of a bar as the stand-in draws it: one the contract has, or one it is to have. */
export interface FrameItem {
  readonly id: string;
  readonly title: string;
}

/** The symbol for each item of a bar, as the app names them to the system (`symbols.ts`). */
const SYMBOLS: Readonly<Record<string, LucideIcon>> = {
  ask: Sparkles,
  account: CircleUserRound,
  compose: SquarePen,
  add: Plus,
  people: Users,
  star: Star,
  info: Info,
  archive: Archive,
  delete: Trash2,
  more: Ellipsis,
  share: Share,
  comments: MessageSquare,
  versions: History,
  close: X,
};

/** A stand-in for the system's side of the shell: what the shell tells it, and the person's taps back. */
export interface StandIn {
  readonly chrome: SystemChrome;
  readonly tabs: SystemTabs;
  readonly stacks: Readonly<Record<string, SystemStack>>;
  readonly choose: (tab: string) => void;
  readonly press: (item: string) => void;
  readonly back: (tab: string, depth: number) => void;
}

/** The system's side, as a story keeps it: it hears the shell, and the frame's bars answer it. */
export function useStandIn(): StandIn {
  const [tabs, setTabs] = useState<SystemTabs>({ tabs: [], front: null });
  const [stacks, setStacks] = useState<Readonly<Record<string, SystemStack>>>(
    {},
  );
  const handlers = useMemo(
    () => ({
      tab: new Set<(id: string) => void>(),
      item: new Set<(id: string) => void>(),
      back: new Set<(tab: string, depth: number) => void>(),
    }),
    [],
  );
  const chrome = useMemo((): SystemChrome => {
    const listen = <T,>(set: Set<T>, handler: T): (() => void) => {
      set.add(handler);
      return () => void set.delete(handler);
    };
    return {
      tabs: setTabs,
      stack: (next) => setStacks((now) => ({ ...now, [next.tab]: next })),
      cover: () => Promise.resolve(),
      onTab: (handler) => listen(handlers.tab, handler),
      onItem: (handler) => listen(handlers.item, handler),
      onBack: (handler) => listen(handlers.back, handler),
      onPeek: () => () => {},
    };
  }, [handlers]);
  const choose = useCallback(
    (id: string) => handlers.tab.forEach((h) => h(id)),
    [handlers],
  );
  const press = useCallback(
    (id: string) => handlers.item.forEach((h) => h(id)),
    [handlers],
  );
  const back = useCallback(
    (tab: string, depth: number) => handlers.back.forEach((h) => h(tab, depth)),
    [handlers],
  );
  return { chrome, tabs, stacks, choose, press, back };
}

export interface SystemFrameProps {
  readonly standIn: StandIn;
  readonly bars: FrameBars;
  readonly arrangement?: FrameArrangement;
  /** The org's apps, for each tab's symbol. */
  readonly apps: readonly ShellApp[];
  /** The first screen's title drawn large under the bar, as Apple's Mail and Messages draw theirs. */
  readonly largeTitle?: boolean;
  /**
   * Items a screen is to have that the contract does not carry yet, by the screen's id: a
   * conversation's people, star and details, which the iOS shell's own work is adding.
   */
  readonly items?: Readonly<Record<string, readonly FrameItem[]>>;
  /** Over what is chosen, whether the list is out over it at first, as by the system's sidebar button. */
  readonly listOut?: boolean;
  /** The main page: the whole screen in one column, the list's column in two. */
  readonly children: ReactNode;
  /** The detail column's page, in two columns (decision 0128). */
  readonly detail?: ReactNode;
  /**
   * The keyboard is up, as while words are written: every page ends at it (decision 0131), and
   * the tab bar is under it.
   */
  readonly keyboard?: boolean;
}

/** The keyboard's rows of letters, as the stand-in draws them. */
const KEYS = ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"] as const;

/** A picture of iOS's keyboard, with its letters: what the page ends at while words are written. */
function Keyboard(): ReactNode {
  return (
    <div className="story-frame-glass story-frame-keyboard" aria-hidden="true">
      {KEYS.map((row, index) => (
        <div key={row} className="story-frame-keys">
          {index === 2 && <span className="story-frame-key" data-wide>⇧</span>}
          {[...row].map((key) => (
            <span key={key} className="story-frame-key">
              {key}
            </span>
          ))}
          {index === 2 && <span className="story-frame-key" data-wide>⌫</span>}
        </div>
      ))}
      <div className="story-frame-keys">
        <span className="story-frame-key" data-wide>
          123
        </span>
        <span className="story-frame-key" data-space>
          space
        </span>
        <span className="story-frame-key" data-wide>
          return
        </span>
      </div>
    </div>
  );
}

/** One column's navigation bar: the way back, the title and the items. */
function Bar({
  levels,
  depth,
  stack,
  back,
  press,
  items,
  large,
  side,
  leading,
  label,
}: {
  readonly levels: readonly SystemLevel[];
  /** How many levels are left when this bar's way back is taken. */
  readonly depth: number;
  readonly stack: SystemStack | undefined;
  readonly back: StandIn["back"];
  readonly press: StandIn["press"];
  readonly items: readonly (SystemItem | FrameItem)[];
  readonly large: boolean;
  /** The bars stand down the side: the items are in the rail, not here. */
  readonly side: boolean;
  /** A button before the title in place of the way back: the system's sidebar button. */
  readonly leading?: ReactNode;
  readonly label: string;
}): ReactNode {
  const top = levels.at(-1);
  const under = levels.at(-2);
  return (
    <div className="story-frame-navigation" role="group" aria-label={label}>
      <div className="story-frame-navigation-row">
        {stack !== undefined && under !== undefined ? (
          <button
            type="button"
            className="story-frame-glass story-frame-back"
            aria-label={`Back to ${under.title}`}
            onClick={() => back(stack.tab, depth)}
          >
            <ChevronLeft className="story-frame-symbol" aria-hidden="true" />
          </button>
        ) : (
          (leading ?? <span className="story-frame-spacer" />)
        )}
        <span className="story-frame-title" data-hidden={large || undefined}>
          {top?.title}
          {/* iOS 26's subtitle, under the title (decision 0149). */}
          {top?.subtitle !== undefined && top.subtitle !== "" && <span className="story-frame-subtitle">{top.subtitle}</span>}
        </span>
        {!side && items.length > 0 ? (
          <Items items={items} press={press} />
        ) : (
          <span className="story-frame-spacer" />
        )}
      </div>
      {large && <span className="story-frame-large-title">{top?.title}</span>}
    </div>
  );
}

/** A bar's items, in one capsule of glass. */
function Items({
  items,
  press,
}: {
  readonly items: readonly (SystemItem | FrameItem)[];
  readonly press: StandIn["press"];
}): ReactNode {
  return (
    <span className="story-frame-glass story-frame-items">
      {items.map((item) => {
        const Symbol = SYMBOLS[item.id] ?? Info;
        return (
          <button
            key={item.id}
            type="button"
            className="story-frame-item"
            aria-label={item.title}
            onClick={() => press(item.id)}
          >
            <Symbol className="story-frame-symbol" aria-hidden="true" />
          </button>
        );
      })}
    </span>
  );
}

/** The page under the system's bars, with the room they take named for the shell to keep clear of. */
export function SystemFrame({
  standIn,
  bars,
  arrangement = "one",
  apps,
  largeTitle = false,
  items: more = {},
  listOut = false,
  children,
  detail,
  keyboard = false,
}: SystemFrameProps): ReactNode {
  const { tabs, stacks, choose, press, back } = standIn;
  const stack = tabs.front === null ? undefined : stacks[tabs.front];
  const levels = stack?.levels ?? [];
  const two = arrangement !== "one";
  // In two columns the main page says where the detail column's levels start (decision 0128).
  const start = two ? (stack?.detail ?? levels.length) : levels.length;
  const listLevels = levels.slice(0, start);
  const detailLevels = levels.slice(start);
  const itemsOf = (
    level: SystemLevel | undefined,
  ): readonly (SystemItem | FrameItem)[] =>
    level === undefined
      ? []
      : [
          ...(more[level.id] ?? level.items),
          // A level with a menu has the system's "…" item last, which opens it (decision 0130).
          ...((level.menu ?? []).length > 0 ? [{ id: "more", title: "More" }] : []),
        ];
  const listItems = itemsOf(listLevels.at(-1));
  const detailItems = itemsOf(detailLevels.at(-1));
  // The tab bar gives way on a screen to do something in, in one column (decision 0124).
  const task = !two && levels.at(-1)?.task === true;
  const large = largeTitle && !two && levels.length === 1;
  const side = bars === "side";
  // Over what is chosen, the list is out while nothing is chosen, and goes once something is
  // (decision 0131); the sidebar button brings it back.
  // Choosing in the list puts it away, also what is chosen already: the stack counts choices.
  const chosen = detailLevels.at(-1)?.id ?? null;
  const choices = stack?.chosen ?? 0;
  const [out, setOut] = useState(listOut || chosen === null);
  useEffect(() => {
    setOut(listOut || chosen === null);
  }, [chosen, choices, listOut]);
  const listShown = arrangement !== "over" || out;
  const icons = new Map(apps.map((app) => [app.id, app.icon]));
  const sidebar = (
    <button
      type="button"
      className="story-frame-glass story-frame-back"
      aria-label="Show the list"
      aria-expanded={listShown}
      onClick={() => setOut(!out)}
    >
      <PanelLeft className="story-frame-symbol" aria-hidden="true" />
    </button>
  );
  return (
    <div
      className="story-frame"
      data-bars={bars}
      data-arrangement={arrangement}
      data-task={task || undefined}
      data-large={large || undefined}
      data-list={listShown || undefined}
      data-keyboard={keyboard || undefined}
    >
      {two ? (
        <>
          <div className="story-frame-detail">
            {detail}
            {chosen === null && (
              <p className="story-frame-nothing">{stack?.nothing}</p>
            )}
            <Bar
              levels={detailLevels}
              depth={levels.length - 1}
              stack={stack}
              back={back}
              press={press}
              items={detailItems}
              large={false}
              side={side}
              {...(arrangement === "over" ? { leading: sidebar } : {})}
              label="The system's navigation bar of what is chosen (a stand-in)"
            />
          </div>
          {/* Over what is chosen, the screen behind the list is dimmed, and a tap there puts the
              list away (decision 0131). */}
          {arrangement === "over" && listShown && (
            <div
              className="story-frame-dim"
              aria-hidden="true"
              onClick={() => setOut(false)}
            />
          )}
          {/* Kept while it is away, as the app keeps its main page: it is the page that tells
              the system its tabs and its levels. */}
          <div
            className="story-frame-panel"
            hidden={!listShown}
            inert={!listShown}
          >
            <div className="story-frame-page">{children}</div>
            <Bar
              levels={listLevels}
              depth={listLevels.length - 1}
              stack={stack}
              back={back}
              press={press}
              items={listItems}
              large={false}
              side={side}
              label="The system's navigation bar of the list (a stand-in)"
            />
          </div>
        </>
      ) : (
        <>
          <div className="story-frame-page">{children}</div>
          <Bar
            levels={levels}
            depth={levels.length - 1}
            stack={stack}
            back={back}
            press={press}
            items={listItems}
            large={large}
            side={side}
            label="The system's navigation bar (a stand-in)"
          />
        </>
      )}
      <div className="story-frame-status" aria-hidden="true">
        <span className="story-frame-time">9:41</span>
        <span className="story-frame-signals">
          <Signal className="story-frame-signal" />
          <Wifi className="story-frame-signal" />
          <BatteryFull className="story-frame-battery" />
        </span>
      </div>
      {side && (listItems.length > 0 || detailItems.length > 0) && (
        <div
          className="story-frame-rail"
          role="group"
          aria-label="The system's bar items (a stand-in)"
        >
          {listItems.length > 0 && <Items items={listItems} press={press} />}
          {two && detailItems.length > 0 && (
            <Items items={detailItems} press={press} />
          )}
        </div>
      )}
      {tabs.tabs.length > 0 && (
        <div
          className="story-frame-glass story-frame-tabs"
          role="tablist"
          aria-label="The system's tab bar (a stand-in)"
        >
          {tabs.tabs.map((tab) => {
            const Icon = icons.get(tab.id);
            const front = tab.id === tabs.front;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={front}
                className="story-frame-tab"
                onClick={() => choose(tab.id)}
              >
                <span className="story-frame-tab-icon">
                  {Icon !== undefined && (
                    <Icon className="story-frame-symbol" aria-hidden="true" />
                  )}
                </span>
                <span className="story-frame-tab-title">{tab.title}</span>
                {/* After the name, so that the tab reads "Chat 5", over the symbol's corner. */}
                {tab.count !== null && (
                  <span className="story-frame-badge">{tab.count}</span>
                )}
              </button>
            );
          })}
        </div>
      )}
      {keyboard && <Keyboard />}
      <div className="story-frame-indicator" aria-hidden="true" />
    </div>
  );
}

/** The status bar, as the frame draws it over every screen. */
function StatusBar(): ReactNode {
  return (
    <div className="story-frame-status" aria-hidden="true">
      <span className="story-frame-time">9:41</span>
      <span className="story-frame-signals">
        <Signal className="story-frame-signal" />
        <Wifi className="story-frame-signal" />
        <BatteryFull className="story-frame-battery" />
      </span>
    </div>
  );
}

export interface SystemScreenProps {
  /** An iPhone's screen, or an iPad's upright. */
  readonly device?: "iphone" | "ipad";
  /** Over a picture of the camera's: the status bar is drawn light. */
  readonly dark?: boolean;
  readonly children: ReactNode;
}

/**
 * A screen with none of the system's bars but the status bar and the home indicator: a new
 * device's, before it has joined an org and has any tabs (spec 5.3).
 */
export function SystemScreen({ device = "iphone", dark = false, children }: SystemScreenProps): ReactNode {
  return (
    <div className="story-frame" data-bars={device === "ipad" ? "top" : "bottom"} data-screen data-dark={dark || undefined}>
      <div className="story-frame-page">{children}</div>
      <StatusBar />
      <div className="story-frame-indicator" aria-hidden="true" />
    </div>
  );
}

export interface SystemSheetProps {
  /** On an iPhone the sheet rises from the foot to just under the status bar; on an iPad it stands in the middle. */
  readonly device?: "iphone" | "ipad";
  /** The sheet's title, in its bar. */
  readonly title: string;
  /** The title of the screen under this one in the sheet, which the bar's way back returns to. */
  readonly back?: string;
  /** The bar's trailing button, as Settings' Done (decision 0129). */
  readonly done?: string;
  /** The bar's leading button in place of the way back, as a mail's Cancel (decision 0129). */
  readonly cancel?: string;
  /**
   * Whether the page starts under the sheet's bar, as the app's sheet's web view does
   * (`Sheet.swift`), for a page that does not itself keep clear of the bar, as a mail's does
   * not. Without it the page runs under the bar and keeps clear by `--cl-system-top`.
   */
  readonly under?: boolean;
  /** What the sheet is over, dimmed. */
  readonly behind?: ReactNode;
  readonly children: ReactNode;
}

/** A sheet of the system's, as Settings is on iOS (decision 0129): its own bar over its page. */
export function SystemSheet({ device = "iphone", title, back, done, cancel, under = false, behind, children }: SystemSheetProps): ReactNode {
  return (
    <div className="story-frame" data-bars={device === "ipad" ? "top" : "bottom"} data-sheet>
      {behind !== undefined && (
        <div className="story-frame-behind" inert aria-hidden="true">
          {behind}
        </div>
      )}
      <div className="story-frame-dim" aria-hidden="true" />
      <div className="story-frame-sheet" role="dialog" aria-label={title}>
        {/* It scrolls, as the page's web view does, by the keyboard too. */}
        <div className="story-frame-page" role="region" aria-label={`The sheet's page (a stand-in): ${title}`} tabIndex={0} data-under={under || undefined}>
          {children}
        </div>
        <div className="story-frame-navigation" role="group" aria-label="The sheet's navigation bar (a stand-in)">
          <span className="story-frame-grabber" aria-hidden="true" />
          <div className="story-frame-navigation-row">
            {back === undefined ? (
              cancel === undefined ? (
                <span className="story-frame-spacer" />
              ) : (
                <button type="button" className="story-frame-glass story-frame-done">
                  {cancel}
                </button>
              )
            ) : (
              <button type="button" className="story-frame-glass story-frame-back" aria-label={`Back to ${back}`}>
                <ChevronLeft className="story-frame-symbol" aria-hidden="true" />
              </button>
            )}
            <span className="story-frame-title">{title}</span>
            {done === undefined ? (
              <span className="story-frame-spacer" />
            ) : (
              <button type="button" className="story-frame-glass story-frame-done">
                {done}
              </button>
            )}
          </div>
        </div>
      </div>
      <StatusBar />
    </div>
  );
}

/** An item of the stand-in's context menu. */
export interface MenuStandInItem {
  readonly title: string;
  /** Red, as iOS draws Delete. */
  readonly destructive?: boolean;
  /** A submenu, drawn with its chevron, as Remind me's times. */
  readonly submenu?: boolean;
}

export interface SystemContextMenuProps {
  /** What the long press lifted, drawn over the blur as the system lifts it. */
  readonly lifted: ReactNode;
  /** The row across the menu's top: a message's quick reactions, and one to add another. */
  readonly strip?: readonly { readonly glyph: string; readonly label: string }[];
  /** The menu's items, in groups with a line between them. */
  readonly groups: readonly (readonly MenuStandInItem[])[];
  /** The label of the menu, for VoiceOver's stand-in. */
  readonly label: string;
}

/**
 * A stand-in for iOS's own context menu, as a long press opens it (decision 0133): the screen
 * blurred and dimmed behind, what was pressed lifted out of it, the strip of reactions, and the
 * menu under them. Drawn over a `SystemFrame`.
 */
export function SystemContextMenu({ lifted, strip = [], groups, label }: SystemContextMenuProps): ReactNode {
  return (
    <div className="story-frame-press" role="dialog" aria-label={`${label} (a stand-in for the system's context menu)`}>
      <div className="story-frame-press-blur" aria-hidden="true" />
      <div className="story-frame-press-stack">
        <div className="story-frame-press-lifted" inert>
          {lifted}
        </div>
        {strip.length > 0 && (
          <div className="story-frame-press-strip" role="group" aria-label="Reactions">
            {strip.map(({ glyph, label: name }) => (
              <button key={name} type="button" className="story-frame-press-emoji" aria-label={name}>
                {glyph}
              </button>
            ))}
          </div>
        )}
        <div className="story-frame-press-menu" role="menu" aria-label={label}>
          {groups.map((group, g) => (
            <div key={g} className="story-frame-press-group" role="group">
              {group.map((item) => (
                <div key={item.title} role="menuitem" tabIndex={-1} className="story-frame-press-item" data-destructive={item.destructive || undefined}>
                  <span>{item.title}</span>
                  {item.submenu === true && <ChevronRight className="story-frame-symbol" aria-hidden="true" />}
                </div>
              ))}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
