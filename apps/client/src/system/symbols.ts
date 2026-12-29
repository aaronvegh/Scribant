/**
 * The SF Symbols of iOS's own bars (decision 0126): the one place an app or an item of the bar
 * is given its symbol. The symbols themselves are the short list in the Rust gate
 * (`src-tauri/src/shell.rs`), which the bridge's `ShellSymbol` is written from; a symbol not on
 * that list does not compile here and would not pass there.
 */

import type { ShellSymbol } from "@scribant/bridge";
import {
  Archive,
  Bell,
  BellOff,
  Bookmark,
  BookmarkMinus,
  CornerUpLeft,
  Forward,
  Inbox,
  Link,
  Mail,
  MailOpen,
  MailWarning,
  MessageSquareReply,
  Pencil,
  Pin,
  PinOff,
  SmilePlus,
  Star,
  StarOff,
  Trash2,
  type LucideIcon,
} from "lucide-react";
import type { SwitcherIcon, SystemItemId } from "@scribant/ui";

/** Each built-in app's symbol, by its id. */
const APP_SYMBOLS: Readonly<Record<string, ShellSymbol>> = {
  home: "house.fill",
  chat: "bubble.left.and.bubble.right.fill",
  mail: "envelope.fill",
  docs: "doc.text.fill",
  issues: "ladybug.fill",
};

/** An app with no symbol of its own: a team's. */
const OTHER_APP: ShellSymbol = "square.grid.2x2.fill";

/** The symbol of an app's tab. */
export function appSymbol(app: string): ShellSymbol {
  return APP_SYMBOLS[app] ?? OTHER_APP;
}

/** The symbol of each item the shell puts in the navigation bar. */
export const ITEM_SYMBOLS: Readonly<Record<SystemItemId, ShellSymbol>> = {
  ask: "sparkles",
  account: "person.crop.circle",
  compose: "square.and.pencil",
  add: "plus",
  share: "square.and.arrow.up",
  comments: "text.bubble",
  versions: "clock.arrow.circlepath",
  info: "info.circle",
  close: "xmark",
  people: "person.2",
  star: "star",
  unstar: "star.fill",
  archive: "archivebox",
  inbox: "tray",
  delete: "trash",
};

/**
 * The symbol iOS's context menu shows for an icon of the page's menus (decision 0133): the same
 * meaning in the system's own drawing. An icon with none shows no symbol there, as an item with
 * no icon shows none on the Mac.
 */
const MENU_SYMBOLS = new Map<LucideIcon, ShellSymbol>([
  [Pencil, "pencil"],
  [Pin, "pin"],
  [PinOff, "pin.slash"],
  [Bookmark, "bookmark"],
  [BookmarkMinus, "bookmark.slash"],
  [Bell, "bell"],
  [BellOff, "bell.slash"],
  [MailWarning, "envelope.badge"],
  [MailOpen, "envelope.open"],
  [Mail, "envelope"],
  [Link, "link"],
  [Trash2, "trash"],
  [MessageSquareReply, "arrowshape.turn.up.left"],
  [CornerUpLeft, "arrowshape.turn.up.left"],
  [Forward, "arrowshape.turn.up.right"],
  [Star, "star"],
  [StarOff, "star.slash"],
  [Inbox, "tray"],
  [Archive, "archivebox"],
  [SmilePlus, "face.smiling"],
]);

/** The system's symbol for a menu's icon, if it has one. */
export function menuSymbol(icon: LucideIcon): ShellSymbol | null {
  return MENU_SYMBOLS.get(icon) ?? null;
}

/** The symbol of each kind of Go To's rows, as the system draws them (decision 0135). */
export const GO_TO_SYMBOLS: Readonly<Record<SwitcherIcon, ShellSymbol>> = {
  recent: "clock.arrow.circlepath",
  search: "magnifyingglass",
  savedSearch: "bookmark",
  person: "person.crop.circle",
  space: "square.stack.3d.up",
  channel: "number",
  direct: "bubble.left",
  message: "bubble.left",
  mailbox: "tray",
  mail: "envelope",
  file: "doc",
};
