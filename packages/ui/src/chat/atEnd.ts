/**
 * Keeping a pane of messages at its end (spec 8.2). While the person is at the end, the pane
 * stays there whatever changes its height or its contents': a message arriving, an image or a
 * link preview loading under one, the composer growing as they write. A message of their own
 * always brings the end into view, wherever they were reading.
 */

import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";

/** How near the end counts as at it, in CSS pixels. */
const NEAR = 24;

export interface AtEnd {
  /** For the scroller's `onScroll`: notes whether the person is at the end. */
  readonly onScroll: () => void;
  /** Whether the person is at the end. */
  readonly isAtEnd: () => boolean;
  /** Scrolls to the end, and stays there. */
  readonly toEnd: () => void;
}

function nearEnd(element: HTMLElement): boolean {
  return element.scrollHeight - element.scrollTop - element.clientHeight < NEAR;
}

interface Heights {
  readonly pane: number;
  readonly contents: number;
}

function heights(element: HTMLElement): Heights {
  return { pane: element.clientHeight, contents: element.scrollHeight };
}

/**
 * `scroller` scrolls `content`, the one element holding everything in it. With `opensAtEnd`
 * it starts at the end. `own` is the person's own newest message when that is the last one
 * shown: when it changes to another, they have just posted, and the end comes into view.
 */
export function useAtEnd(
  scroller: RefObject<HTMLElement | null>,
  content: RefObject<HTMLElement | null>,
  { opensAtEnd, own }: { readonly opensAtEnd: boolean; readonly own: string | undefined },
): AtEnd {
  const atEnd = useRef(opensAtEnd);
  const posted = useRef(own);
  // The pane's and its contents' heights when the end was last judged. A scroll is reported a
  // frame after it happens. If the heights have changed by then, how far the pane is from its
  // end says nothing of where the person was: someone at the end is left there, for the resize
  // reported next to keep them at it.
  const seen = useRef<Heights | null>(null);
  const tools = useRef<AtEnd | null>(null);
  tools.current ??= {
    onScroll: () => {
      const element = scroller.current;
      if (element === null) return;
      const was = seen.current;
      const now = heights(element);
      seen.current = now;
      if (atEnd.current && was !== null && (was.pane !== now.pane || was.contents !== now.contents)) return;
      atEnd.current = nearEnd(element);
    },
    isAtEnd: () => atEnd.current,
    toEnd: () => {
      atEnd.current = true;
      const element = scroller.current;
      if (element === null) return;
      element.scrollTop = element.scrollHeight;
      seen.current = heights(element);
    },
  };
  const { toEnd } = tools.current;

  // Before the pane is first painted, and before a message just posted is.
  useLayoutEffect(() => {
    const was = posted.current;
    posted.current = own;
    if (own !== undefined && own !== was) toEnd();
    else if (atEnd.current) toEnd();
    else if (scroller.current !== null) seen.current = heights(scroller.current);
  }, [own, toEnd, scroller]);

  // What is shown after that grows and shrinks without a render here: the pane with the
  // composer under it, its contents as images and previews load.
  useEffect(() => {
    const element = scroller.current;
    const inner = content.current;
    if (element === null || inner === null || typeof ResizeObserver === "undefined") return undefined;
    const resized = new ResizeObserver(() => {
      if (atEnd.current) element.scrollTop = element.scrollHeight;
      seen.current = heights(element);
    });
    resized.observe(element);
    resized.observe(inner);
    return () => resized.disconnect();
  }, [scroller, content]);

  return tools.current;
}
