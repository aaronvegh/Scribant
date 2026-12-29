/**
 * A window shown as a sheet of the system's on iOS (decision 0129): a mail being written, or
 * Settings.
 *
 * The sheet's Cancel or Done, or a swipe down, asks the page to close with this event
 * (`Sheet.swift`). The page asks Tauri to close its window, as the Mac's close button does, so
 * what a window does as it closes is the same on both: a mail being written asks about its draft,
 * and Settings simply goes.
 */

import * as bridge from "@scribant/bridge";

/** The event the sheet sends. */
export const CLOSE_ASKED = "scribant:close";

/** Closes this page's window when its sheet asks. On the Mac nothing sends the event. */
export function closeWhenAsked(): void {
  window.addEventListener(CLOSE_ASKED, () => {
    bridge.closeWindow().catch((error: unknown) => console.error("closing a sheet's window", error));
  });
}

/**
 * Titles this page's window: the Mac's title bar, or, on iOS, where a window has no title of its
 * own, the sheet's bar, which shows the page's.
 */
export function titleWindow(title: string): void {
  document.title = title;
  bridge.setTitle(title).catch((error: unknown) => console.error("titling a window", error));
}
