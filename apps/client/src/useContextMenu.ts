/** The native right-click menu in place of the web view's, in the window that uses it. */

import { useEffect } from "react";
import * as bridge from "@scribant/bridge";
import { useStrings } from "@scribant/ui";

import { contextMenu, type Under } from "./contextMenu.ts";

const EDITABLE = 'input:not([readonly]):not([disabled]), textarea:not([readonly]):not([disabled]), [contenteditable="true"], [contenteditable=""]';

function under(event: MouseEvent): Under {
  const target = event.target instanceof Element ? event.target : null;
  const selection = document.getSelection();
  return {
    editable: target?.closest(EDITABLE) != null,
    selected: selection !== null && !selection.isCollapsed && selection.toString().trim() !== "",
  };
}

/** Replaces the web view's right-click menu in this window with the native one. */
export function useContextMenu(): void {
  const t = useStrings();
  useEffect(() => {
    const listener = (event: MouseEvent): void => {
      // A component that showed its own menu has already said so.
      if (event.defaultPrevented) return;
      event.preventDefault();
      const entries = contextMenu(under(event), t);
      if (entries !== null) {
        bridge.contextMenu([...entries]).catch((error: unknown) => console.warn("showing the context menu", error));
      }
    };
    document.addEventListener("contextmenu", listener);
    return () => document.removeEventListener("contextmenu", listener);
  }, [t]);
}
