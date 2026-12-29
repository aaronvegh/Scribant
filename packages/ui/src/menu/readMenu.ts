/**
 * Reading a menu's items for iOS's own context menu (decision 0133): what the items drew in
 * place of themselves, in order, put in the system's terms. Apart from React, so it is tested
 * on its own.
 */

import type { LucideIcon } from "lucide-react";

/** Where a thing stands on the page, in CSS pixels from its top left corner. */
export interface PressRect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

/** One action of the menu, or with `items` a submenu of them. */
export interface PressMenuItem {
  /** Names the action to `choose`: `m0`, `m1`… in the order the menu shows them. */
  readonly id: string;
  readonly title: string;
  readonly icon: LucideIcon | null;
  /** Items with the same group stand together, with a line between groups. */
  readonly group: string;
  readonly danger: boolean;
  readonly enabled: boolean;
  readonly items: readonly PressMenuItem[];
}

/** One of the small items in the row across the menu's top: a quick reaction, or more. */
export interface PressStripItem {
  readonly id: string;
  /** What a screen reader reads. */
  readonly title: string;
  /** An emoji, or `null` where there is an icon. */
  readonly emoji: string | null;
  readonly icon: LucideIcon | null;
  /** Whether the person has chosen it already: their own reaction. */
  readonly chosen: boolean;
}

/** A menu as the system is given it. */
export interface PressMenuDescription {
  readonly at: PressRect;
  readonly strip: readonly PressStripItem[];
  readonly items: readonly PressMenuItem[];
}

/** A quick reaction, or the like, for the row across the menu's top. */
export interface StripEntry {
  readonly title: string;
  readonly emoji?: string;
  readonly icon?: LucideIcon;
  readonly chosen?: boolean;
  readonly onAction: () => void;
}

/** What an item said of itself as it was read. */
export interface Entry {
  readonly title: string;
  readonly icon: LucideIcon | null;
  readonly danger: boolean;
  readonly enabled: boolean;
  readonly run: (() => void) | null;
}

/** The little of an element that reading needs. */
export interface Marker {
  readonly children: ArrayLike<Marker>;
  getAttribute(name: string): string | null;
}

/** The menu's items, in the order and the groups the markers stand in. */
export function readMenu(root: Marker, entries: ReadonlyMap<string, Entry>): { readonly items: PressMenuItem[]; readonly runs: Map<string, () => void> } {
  const runs = new Map<string, () => void>();
  let next = 0;
  const read = (parent: Marker): PressMenuItem[] => {
    const items: PressMenuItem[] = [];
    let group = 0;
    let filled = false;
    const visit = (element: Marker): void => {
      for (const child of Array.from(element.children)) {
        const kind = child.getAttribute("data-press");
        if (kind === null) {
          visit(child);
          continue;
        }
        if (kind === "break") {
          if (filled) group += 1;
          filled = false;
          continue;
        }
        const entry = entries.get(child.getAttribute("data-key") ?? "");
        if (entry === undefined) continue;
        const id = `m${String(next)}`;
        next += 1;
        const inner = kind === "submenu" ? read(child) : [];
        // A submenu with nothing in it is left out, as it would do nothing.
        if (kind === "submenu" && inner.length === 0) continue;
        if (entry.run !== null && kind === "item") runs.set(id, entry.run);
        items.push({ id, title: entry.title, icon: entry.icon, group: `g${String(group)}`, danger: entry.danger, enabled: entry.enabled && (kind === "submenu" || entry.run !== null), items: inner });
        filled = true;
      }
    };
    visit(parent);
    return items;
  };
  return { items: read(root), runs };
}

/** The row across the top, in the system's words, and what each item does. */
export function readStrip(strip: readonly StripEntry[], runs: Map<string, () => void>): PressStripItem[] {
  return strip.slice(0, 4).map((entry, index) => {
    const id = `r${String(index)}`;
    runs.set(id, entry.onAction);
    return { id, title: entry.title, emoji: entry.emoji ?? null, icon: entry.icon ?? null, chosen: entry.chosen ?? false };
  });
}

