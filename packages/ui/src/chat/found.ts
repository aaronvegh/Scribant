/**
 * Landing on a message opened from elsewhere, such as a search result (decision 0078): once it
 * is shown, it is scrolled to the middle of its pane and marked for a moment. A request is new
 * each time it is made, so opening the same message again lands on it again.
 */

import { useEffect, useRef, type RefObject } from "react";

/** How long a message landed on stays marked: its highlight's length in message.css. */
const FOUND_MS = 2400;

/** A message to land on, and when it was asked for. */
export interface Found {
  readonly id: string;
  readonly at: number;
}

/**
 * Scrolls `found` into the middle of `scroller` once a row for it is there, and marks it with
 * `data-found` for as long as its highlight plays. `rows` changes as rows arrive: landing waits for
 * the row, then happens once for each request.
 */
export function useFound(scroller: RefObject<HTMLElement | null>, found: Found | null | undefined, rows: unknown): void {
  const landed = useRef<Found | null>(null);
  useEffect(() => {
    const element = scroller.current;
    if (element === null || found === null || found === undefined || landed.current === found) return;
    const row = [...element.querySelectorAll<HTMLElement>("[data-message]")].find((r) => r.dataset["message"] === found.id);
    if (row === undefined) return;
    landed.current = found;
    row.scrollIntoView({ block: "center" });
    row.dataset["found"] = "";
    // Cleared after the highlight's time, not at its end: with animations off there is none.
    setTimeout(() => {
      delete row.dataset["found"];
    }, FOUND_MS);
  }, [scroller, found, rows]);
}
