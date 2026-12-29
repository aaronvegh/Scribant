/**
 * Whether the person is looking at the app: its window is shown and has focus. What is open
 * while they look counts as read (decisions 0088, 0145).
 */

import { useEffect, useState } from "react";

/** Whether the person is looking: the window is shown and has focus. */
export function useLooking(): boolean {
  const looking = (): boolean => document.visibilityState === "visible" && document.hasFocus();
  const [is, setIs] = useState(looking);
  useEffect(() => {
    const changed = (): void => setIs(looking());
    document.addEventListener("visibilitychange", changed);
    window.addEventListener("focus", changed);
    window.addEventListener("blur", changed);
    return () => {
      document.removeEventListener("visibilitychange", changed);
      window.removeEventListener("focus", changed);
      window.removeEventListener("blur", changed);
    };
  }, []);
  return is;
}
