/**
 * Where the person last pressed, for what the system shows from it: the share sheet points at
 * it on the iPad (decision 0150). The press is followed from the page's own events, as a
 * button's handler is told only that it was pressed, not where.
 */

import type { ShellRect } from "@scribant/bridge";

/** What a press lands on that something is shown from: a control or a row. */
const PRESSABLE = 'button, a, [role="button"], [role="menuitem"], [role="row"], [role="option"], [role="gridcell"]';

let last: ShellRect | null = null;

if (typeof document !== "undefined") {
  document.addEventListener(
    "pointerdown",
    (event) => {
      const target = event.target instanceof Element ? event.target : null;
      const pressed = target?.closest(PRESSABLE) ?? target;
      if (pressed === null) return;
      const box = pressed.getBoundingClientRect();
      // In the page's view, as the press menu measures (decision 0133): the shell allows for the
      // web view's own scroll.
      last = { x: box.x, y: box.y, width: box.width, height: box.height };
    },
    { capture: true, passive: true },
  );
}

/** Where the last press was, or the middle of the page if there has been none. */
export function pressedRect(): ShellRect {
  if (last !== null) return last;
  const width = typeof window === "undefined" ? 0 : window.innerWidth;
  const height = typeof window === "undefined" ? 0 : window.innerHeight;
  return { x: width / 2, y: height / 2, width: 1, height: 1 };
}
