/**
 * The main window's view of Mail's message windows (MessageApp.tsx): which window is in front,
 * and what the menu bar shows of a message window's conversation while it is.
 */

import { useEffect, useState } from "react";
import * as bridge from "@scribant/bridge";

import { isMessageWindow } from "./message.ts";

/** A message window in front: what the menu bar shows of its conversation, once it has said. */
export interface FrontMessage {
  readonly window: string;
  readonly reading: bridge.ReadingView | null;
}

/** The message window in front, if one is; null while the main window, or another, is. */
export function useFrontMessage(): FrontMessage | null {
  const [front, setFront] = useState<string | null>(null);
  const [reading, setReading] = useState<ReadonlyMap<string, bridge.ReadingView | null>>(new Map());
  useEffect(() => {
    const focused = bridge.onWindowFocused((label) => setFront(label));
    const told = bridge.onMailWindow(({ window, message }) => {
      if (message.kind !== "reading") return;
      setReading((before) => {
        const next = new Map(before);
        if (message.state === null) next.delete(window);
        else next.set(window, message.state);
        return next;
      });
    });
    return () => {
      void focused.then((unlisten) => unlisten());
      void told.then((unlisten) => unlisten());
    };
  }, []);
  if (front === null || !isMessageWindow(front)) return null;
  return { window: front, reading: reading.get(front) ?? null };
}
