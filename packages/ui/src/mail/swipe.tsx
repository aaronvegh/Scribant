/**
 * Swipes on a mail list's rows under touch, as Apple's Mail has them (decision 0146). A finger
 * drawn across a row slides it aside and shows what can be done to it behind: from the leading
 * edge, Read or Unread; from the trailing edge, Archive, Delete and Star, with Archive at the
 * screen's edge. Let go part of the way and the row stays open on its buttons, one of which a
 * tap then runs; let go far enough, or flick, and the action at the edge runs at once, the row
 * sliding away if it leaves the list. A touch anywhere else closes an open row, and a touch on
 * the list's rows does nothing more.
 *
 * The swipe shares the touch with what else the page and the system do with it:
 *
 * - The browser keeps scrolling the list up and down (`touch-action: pan-y` on the rows), and a
 *   scroll that begins calls the swipe off, as it calls the touch off.
 * - The swipe takes the touch only once it has moved further across than a tap allows and more
 *   across than down. It then calls off the row's own press, so the row is not opened, and iOS's
 *   long press, which a touch that moves never becomes, has nothing to show.
 * - A swipe of the system's, such as going back from the screen's edge, calls the touch off
 *   (decision 0141), and the row slides back.
 *
 * - The system's swipe back from the middle of the page, iOS 26's, would take a swipe toward
 *   the trailing side, Read's, before the page could. Apple's Mail lets the row have it, and so
 *   does this: as a touch comes down on a row, the system is told to hold its swipe back until
 *   the touch is done, and as one comes down anywhere else, to let it go. A swipe from the
 *   screen's edge still goes back.
 *
 * Only a touch swipes. A mouse or a trackpad drags rows onto the mailbox's lists (./drag.tsx).
 * The same actions are in the row's long-press menu, which is where VoiceOver finds them.
 */

