/**
 * The iPhone's screens within an app (spec 9.6, decision 0120): a list, what was chosen from
 * it, and what was opened from that, each over the one before. A new screen comes in from the
 * end; going back sends it out again and shows the one under it, which never left.
 *
 * Going back is the bar's button or a swipe from the screen's starting edge, as in an app of
 * the system's own. The swipe follows the finger: the screen moves with it, and the one under
 * it comes forward as it goes. Let go past half way, or with a flick, and it goes back; let go
 * sooner and it returns.
 */

import { ChevronLeft } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";

import { Button } from "../button/Button.tsx";
import { useStrings } from "../l10n/Strings.tsx";

import "./stack.css";

export interface StackScreen {
  /** Stays the same for as long as the screen is in the stack. */
  readonly id: string;
  readonly content: ReactNode;
}

export interface StackProps {
  /** The screens, the first at the bottom and the last on top. */
  readonly screens: readonly StackScreen[];
  /** Takes the top screen away: the app then gives the screens without it. */
  readonly onBack: () => void;
}

/** How near the starting edge a swipe must begin, in CSS pixels. */
const EDGE = 24;
/** How far a touch moves before it is a swipe and not a tap. */
const SLOP = 10;
/** A flick: faster than this, in pixels a millisecond, goes back however short. */
const FLICK = 0.5;
/** How far the screen underneath sits to the side while covered, as a share of its width. */
const UNDER = 0.3;
/** How long a screen takes to come or go; the stylesheet's `--stack-time` is the same. */
const TIME = 350;

interface Drag {
  readonly pointer: number;
  readonly startX: number;
  readonly startY: number;
  /** 1 where the starting edge is on the left, -1 where it is on the right. */
  readonly sign: 1 | -1;
  readonly width: number;
  swiping: boolean;
  lastX: number;
  lastTime: number;
  /** Pixels a millisecond toward going back, over the last moves. */
  speed: number;
}

