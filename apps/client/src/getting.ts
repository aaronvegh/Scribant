/**
 * How far the current device has got in getting its org, as the bar under the app bar shows it
 * (decision 0172). A snapshot that takes less than a second, as a short catch-up does, shows
 * nothing: the bar would only flash.
 */

import { useEffect, useState } from "react";
import type { Getting } from "@scribant/bridge";

/** How long a snapshot runs before the bar shows. */
export const SHOW_AFTER_MS = 1000;

/** `getting` once it has lasted [`SHOW_AFTER_MS`], until it ends; null before and after. */
export function useShownGetting(account: string | null, getting: Getting | null): Getting | null {
  const going = getting !== null;
  const [shown, setShown] = useState(false);
  useEffect(() => {
    setShown(false);
    if (!going) return;
    const timer = window.setTimeout(() => setShown(true), SHOW_AFTER_MS);
    return () => window.clearTimeout(timer);
  }, [account, going]);
  return shown ? getting : null;
}
