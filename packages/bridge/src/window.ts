/**
 * The window the UI runs in. On the Mac the app bar is the title bar (spec 9.3), and makes room
 * for the window controls, which are hidden in full screen.
 */

import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

/**
 * Calls `onChange` with whether this window is in full screen: once now, and again whenever that
 * may have changed. Returns a function that stops listening.
 */
export async function watchFullScreen(onChange: (fullScreen: boolean) => void): Promise<UnlistenFn> {
  const window = getCurrentWindow();
  let last: boolean | null = null;
  const check = async (): Promise<void> => {
    const now = await window.isFullscreen();
    if (now !== last) {
      last = now;
      onChange(now);
    }
  };
  await check();
  // Entering and leaving full screen resizes the window.
  return window.onResized(() => {
    void check();
  });
}