export function Stack({ screens, onBack }: StackProps): ReactNode {
  const root = useRef<HTMLDivElement>(null);
  // Screens that have come in. One not yet here is drawn off the end, then brought in.
  const [arrived, setArrived] = useState<ReadonlySet<string>>(() => new Set(screens.map((s) => s.id)));
  // The screen that was on top, drawn while it goes out.
  const [leaving, setLeaving] = useState<StackScreen | null>(null);
  const [previous, setPrevious] = useState(screens);
  // A swipe that went back has already moved its screen out, so it does not go out again.
  const swipedOut = useRef<string | null>(null);

  if (previous !== screens) {
    setPrevious(screens);
    const was = previous[previous.length - 1];
    const popped = was !== undefined && previous.length === screens.length + 1 && screens.every((s, i) => s.id === previous[i]?.id);
    if (popped && swipedOut.current !== was.id) setLeaving(was);
    else if (leaving !== null) setLeaving(null);
    swipedOut.current = null;
    const here = new Set(screens.map((s) => s.id));
    const kept = new Set([...arrived].filter((id) => here.has(id)));
    if (kept.size !== arrived.size) setArrived(kept);
  }

  // Bring in whatever has not arrived, a frame after it is first drawn off the end.
  useEffect(() => {
    if (screens.every((s) => arrived.has(s.id))) return undefined;
    const frame = requestAnimationFrame(() => setArrived(new Set(screens.map((s) => s.id))));
    return () => cancelAnimationFrame(frame);
  }, [screens, arrived]);

  // The leaving screen is taken away when it is out, or after its time if nothing says so.
  useEffect(() => {
    if (leaving === null) return undefined;
    const timer = setTimeout(() => setLeaving(null), TIME + 100);
    return () => clearTimeout(timer);
  }, [leaving]);

  const drag = useRef<Drag | null>(null);
  const elements = useCallback((): { top: HTMLElement | null; under: HTMLElement | null } => {
    const all = root.current?.querySelectorAll<HTMLElement>(":scope > .cl-stack-screen:not([data-place='leaving'])") ?? [];
    return { top: all[all.length - 1] ?? null, under: all[all.length - 2] ?? null };
  }, []);

  /** Puts the top screen `share` of the way out (0 on screen, 1 gone), and the one under it to match. */
  const place = useCallback(
    (share: number, sign: 1 | -1, moving: boolean) => {
      const { top, under } = elements();
      for (const element of [top, under]) {
        if (element !== null) element.style.transition = moving ? "none" : "";
      }
      if (top !== null) top.style.transform = `translate3d(${share * 100 * sign}%, 0, 0)`;
      if (under !== null) {
        under.style.transform = `translate3d(${-UNDER * (1 - share) * 100 * sign}%, 0, 0)`;
        under.style.setProperty("--stack-dim", String(1 - share));
      }
    },
    [elements],
  );

  /** Leaves the screens to the stylesheet again. */
  const release = useCallback(() => {
    const { top, under } = elements();
    for (const element of [top, under]) {
      if (element === null) continue;
      element.style.transition = "";
      element.style.transform = "";
      element.style.removeProperty("--stack-dim");
    }
  }, [elements]);

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>): void => {
    if (screens.length < 2 || drag.current !== null || leaving !== null || !event.isPrimary || event.button !== 0) return;
    const box = event.currentTarget.getBoundingClientRect();
    const sign = getComputedStyle(event.currentTarget).direction === "rtl" ? -1 : 1;
    const fromEdge = sign === 1 ? event.clientX - box.left : box.right - event.clientX;
    if (fromEdge < 0 || fromEdge > EDGE) return;
    drag.current = {
      pointer: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      sign,
      width: box.width,
      swiping: false,
      lastX: event.clientX,
      lastTime: event.timeStamp,
      speed: 0,
    };
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>): void => {
    const now = drag.current;
    if (now === null || event.pointerId !== now.pointer) return;
    const across = (event.clientX - now.startX) * now.sign;
    if (!now.swiping) {
      const down = Math.abs(event.clientY - now.startY);
      // A touch that goes up or down is a scroll, and one that goes the other way is nothing.
      if (down > SLOP && down > across) {
        drag.current = null;
        return;
      }
      if (across < SLOP) return;
      now.swiping = true;
      try {
        event.currentTarget.setPointerCapture(now.pointer);
      } catch {
        // No such pointer any more: the moves that reach us are enough.
      }
    }
    const elapsed = event.timeStamp - now.lastTime;
    if (elapsed > 0) {
      const speed = ((event.clientX - now.lastX) * now.sign) / elapsed;
      now.speed = now.speed * 0.4 + speed * 0.6;
      now.lastX = event.clientX;
      now.lastTime = event.timeStamp;
    }
    place(Math.min(1, Math.max(0, across / now.width)), now.sign, true);
  };

  const finish = (event: ReactPointerEvent<HTMLDivElement>, cancelled: boolean): void => {
    const now = drag.current;
    if (now === null || event.pointerId !== now.pointer) return;
    drag.current = null;
    if (!now.swiping) return;
    const share = Math.min(1, Math.max(0, ((event.clientX - now.startX) * now.sign) / now.width));
    const back = !cancelled && (now.speed > FLICK || (share > 0.5 && now.speed > -FLICK));
    if (!back) {
      release();
      return;
    }
    const top = screens[screens.length - 1];
    if (top === undefined) return;
    // The rest of the way out, then the app takes the screen away.
    place(1, now.sign, false);
    swipedOut.current = top.id;
    const done = (): void => {
      release();
      onBack();
    };
    const { top: element } = elements();
    if (element === null || share >= 1 || matchMedia("(prefers-reduced-motion: reduce)").matches) {
      done();
      return;
    }
    let called = false;
    const once = (): void => {
      if (called) return;
      called = true;
      element.removeEventListener("transitionend", once);
      done();
    };
    element.addEventListener("transitionend", once);
    setTimeout(once, TIME + 100);
  };

  const last = screens.length - 1;
  return (
    <div
      ref={root}
      className="cl-stack"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={(event) => finish(event, false)}
      onPointerCancel={(event) => finish(event, true)}
    >
      {screens.map((screen, index) => {
        const topHere = arrived.has(screens[last]?.id ?? "");
        // Until the new screen comes in, the one it will cover is still the one on top.
        const placeOf = !arrived.has(screen.id) ? "coming" : index === last ? "top" : index < last - 1 ? "below" : topHere ? "under" : "top";
        return (
          <div key={screen.id} className="cl-stack-screen" data-place={placeOf} inert={index < last || undefined} aria-hidden={index < last || undefined}>
            {screen.content}
          </div>
        );
      })}
      {leaving !== null && (
        <div key={leaving.id} className="cl-stack-screen" data-place="leaving" inert aria-hidden onTransitionEnd={(event) => event.target === event.currentTarget && setLeaving(null)}>
          {leaving.content}
        </div>
      )}
    </div>
  );
}