import type { LucideIcon } from "lucide-react";
import { createContext, useContext, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { Button } from "react-aria-components";

import { SYSTEM_GESTURE } from "../shell/Shell.tsx";

/** The system's side: iOS's shell, as the app gives it. */
export interface RowSwipeSystem {
  /** Says whether the touch coming down is on a row that swipes, which holds the system's swipe back. */
  readonly hold: (held: boolean) => void;
}

interface Holding {
  readonly system: RowSwipeSystem;
  /** Marks a touch as one on a row that swipes. */
  readonly claim: (event: Event) => void;
}

const HoldingContext = createContext<Holding | null>(null);

/**
 * Gives the rows inside a system to tell of touches on them. A touch no row claims, looked at
 * once it has reached everything it will, lets the system's swipe back go again.
 */
export function RowSwipeProvider({ system, children }: { readonly system: RowSwipeSystem; readonly children: ReactNode }): ReactNode {
  const claimed = useRef(new WeakSet<Event>());
  const held = useRef(false);
  useEffect(() => {
    const down = (event: PointerEvent): void => {
      if (event.pointerType !== "touch") return;
      setTimeout(() => {
        if (claimed.current.has(event) || !held.current) return;
        held.current = false;
        system.hold(false);
      }, 0);
    };
    document.addEventListener("pointerdown", down, { capture: true });
    return () => document.removeEventListener("pointerdown", down, { capture: true });
  }, [system]);
  const holding = useMemo<Holding>(
    () => ({
      system,
      claim: (event) => {
        claimed.current.add(event);
        if (held.current) return;
        held.current = true;
        system.hold(true);
      },
    }),
    [system],
  );
  return <HoldingContext value={holding}>{children}</HoldingContext>;
}

/** One of a side's actions. */
export interface SwipeAction {
  readonly id: string;
  readonly label: string;
  readonly icon: LucideIcon;
  /** Its colour: Apple's, from the tokens. */
  readonly tone: "read" | "star" | "delete" | "archive" | "inbox";
  /** Whether it takes the row out of the list, which slides away first. */
  readonly removes: boolean;
  readonly run: () => void;
}

/** A row's actions, each side's from the screen's edge inward: the first is a full swipe's. */
export interface RowSwipes {
  readonly leading: readonly SwipeAction[];
  readonly trailing: readonly SwipeAction[];
}

export interface RowSwipeOptions {
  /** Whether rows can be swiped: under touch, with something to do to them. */
  readonly enabled: boolean;
  /** The actions of the row with this key; null for a row with none. */
  readonly actionsFor: (key: string) => RowSwipes | null;
}

export interface RowSwipe {
  /** For the element the rows are in. */
  readonly frameProps: { readonly onPointerDownCapture?: (event: ReactPointerEvent<HTMLElement>) => void };
  /** What is behind the row with this key while it is swiped, to draw inside it. */
  readonly behind: (key: string) => ReactNode;
}

/** How far a touch moves across before the swipe takes it, in CSS pixels: as a tap's slop. */
const TAKE_PX = 10;
/** A button's width, in multiples of the row's text size, as Apple's are about 74 pt. */
const BUTTON_EM = 5;
/** How far across the row a full swipe must go, as a share of its width: past its buttons, open. */
const FULL_SHARE = 0.6;
/** A flick, in CSS pixels a millisecond: let go this fast, a row opens or closes as it was going. */
const FLICK = 0.4;
/** How long a row takes to settle, as in the stylesheet. */
const SETTLE_MS = 250;
/** How long a row that slid away waits for the list to drop it before it comes back. */
const GONE_MS = 2000;

/** What the swipe is doing to a row. */
interface Swiped {
  readonly key: string;
  readonly actions: RowSwipes;
}

/** A touch being followed. */
interface Following {
  readonly pointerId: number;
  readonly target: EventTarget;
  readonly row: HTMLElement;
  readonly key: string;
  readonly x: number;
  readonly y: number;
  taken: boolean;
  dx: number;
  lastX: number;
  lastT: number;
  /** Across, toward where the finger goes, smoothed. */
  speed: number;
}

/** The side a slide to `dx` shows: to the right, the leading side, unless the page reads right to left. */
function sideOf(dx: number, rtl: boolean): "leading" | "trailing" {
  return dx > 0 !== rtl ? "leading" : "trailing";
}

function buttonWidth(row: HTMLElement): number {
  return Number.parseFloat(getComputedStyle(row).fontSize) * BUTTON_EM;
}

/** How far a row must be pulled for its side's first action to run on letting go. */
function fullAt(row: HTMLElement, buttons: number): number {
  const button = buttonWidth(row);
  return Math.max(row.getBoundingClientRect().width * FULL_SHARE, (buttons + 0.75) * button);
}

function rtlOf(row: HTMLElement): boolean {
  return getComputedStyle(row).direction === "rtl";
}

/** Places a row `dx` across, settling there or following the finger. */
function place(row: HTMLElement, dx: number, state: "drag" | "settle", full: boolean): void {
  const toEnd = rtlOf(row) ? -dx : dx;
  row.style.setProperty("--cl-swipe-x", `${dx}px`);
  row.style.setProperty("--cl-swipe-lead", `${Math.max(0, toEnd)}px`);
  row.style.setProperty("--cl-swipe-trail", `${Math.max(0, -toEnd)}px`);
  row.setAttribute("data-swipe", state);
  row.toggleAttribute("data-swipe-full", full);
  // The side uncovered, so the other is hidden, from VoiceOver too, rather than a button of no width.
  if (toEnd === 0) row.removeAttribute("data-swipe-side");
  else row.setAttribute("data-swipe-side", toEnd > 0 ? "leading" : "trailing");
}

function release(row: HTMLElement): void {
  row.style.removeProperty("--cl-swipe-x");
  row.style.removeProperty("--cl-swipe-lead");
  row.style.removeProperty("--cl-swipe-trail");
  row.removeAttribute("data-swipe");
  row.removeAttribute("data-swipe-full");
  row.removeAttribute("data-swipe-side");
}

/** Calls off what the touch began on: the row's press, and the menu's hand-over to the system. */
function callOff(target: EventTarget, pointerId: number, x: number, y: number): void {
  target.dispatchEvent(new PointerEvent("pointercancel", { bubbles: true, composed: true, pointerId, pointerType: "touch", isPrimary: true, clientX: x, clientY: y }));
}

/** A row's swipe is called off while the swipe calls off its press. */
let callingOff = false;

export function useRowSwipe({ enabled, actionsFor }: RowSwipeOptions): RowSwipe {
  const holding = useContext(HoldingContext);
  const [swiped, setSwiped] = useState<Swiped | null>(null);
  const following = useRef<Following | null>(null);
  // The row open on its buttons, or sliding away, and how far across it stands.
  const open = useRef<{ readonly row: HTMLElement; readonly key: string; readonly dx: number } | null>(null);
  const timers = useRef(new Set<ReturnType<typeof setTimeout>>());
  const actionsRef = useRef(actionsFor);
  actionsRef.current = actionsFor;

  const later = (ms: number, run: () => void): void => {
    const timer = setTimeout(() => {
      timers.current.delete(timer);
      run();
    }, ms);
    timers.current.add(timer);
  };

  /** Slides a row back, and lets it go once it is there. */
  const back = (row: HTMLElement, key: string): void => {
    place(row, 0, "settle", false);
    later(SETTLE_MS, () => {
      // Unless it was swiped again meanwhile.
      if (open.current?.row === row || following.current?.row === row) return;
      release(row);
      setSwiped((s) => (s?.key === key ? null : s));
    });
  };

  /** Closes the row open on its buttons. */
  const close = (): void => {
    const was = open.current;
    open.current = null;
    if (was !== null) back(was.row, was.key);
  };

  /** Runs `action` on the row: one that leaves the list slides it away first. */
  const commit = (row: HTMLElement, key: string, dx: number, action: SwipeAction): void => {
    open.current = null;
    if (!action.removes) {
      back(row, key);
      action.run();
      return;
    }
    // Sliding away, it is no longer open: another row can be swiped meanwhile.
    place(row, Math.sign(dx) * row.getBoundingClientRect().width, "settle", true);
    later(SETTLE_MS, () => {
      action.run();
      // The list drops the row; should it not, it comes back.
      later(GONE_MS, () => {
        if (row.isConnected && following.current?.row !== row && open.current?.row !== row) back(row, key);
      });
    });
  };

  // The touch, followed on the window once the row has it, ahead of everything on the page.
  useEffect(() => {
    if (!enabled) return;
    const moved = (event: PointerEvent): void => {
      const f = following.current;
      if (f === null || event.pointerId !== f.pointerId) return;
      const dx = event.clientX - f.x;
      const dy = event.clientY - f.y;
      if (!f.taken) {
        if (Math.abs(dx) <= TAKE_PX || Math.abs(dx) <= Math.abs(dy)) {
          if (Math.abs(dy) > TAKE_PX) following.current = null;
          return;
        }
        f.taken = true;
        callingOff = true;
        try {
          callOff(f.target, f.pointerId, event.clientX, event.clientY);
        } finally {
          callingOff = false;
        }
        const actions = actionsRef.current(f.key);
        if (actions === null) {
          following.current = null;
          return;
        }
        setSwiped({ key: f.key, actions });
      }
      const actions = actionsRef.current(f.key);
      if (actions === null) return;
      const rtl = rtlOf(f.row);
      const shown = actions[sideOf(dx, rtl)].length;
      // A side with nothing to show does not open.
      const to = shown === 0 ? 0 : dx;
      const now = performance.now();
      const elapsed = Math.max(1, now - f.lastT);
      f.speed = f.speed * 0.4 + ((event.clientX - f.lastX) / elapsed) * 0.6;
      f.lastX = event.clientX;
      f.lastT = now;
      f.dx = to;
      place(f.row, to, "drag", shown > 0 && Math.abs(to) >= fullAt(f.row, shown));
    };
    const lifted = (event: PointerEvent): void => {
      const f = following.current;
      if (f === null || event.pointerId !== f.pointerId) return;
      following.current = null;
      if (!f.taken) return;
      // The row's press was called off as the swipe took the touch: nothing else hears it lift.
      event.stopPropagation();
      const actions = actionsRef.current(f.key);
      const side = sideOf(f.dx, rtlOf(f.row));
      const shown = actions?.[side] ?? [];
      const [edge] = shown;
      const flick = Math.abs(f.speed) > FLICK ? Math.sign(f.speed) : 0;
      const opening = flick === 0 ? Math.abs(f.dx) > (shown.length * buttonWidth(f.row)) / 2 : flick === Math.sign(f.dx);
      if (edge !== undefined && Math.abs(f.dx) >= fullAt(f.row, shown.length)) {
        commit(f.row, f.key, f.dx, edge);
      } else if (edge !== undefined && f.dx !== 0 && opening) {
        const dx = Math.sign(f.dx) * shown.length * buttonWidth(f.row);
        open.current = { row: f.row, key: f.key, dx };
        place(f.row, dx, "settle", false);
      } else {
        back(f.row, f.key);
      }
    };
    // Called off: by the browser as it scrolls, or by the shell as a swipe of the system's begins.
    const stop = (): void => {
      const f = following.current;
      following.current = null;
      if (f !== null && f.taken) back(f.row, f.key);
    };
    const cancelled = (event: PointerEvent): void => {
      if (!callingOff && event.pointerId === following.current?.pointerId) stop();
    };
    // A touch anywhere but an open row's buttons closes it; on the rows, it does nothing more.
    const down = (event: PointerEvent): void => {
      const was = open.current;
      if (was === null || following.current !== null) return;
      if (event.target instanceof Element && event.target.closest(".cl-mail-swipe") !== null) return;
      if (event.target instanceof Element && event.target.closest(".cl-mail-rows-frame") !== null) {
        event.stopPropagation();
        event.preventDefault();
      }
      close();
    };
    window.addEventListener("pointermove", moved, true);
    window.addEventListener("pointerup", lifted, true);
    window.addEventListener("pointercancel", cancelled, true);
    window.addEventListener("pointerdown", down, true);
    window.addEventListener(SYSTEM_GESTURE, stop);
    return () => {
      window.removeEventListener(SYSTEM_GESTURE, stop);
      window.removeEventListener("pointermove", moved, true);
      window.removeEventListener("pointerup", lifted, true);
      window.removeEventListener("pointercancel", cancelled, true);
      window.removeEventListener("pointerdown", down, true);
    };
  }, [enabled]);

  useEffect(() => {
    const pending = timers.current;
    return () => {
      for (const timer of pending) clearTimeout(timer);
    };
  }, []);

  // A row the list has dropped, as one that slid away, is let go of.
  const key = swiped?.key;
  const present = key === undefined || actionsFor(key) !== null;
  useEffect(() => {
    if (present) return;
    open.current = null;
    following.current = null;
    setSwiped(null);
  }, [present]);

  if (!enabled) return { frameProps: {}, behind: () => null };

  return {
    frameProps: {
      onPointerDownCapture: (event) => {
        if (event.pointerType !== "touch" || !event.isPrimary || open.current !== null) return;
        if (!(event.target instanceof Element) || event.target.closest(".cl-mail-swipe") !== null) return;
        const row = event.target.closest("[data-key]");
        const rowKey = row?.getAttribute("data-key");
        if (!(row instanceof HTMLElement) || rowKey === null || rowKey === undefined) return;
        holding?.claim(event.nativeEvent);
        following.current = {
          pointerId: event.pointerId,
          target: event.target,
          row,
          key: rowKey,
          x: event.clientX,
          y: event.clientY,
          taken: false,
          dx: 0,
          lastX: event.clientX,
          lastT: performance.now(),
          speed: 0,
        };
      },
    },
    behind: (rowKey) => {
      if (swiped === null || swiped.key !== rowKey) return null;
      const run = (action: SwipeAction): void => {
        const was = open.current;
        if (was === null) return;
        commit(was.row, was.key, was.dx, action);
      };
      return (
        <>
          <SwipeSide side="leading" actions={swiped.actions.leading} onRun={run} />
          <SwipeSide side="trailing" actions={swiped.actions.trailing} onRun={run} />
        </>
      );
    },
  };
}

function SwipeSide({
  side,
  actions,
  onRun,
}: {
  readonly side: "leading" | "trailing";
  readonly actions: readonly SwipeAction[];
  readonly onRun: (action: SwipeAction) => void;
}): ReactNode {
  if (actions.length === 0) return null;
  return (
    <span className="cl-mail-swipe" data-side={side}>
      {actions.map((action, i) => {
        const Icon = action.icon;
        return (
          <Button key={action.id} className="cl-mail-swipe-action" data-tone={action.tone} data-edge={i === 0 || undefined} onPress={() => onRun(action)}>
            <Icon className="cl-mail-swipe-icon" aria-hidden="true" />
            <span className="cl-mail-swipe-label">{action.label}</span>
          </Button>
        );
      })}
    </span>
  );
}
