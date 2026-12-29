/**
 * Files dragged from Finder (decision 0076). Tauri tells the window where a drag is and, when
 * the files are let go, gives an id for them; the page never sees their paths. Here the
 * window's one listener finds the drop target under the pointer, the innermost one, shows it as
 * ready to take the files, and hands it the drop's id to attach them by.
 */

import { useEffect, useRef, useSyncExternalStore, type RefObject } from "react";
import * as bridge from "@scribant/bridge";
import type { FilesDrop } from "@scribant/bridge";

interface Target {
  readonly element: () => HTMLElement | null;
  readonly take: (drop: string) => void;
}

const targets = new Set<Target>();
let over: Target | null = null;
const listeners = new Set<() => void>();
let listening = false;

function setOver(next: Target | null): void {
  if (next === over) return;
  over = next;
  for (const listener of listeners) listener();
}

/** The innermost target under the point, if any. */
function targetAt(x: number, y: number): Target | null {
  const hit = document.elementFromPoint(x, y);
  if (hit === null) return null;
  let best: { target: Target; element: HTMLElement } | null = null;
  for (const target of targets) {
    const element = target.element();
    if (element === null || !element.contains(hit)) continue;
    if (best === null || best.element.contains(element)) best = { target, element };
  }
  return best?.target ?? null;
}

function told(event: FilesDrop): void {
  if (event.phase === "left") {
    setOver(null);
    return;
  }
  const target = targetAt(event.x, event.y);
  if (event.phase === "over") {
    setOver(target);
    return;
  }
  setOver(null);
  if (target !== null && event.drop !== null) target.take(event.drop);
}

function listen(): void {
  if (listening) return;
  listening = true;
  bridge.onFilesDrop(told).catch((error: unknown) => {
    listening = false;
    console.warn("listening for files dropped", error);
  });
}

/**
 * Makes the element `ref` holds a place files can be dropped on, taken by `take`. Whether files
 * are dragged over it now, to show it.
 */
export function useDropTarget(ref: RefObject<HTMLElement | null>, take: ((drop: string) => void) | null): boolean {
  const target = useRef<Target | null>(null);
  const latest = useRef(take);
  latest.current = take;
  const active = take !== null;
  useEffect(() => {
    if (!active) return undefined;
    const made: Target = { element: () => ref.current, take: (drop) => latest.current?.(drop) };
    target.current = made;
    targets.add(made);
    listen();
    return () => {
      targets.delete(made);
      target.current = null;
      if (over === made) setOver(null);
    };
  }, [ref, active]);
  const current = useSyncExternalStore(subscribe, () => over);
  return current !== null && current === target.current;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
