/**
 * Dragging conversations from a list onto the mailbox's lists, by pointer (decision 0080, as
 * changed 2026-11-19).
 *
 * Not HTML drag and drop: in the app, Tauri's handler for files dropped from Finder takes every
 * drag over the window, so a drag that starts in the page never reaches it again (decision
 * 0076 keeps that handler, which hands over a dropped file's path). A drag here starts once
 * the pointer has moved a few points from a row, carries the chosen rows, or the row alone if
 * it is not chosen, and shows a label beside the pointer. Escape cancels it.
 *
 * Whatever is under the pointer hears where the drag goes, through events that bubble:
 * [`DRAG_OVER`] as the pointer reaches it, which it accepts by calling `preventDefault`;
 * [`DRAG_LEAVE`] as the pointer leaves; and [`DROP`] on release, if it accepted.
 */

import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";

/** The conversations a drag carries, by id. */
export interface MailDragDetail {
  readonly conversations: readonly string[];
}

export const DRAG_OVER = "cl-mail-drag-over";
export const DRAG_LEAVE = "cl-mail-drag-leave";
export const DROP = "cl-mail-drop";

/** How far the pointer moves from a row before a drag starts, in CSS pixels. */
const THRESHOLD = 4;

interface Pressed {
  readonly key: string;
  readonly x: number;
  readonly y: number;
  readonly pointer: number;
  /** A press on one of several chosen rows: chooses it alone, unless it starts a drag. */
  readonly deferred: boolean;
}

interface Dragging {
  readonly conversations: readonly string[];
  readonly x: number;
  readonly y: number;
  /** Whether what is under the pointer takes the drop. */
  readonly accepted: boolean;
}

export interface RowDragOptions {
  /** Whether rows can be dragged at all. */
  readonly enabled: boolean;
  /** The rows chosen now, by conversation. */
  readonly selected: readonly string[];
  /** Chooses rows, by conversation. */
  readonly onSelect: (conversations: readonly string[]) => void;
  /** What the label beside the pointer says for these conversations. */
  readonly label: (conversations: readonly string[]) => string;
}

export interface RowDrag {
  /** For the element holding the rows, in the capture phase, before the list chooses rows. */
  readonly onPointerDownCapture: (event: ReactPointerEvent) => void;
  /** The label beside the pointer while dragging. */
  readonly preview: ReactNode;
}

/** The row a pointer event is on: its key, which is its conversation. */
function rowKey(target: EventTarget | null): string | null {
  return target instanceof Element ? (target.closest("[data-key]")?.getAttribute("data-key") ?? null) : null;
}

function send(target: Element | null, type: string, conversations: readonly string[]): boolean {
  if (target === null) return false;
  const event = new CustomEvent<MailDragDetail>(type, { bubbles: true, cancelable: true, detail: { conversations } });
  return !target.dispatchEvent(event);
}

