/**
 * Whose shell the page stands in (decision 0126): its own, on the Mac, or iOS's.
 */

import { useEffect, useState } from "react";
import * as bridge from "@scribant/bridge";
import type { Platform, ShellGeometry } from "@scribant/bridge";

import { iosChrome, iosDetailChrome, type IosChrome } from "./chrome.ts";

let asked: Promise<Platform> | null = null;

/** What the page is running on: asked of the core once, and `null` until it answers. */
export function usePlatform(): Platform | null {
  const [platform, setPlatform] = useState<Platform | null>(null);
  useEffect(() => {
    let current = true;
    asked ??= bridge.platform();
    asked
      .then((answer) => {
        if (current) setPlatform(answer);
      })
      .catch((error: unknown) => {
        // The core always answers; if it could not, the page keeps its own shell.
        console.error("asking what the page runs on", error);
        if (current) setPlatform("mac");
      });
    return () => {
      current = false;
    };
  }, []);
  return platform;
}

/**
 * Which page this is (decision 0128): the detail column's page is the app's page again, told by
 * its address. Every other is the main page.
 */
export const PAGE_ROLE: "main" | "detail" = typeof location !== "undefined" && location.hash === "#detail" ? "detail" : "main";

let chrome: IosChrome | null = null;

/** iOS's shell: one for the page, which begins to watch it when first asked for. */
export function iosShell(): IosChrome {
  const failed = (error: unknown): void => console.error("iOS's shell did not take a message", error);
  chrome ??= PAGE_ROLE === "detail" ? iosDetailChrome(bridge, failed) : iosChrome(bridge, failed);
  return chrome;
}

/** The page's surroundings as iOS's shell last gave them; `null` on the Mac, and until it has. */
export function useSurroundings(shell: IosChrome | null): ShellGeometry | null {
  const [geometry, setGeometry] = useState<ShellGeometry | null>(null);
  useEffect(() => shell?.onGeometry(setGeometry), [shell]);
  return geometry;
}

/**
 * Keeps the page clear of what the system has over it by the safe areas iOS's shell measures
 * for its web view (decision 0131): the bars, the sidebar over what is chosen, and the keyboard.
 * WebKit's own `env(safe-area-inset-*)` left the sidebar out and kept the iPhone Duo's side bar
 * where there was none (Aaron, 2026-11-27). Until the shell has said, the page keeps WebKit's.
 */
export function useSafeAreas(geometry: ShellGeometry | null): void {
  const top = geometry?.safeTop;
  const right = geometry?.safeRight;
  const bottom = geometry?.safeBottom;
  const left = geometry?.safeLeft;
  useEffect(() => {
    if (top === undefined || right === undefined || bottom === undefined || left === undefined) return;
    const style = document.documentElement.style;
    const sides = { top, right, bottom, left };
    for (const [side, inset] of Object.entries(sides)) style.setProperty(`--cl-system-${side}`, `${inset}px`);
    return () => {
      for (const side of Object.keys(sides)) style.removeProperty(`--cl-system-${side}`);
    };
  }, [top, right, bottom, left]);
}
