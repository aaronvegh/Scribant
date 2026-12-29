/**
 * A long press as iOS's own context menu (decision 0133). On the Mac a right-click opens a
 * component's menu; under iOS's shell the system's long press does, and the system draws it,
 * lifting what was pressed, blurring the rest, and putting the quick reactions in a row across
 * its top. Its items are the very ones the Mac's menu shows: `MenuItem`, `Submenu`,
 * `MenuSeparator` and `MenuSection`, read rather than drawn.
 *
 * The system asks what is under the finger once the press is long, and the page cannot answer
 * then: it answers over the bridge, not at once. So the menu is given as the press begins. A
 * touch on something with a menu reads its items and gives them to the system, with where the
 * thing stands; a touch on anything else takes the last menu away, which was for something no
 * longer under the finger.
 *
 *     const press = usePressMenu({ label, strip });
 *     <div {...press.pressProps}>…</div>
 *     {press.read(<MenuItem onAction={…}>Rename</MenuItem>)}
 *
 * Where there is no system to give it to (the Mac, a story) `pressProps` is empty and `read`
 * draws nothing: the component's own right-click and long press stand.
 */

import type { LucideIcon } from "lucide-react";
import {
  createContext,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";

import { readMenu, readStrip, type Entry, type PressMenuDescription, type PressRect, type StripEntry } from "./readMenu.ts";

export type { PressMenuDescription, PressMenuItem, PressRect, PressStripItem, StripEntry } from "./readMenu.ts";

/** The system's side: iOS's shell, as the app gives it. */
export interface PressMenuSystem {
  /**
   * Gives the system the menu for what a press began on, and what to call with the id of what
   * the person chooses from it. `null` takes the last one away.
   */
  readonly arm: (menu: PressMenuDescription | null, choose: (id: string) => void) => void;
}

interface Arming {
  readonly system: PressMenuSystem;
  /** Says that `release` now holds the system's menu; the one that held it before lets go. */
  readonly hold: (release: () => void) => void;
}

const ArmingContext = createContext<Arming | null>(null);

/** Touches a component has armed a menu for. */
const claimed = new WeakSet<Event>();

/**
 * Marks an element given `pressProps`. A press is armed as the touch comes down, before the
 * element under the finger sees it, since React Aria's buttons and rows keep a press to
 * themselves; so an element arms only if no element with a menu of its own stands between it
 * and the finger, which arms instead.
 */
const MARK = "data-press-menu";

/** Gives the components inside a system to give their menus to. */
export function PressMenuProvider({ system, children }: { readonly system: PressMenuSystem; readonly children: ReactNode }): ReactNode {
  const holder = useRef<(() => void) | null>(null);
  useEffect(() => {
    // A touch no component claimed is on something with no menu. It is looked at once the touch
    // has reached everything it will: an element may keep it from the document.
    const down = (event: PointerEvent): void => {
      if (event.pointerType !== "touch") return;
      setTimeout(() => {
        if (claimed.has(event)) return;
        const release = holder.current;
        if (release === null) return;
        holder.current = null;
        release();
        system.arm(null, () => {});
      }, 0);
    };
    document.addEventListener("pointerdown", down, { capture: true });
    return () => document.removeEventListener("pointerdown", down, { capture: true });
  }, [system]);
  const arming = useMemo<Arming>(
    () => ({
      system,
      hold: (release) => {
        const before = holder.current;
        holder.current = release;
        if (before !== null && before !== release) before();
      },
    }),
    [system],
  );
  return <ArmingContext value={arming}>{children}</ArmingContext>;
}

/** Whether there is a system to give menus to: under iOS's shell. */
export function useHasPressMenu(): boolean {
  return useContext(ArmingContext) !== null;
}

export interface PressMenuOptions {
  /** The row of small items across the menu's top. At most four show. */
  readonly strip?: readonly StripEntry[];
  /** Whether there is a menu at all, as for a message not yet sent there is not. */
  readonly enabled?: boolean;
  /**
   * Finds what the press is on, within the element given `pressProps`, for a list whose rows
   * share one menu: a row. `null` is nothing with a menu. Without it, the press is on the
   * element itself.
   */
  readonly find?: (target: Element) => Element | null;
  /** Called with what the press, or a pointer, is on as it arms the menu, before the system shows it. */
  readonly onArm?: (pressed: Element) => void;
}

export interface PressMenu {
  /** For the element the press is on. Empty where there is no system. */
  readonly pressProps: {
    readonly onPointerDownCapture?: (event: ReactPointerEvent<Element>) => void;
    readonly onPointerOver?: (event: ReactPointerEvent<Element>) => void;
    readonly onContextMenuCapture?: (event: ReactMouseEvent<Element>) => void;
    readonly [MARK]?: "";
  };
  /** Reads the menu's items, while a press has armed it. Draws nothing. */
  readonly read: (items: ReactNode) => ReactNode;
}

/** How long a touch is held still before the page leaves it to the system's long press. */
const HAND_OVER_MS = 400;
/** How far a touch may move and still be held still, in CSS pixels. */
const STILL_PX = 10;

/**
 * Leaves a touch held still on something with a menu to the system. The system's long press
 * shows its menu at about half a second, and React Aria's own long press on a list's row, which
 * starts choosing rows, fires at half a second too; a row would be chosen, and in iOS's stack
 * opened, under the menu. So before then the page ends its own press of that touch, as it would
 * if the system had taken it, and nothing on the page acts on it.
 */
function handOver(down: PointerEvent): void {
  const target = down.target;
  if (!(target instanceof EventTarget)) return;
  const done = (): void => {
    clearTimeout(timer);
    document.removeEventListener("pointerup", ended, true);
    document.removeEventListener("pointercancel", ended, true);
    document.removeEventListener("pointermove", moved, true);
  };
  const ended = (event: PointerEvent): void => {
    if (event.pointerId === down.pointerId) done();
  };
  const moved = (event: PointerEvent): void => {
    if (event.pointerId === down.pointerId && Math.hypot(event.clientX - down.clientX, event.clientY - down.clientY) > STILL_PX) done();
  };
  const timer = setTimeout(() => {
    done();
    target.dispatchEvent(new PointerEvent("pointercancel", { pointerId: down.pointerId, pointerType: "touch", isPrimary: down.isPrimary, bubbles: true }));
  }, HAND_OVER_MS);
  document.addEventListener("pointerup", ended, true);
  document.addEventListener("pointercancel", ended, true);
  document.addEventListener("pointermove", moved, true);
}

export function usePressMenu({ strip = [], enabled = true, find, onArm }: PressMenuOptions = {}): PressMenu {
  const arming = useContext(ArmingContext);
  // The press under way, numbered so that each sends the menu anew.
  const [press, setPress] = useState<{ readonly at: PressRect; readonly n: number } | null>(null);
  const count = useRef(0);
  const release = useRef(() => {
    hovered.current = null;
    setPress(null);
  }).current;
  // What a pointer last armed the menu for, so that moving within it does not arm it again.
  const hovered = useRef<Element | null>(null);

  if (arming === null || !enabled) return { pressProps: {}, read: () => null };
  /** What the event is on that has this menu, or none where one nearer has its own. */
  const on = (event: ReactMouseEvent<Element>): Element | null => {
    if (event.target instanceof Element && event.target.closest(`[${MARK}]`) !== event.currentTarget) return null;
    return find === undefined ? event.currentTarget : event.target instanceof Element ? find(event.target) : null;
  };
  const arm = (pressed: Element): void => {
    const box = pressed.getBoundingClientRect();
    count.current += 1;
    arming.hold(release);
    onArm?.(pressed);
    setPress({ at: { x: box.x, y: box.y, width: box.width, height: box.height }, n: count.current });
  };
  /** Under a pointer, arms the menu of what it is over, once while it stays there. */
  const hover = (event: ReactPointerEvent<Element>): void => {
    if (event.pointerType !== "mouse" && event.pointerType !== "pen") return;
    const pressed = on(event);
    if (pressed === null || pressed === hovered.current) return;
    hovered.current = pressed;
    arm(pressed);
  };
  return {
    pressProps: {
      [MARK]: "",
      onPointerDownCapture: (event) => {
        if (event.pointerType !== "touch") {
          // A pointer's press arms as its hover does, for a click whose hover came too late.
          hover(event);
          return;
        }
        if (claimed.has(event.nativeEvent)) return;
        // One with a menu of its own, nearer the finger, arms instead.
        const pressed = on(event);
        if (pressed === null) return;
        claimed.add(event.nativeEvent);
        hovered.current = null;
        handOver(event.nativeEvent);
        arm(pressed);
      },
      // Under an iPad's pointer the system's menu opens on a secondary click, at once, before
      // the page could answer: so it is armed as the pointer comes over what has a menu.
      onPointerOver: hover,
      // A secondary click is the system's, whose menu it opens: the page's own menu, the Mac's,
      // stays shut, and so does WebKit's text menu.
      onContextMenuCapture: (event) => {
        if (on(event) === null) return;
        event.preventDefault();
        event.stopPropagation();
      },
    },
    read: (items) =>
      press === null ? null : (
        <Reader key={press.n} at={press.at} strip={strip} system={arming.system}>
          {items}
        </Reader>
      ),
  };
}

// Reading: the items draw markers in place of themselves, and say what they are.

interface Reading {
  readonly entries: Map<string, Entry>;
  /** A submenu's own action, which its items take where they have none. */
  readonly submenu: ((key: string) => void) | null;
}

const ReadingContext = createContext<Reading | null>(null);

/** The reading the item is drawn in, if the menu is being read and not drawn. */
export function useMenuReading(): Reading | null {
  return useContext(ReadingContext);
}

/** What `MenuItem` draws while read: a marker, and its entry. */
export function ReadItem({ reading, entry, id }: { readonly reading: Reading; readonly entry: Omit<Entry, "run"> & { readonly run?: () => void }; readonly id?: string | number | undefined }): ReactNode {
  const key = useId();
  const own = entry.run;
  const submenu = reading.submenu;
  const run = own ?? (submenu !== null && id !== undefined ? () => submenu(String(id)) : null);
  reading.entries.set(key, { ...entry, run });
  return <div data-press="item" data-key={key} />;
}

/** What `Submenu` draws while read: its items, within a marker. */
export function ReadSubmenu({ reading, entry, onAction, children }: { readonly reading: Reading; readonly entry: Omit<Entry, "run" | "danger">; readonly onAction?: ((key: string) => void) | undefined; readonly children: ReactNode }): ReactNode {
  const key = useId();
  reading.entries.set(key, { ...entry, danger: false, run: null });
  const inner = useMemo<Reading>(() => ({ entries: reading.entries, submenu: onAction ?? null }), [reading.entries, onAction]);
  return (
    <div data-press="submenu" data-key={key}>
      <ReadingContext value={inner}>{children}</ReadingContext>
    </div>
  );
}

/** What `MenuSeparator` and `MenuSection` draw while read: a line between groups. */
export function ReadBreak({ children }: { readonly children?: ReactNode }): ReactNode {
  return (
    <>
      <div data-press="break" />
      {children}
      <div data-press="break" />
    </>
  );
}

function Reader({ at, strip, system, children }: { readonly at: PressRect; readonly strip: readonly StripEntry[]; readonly system: PressMenuSystem; readonly children: ReactNode }): ReactNode {
  const root = useRef<HTMLDivElement>(null);
  const reading = useMemo<Reading>(() => ({ entries: new Map(), submenu: null }), []);
  // What each id runs, kept current as the component draws again while the menu is open.
  const runs = useRef(new Map<string, () => void>());
  const sent = useRef(false);
  useLayoutEffect(() => {
    if (root.current === null) return;
    const read = readMenu(root.current, reading.entries);
    const stripItems = readStrip(strip, read.runs);
    runs.current = read.runs;
    if (sent.current) return;
    sent.current = true;
    system.arm({ at, strip: stripItems, items: read.items }, (id) => runs.current.get(id)?.());
  });
  return (
    <div ref={root} hidden>
      <ReadingContext value={reading}>{children}</ReadingContext>
    </div>
  );
}
