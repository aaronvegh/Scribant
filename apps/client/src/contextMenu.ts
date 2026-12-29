/**
 * The right-click menu (spec 9.2): a native one, never the web view's, whose Reload and
 * Inspect have no place in an app. In text the person can edit it offers Cut, Copy, Paste and
 * Select All; over selected text, Copy; anywhere else, nothing, as in a Mac app's chrome.
 * Components with a menu of their own, such as a chat message's, show it instead.
 */

import type { MenuEntry } from "@scribant/bridge";
import type { Translate } from "@scribant/ui";

/** What is under the pointer, as far as the menu cares. */
export interface Under {
  /** Text the person can edit: a field, or the composer. */
  readonly editable: boolean;
  /** Whether any text is selected. */
  readonly selected: boolean;
}

/** The menu for what is under the pointer, or none. */
export function contextMenu(under: Under, t: Translate): readonly MenuEntry[] | null {
  if (under.editable) {
    return [
      { kind: "standard", item: "cut", label: t("menu-cut") },
      { kind: "standard", item: "copy", label: t("menu-copy") },
      { kind: "standard", item: "paste", label: t("menu-paste") },
      { kind: "separator" },
      { kind: "standard", item: "selectAll", label: t("menu-select-all") },
    ];
  }
  if (under.selected) return [{ kind: "standard", item: "copy", label: t("menu-copy") }];
  return null;
}