/** Lets a list's rows be dragged by pointer. */
export function useRowDrag({ enabled, selected, onSelect, label }: RowDragOptions): RowDrag {
  const pressed = useRef<Pressed | null>(null);
  const [dragging, setDragging] = useState<Dragging | null>(null);
  const over = useRef<Element | null>(null);
  // The latest of what the listeners read, without starting them again.
  const latest = useRef({ selected, onSelect });
  latest.current = { selected, onSelect };

  useEffect(() => {
    if (!enabled) return;
    let carried: readonly string[] | null = null;
    // Whether each element under the pointer took the drag as it arrived.
    let accepting = new WeakMap<Element, boolean>();
    const accepted = (under: Element | null): boolean => under !== null && (accepting.get(under) ?? false);
    const leave = (): void => {
      if (over.current !== null && carried !== null) send(over.current, DRAG_LEAVE, carried);
      over.current = null;
    };
    const end = (): void => {
      leave();
      pressed.current = null;
      carried = null;
      accepting = new WeakMap();
      setDragging(null);
      document.documentElement.removeAttribute("data-mail-dragging");
    };
    const move = (event: PointerEvent): void => {
      const press = pressed.current;
      if (press === null || event.pointerId !== press.pointer) return;
      if (carried === null) {
        if (Math.hypot(event.clientX - press.x, event.clientY - press.y) < THRESHOLD) return;
        const { selected: chosen, onSelect: choose } = latest.current;
        carried = chosen.includes(press.key) ? chosen : [press.key];
        if (!chosen.includes(press.key)) choose([press.key]);
        document.documentElement.setAttribute("data-mail-dragging", "");
      }
      event.preventDefault();
      const under = document.elementFromPoint(event.clientX, event.clientY);
      if (under !== over.current) {
        leave();
        over.current = under;
        if (under !== null) accepting.set(under, send(under, DRAG_OVER, carried));
      }
      setDragging({ conversations: carried, x: event.clientX, y: event.clientY, accepted: accepted(under) });
    };
    const up = (event: PointerEvent): void => {
      const press = pressed.current;
      if (press === null || event.pointerId !== press.pointer) return;
      if (carried !== null) {
        const target = over.current;
        if (accepted(target)) send(target, DROP, carried);
      } else if (press.deferred) {
        latest.current.onSelect([press.key]);
      }
      end();
    };
    const key = (event: KeyboardEvent): void => {
      if (event.key === "Escape" && carried !== null) {
        event.preventDefault();
        event.stopPropagation();
        end();
      }
    };
    window.addEventListener("pointermove", move, true);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("pointercancel", end, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("pointermove", move, true);
      window.removeEventListener("pointerup", up, true);
      window.removeEventListener("pointercancel", end, true);
      window.removeEventListener("keydown", key, true);
      end();
    };
  }, [enabled]);

  const onPointerDownCapture = (event: ReactPointerEvent): void => {
    if (!enabled || event.button !== 0 || event.metaKey || event.shiftKey || event.ctrlKey || event.altKey) return;
    // A mouse or a trackpad drags. A finger that moves is scrolling or swiping, and must never
    // choose the row it began on, which on iOS opens it (Aaron, 2026-11-26).
    if (event.pointerType !== "mouse") return;
    const key = rowKey(event.target);
    if (key === null) return;
    // On one of several chosen rows, the list would choose it alone at once; a Mac list waits,
    // so that all of them can be dragged.
    const deferred = selected.length > 1 && selected.includes(key);
    if (deferred) event.stopPropagation();
    pressed.current = { key, x: event.clientX, y: event.clientY, pointer: event.pointerId, deferred };
  };

  const preview =
    dragging === null
      ? null
      : createPortal(
          <div className="cl-mail-drag" data-accepted={dragging.accepted || undefined} style={{ insetInlineStart: dragging.x, insetBlockStart: dragging.y }} aria-hidden="true">
            {label(dragging.conversations)}
          </div>,
          document.body,
        );
  return { onPointerDownCapture, preview };
}

/**
 * Lets an element take drags of conversations: `accepts` says whether the element under the
 * pointer, within it, takes them, and `onDrop` receives them. `onOver` follows which element
 * the drag is over, or null.
 */
export function useDropArea(
  ref: RefObject<Element | null>,
  accepts: (target: Element) => boolean,
  onOver: (target: Element | null) => void,
  onDrop: (target: Element, conversations: readonly string[]) => void,
): void {
  const latest = useRef({ accepts, onOver, onDrop });
  latest.current = { accepts, onOver, onDrop };
  useEffect(() => {
    const area = ref.current;
    if (area === null) return;
    const overHandler = (event: Event): void => {
      if (!(event.target instanceof Element)) return;
      if (latest.current.accepts(event.target)) {
        event.preventDefault();
        latest.current.onOver(event.target);
      } else {
        latest.current.onOver(null);
      }
    };
    const leaveHandler = (): void => latest.current.onOver(null);
    const dropHandler = (event: Event): void => {
      if (!(event.target instanceof Element) || !(event instanceof CustomEvent)) return;
      const detail = event.detail as MailDragDetail;
      latest.current.onOver(null);
      latest.current.onDrop(event.target, detail.conversations);
    };
    area.addEventListener(DRAG_OVER, overHandler);
    area.addEventListener(DRAG_LEAVE, leaveHandler);
    area.addEventListener(DROP, dropHandler);
    return () => {
      area.removeEventListener(DRAG_OVER, overHandler);
      area.removeEventListener(DRAG_LEAVE, leaveHandler);
      area.removeEventListener(DROP, dropHandler);
    };
  }, [ref]);
}