export interface StackBarProps {
  /** What the screen is. Left out where the screen names itself below, and the bar is the way back alone. */
  readonly title?: string;
  /** Goes back; left out on an app's first screen. */
  readonly onBack?: () => void;
  /** Where back goes, shown beside its arrow when the bar has no title. */
  readonly backTo?: string;
  /** Buttons at the bar's end. */
  readonly children?: ReactNode;
}

/** The bar across the top of a screen: back, what the screen is, and its buttons. */
export function StackBar({ title, onBack, backTo, children }: StackBarProps): ReactNode {
  const t = useStrings();
  return (
    <header className="cl-stack-bar" data-first={onBack === undefined || undefined}>
      {onBack !== undefined &&
        (title === undefined && backTo !== undefined ? (
          <Button variant="quiet" icon={ChevronLeft} aria-label={t("stack-back-to", { place: backTo })} onPress={onBack}>
            {backTo}
          </Button>
        ) : (
          <Button variant="quiet" icon={ChevronLeft} aria-label={t("stack-back")} onPress={onBack} />
        ))}
      {title === undefined ? <span className="cl-stack-title" /> : <h2 className="cl-stack-title">{title}</h2>}
      {children !== undefined && <div className="cl-stack-buttons">{children}</div>}
    </header>
  );
}

/** How an app of three panes (its places, a list, and what is chosen) is on the iPhone. */
export interface PhonePanes {
  /** The app's name, over its places. */
  readonly app: string;
  /** The place whose list is shown, over the list. */
  readonly place: string;
  /** Whether the places are showing: nothing has been chosen from them yet. */
  readonly browsing: boolean;
  /** Back from the list to the places. */
  readonly onPlaces: () => void;
  /** Back from what is chosen to the list. */
  readonly onList: () => void;
  /** Whether what is chosen has a way back of its own; otherwise a bar gives it one. */
  readonly ownBack?: boolean;
  /** Whether the places name the app themselves, so that they need no bar. */
  readonly placesTitled?: boolean;
  /** Whether the list names its place itself, so that its bar is the way back alone. */
  readonly listTitled?: boolean;
}

export interface PaneStackProps {
  readonly nav: ReactNode;
  readonly list: ReactNode;
  readonly detail: ReactNode;
  /** Whether something is chosen from the list. */
  readonly reading: boolean;
  readonly phone: PhonePanes;
}

/** The three panes as screens: the places, the list over them, and what is chosen over that. */
export function PaneStack({ nav, list, detail, reading, phone }: PaneStackProps): ReactNode {
  const screens: StackScreen[] = [
    {
      id: "places",
      content:
        phone.placesTitled === true ? (
          nav
        ) : (
          <>
            <StackBar title={phone.app} />
            {nav}
          </>
        ),
    },
  ];
  if (!phone.browsing) {
    screens.push({
      id: "list",
      content: (
        <>
          {phone.listTitled === true ? <StackBar onBack={phone.onPlaces} backTo={phone.app} /> : <StackBar title={phone.place} onBack={phone.onPlaces} />}
          {list}
        </>
      ),
    });
    if (reading) {
      screens.push({
        id: "chosen",
        content:
          phone.ownBack === true ? (
            detail
          ) : (
            <>
              <StackBar onBack={phone.onList} backTo={phone.place} />
              {detail}
            </>
          ),
      });
    }
  }
  return <Stack screens={screens} onBack={reading ? phone.onList : phone.onPlaces} />;
}
