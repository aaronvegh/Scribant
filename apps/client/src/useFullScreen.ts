import { useEffect, useState } from "react";
import { watchFullScreen } from "@scribant/bridge";

/**
 * Whether the window is in full screen, where macOS hides the window controls, so the app bar
 * need not make room for them (spec 9.3). Until it is known, and if it cannot be, the window is
 * taken to be in a window.
 */
export function useFullScreen(): boolean {
  const [fullScreen, setFullScreen] = useState(false);
  useEffect(() => {
    let stop: (() => void) | null = null;
    let ended = false;
    watchFullScreen(setFullScreen)
      .then((unlisten) => {
        if (ended) {
          unlisten();
        } else {
          stop = unlisten;
        }
      })
      .catch(() => setFullScreen(false));
    return () => {
      ended = true;
      stop?.();
    };
  }, []);
  return fullScreen;
}
