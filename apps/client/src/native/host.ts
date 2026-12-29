/**
 * What a document's page and its native window say to each other (decision 0178). The window
 * holds the document's session with the core; the page mirrors the document and draws it. Both
 * ways it is JSON: the page posts to the window's message handler, and the window calls
 * `receive` on the page. Bytes travel as base64.
 */

import type { GlyphColor } from "@scribant/tokens";

/** Someone the page may name: beside a cursor, in a suggestion, or after an `@`. */
export interface HostPerson {
  readonly id: string;
  readonly name: string;
  /** The glyph colour that holds the person's colour in the window, which the look sets. */
  readonly color: GlyphColor;
}

/** The document's title and who it is by, drawn at the top of the page; the window words it. */
export interface HostHead {
  readonly title: string;
  readonly byline: string;
  /** The owner, for their picture beside the byline; none shows none. */
  readonly owner: string | null;
}

/** What the window tells the page. */
export type FromHost =
  | {
      readonly kind: "open";
      /** The whole document, as one update. */
      readonly state: string;
      readonly me: string;
      readonly editable: boolean;
      readonly suggesting: boolean;
      /** Whether the person may rename the document, by its title on the page. */
      readonly renamable: boolean;
      /** The document was just made: its title is chosen, for the person to name it first. */
      readonly naming: boolean;
      readonly head: HostHead;
      readonly people: readonly HostPerson[];
      /** The window's own colours and fonts, as custom properties, so the page is of a piece with it. */
      readonly look: Readonly<Record<string, string>>;
    }
  /** A text or Markdown file in place of a document: its content as rich text, not shared as it is typed. */
  | {
      readonly kind: "openFile";
      readonly content: Readonly<Record<string, unknown>>;
      /** Plain text, shown as it is; otherwise Markdown, shown as what it says. */
      readonly plain: boolean;
      readonly editable: boolean;
      readonly head: HostHead;
      readonly people: readonly HostPerson[];
      readonly look: Readonly<Record<string, string>>;
    }
  | { readonly kind: "update"; readonly update: string }
  | { readonly kind: "access"; readonly editable: boolean; readonly suggesting: boolean; readonly renamable: boolean }
  | { readonly kind: "head"; readonly head: HostHead }
  | { readonly kind: "people"; readonly people: readonly HostPerson[] }
  | { readonly kind: "look"; readonly look: Readonly<Record<string, string>> }
  | { readonly kind: "cursors"; readonly cursors: readonly { readonly person: string; readonly anchor: string; readonly head: string }[] }
  /** Something from the window's bar or menus, done to the selection. */
  | { readonly kind: "command"; readonly name: Command; readonly level?: number; readonly href?: string | null; readonly files?: readonly string[]; readonly at?: "start" }
  /** Puts the caret where the window says, in the page's own coordinates: where something was dropped. */
  | { readonly kind: "caret"; readonly x: number; readonly y: number }
  /** Marks the selection as what a new comment is about. */
  | { readonly kind: "comment"; readonly id: string }
  /** Takes a comment's mark off: one begun and not posted. */
  | { readonly kind: "removeComment"; readonly id: string }
  /** The comment chosen in the window's panel, to light up and bring into view. */
  | { readonly kind: "activeComment"; readonly id: string | null }
  /** Shows the document against a version's snapshot, or with none as it is. */
  | { readonly kind: "compare"; readonly snapshot: string | null };

export type Command = "bold" | "italic" | "underline" | "strike" | "paragraph" | "heading" | "bulletList" | "orderedList" | "table" | "link" | "image" | "undo" | "redo" | "focus";

/** What is in force where the selection is, for the window's bar to show. */
export interface PageState {
  readonly bold: boolean;
  readonly italic: boolean;
  readonly underline: boolean;
  readonly strike: boolean;
  /** The link the selection is in. */
  readonly link: string | null;
  readonly bulletList: boolean;
  readonly orderedList: boolean;
  /** 0 for body text, or a heading's level. */
  readonly heading: number;
  readonly table: boolean;
  readonly canUndo: boolean;
  readonly canRedo: boolean;
  /** Whether words are selected: what a comment can be about. */
  readonly selected: boolean;
}

/** A suggestion as the words show it. */
export interface PageSuggestion {
  readonly id: string;
  readonly by: string;
  readonly at: number | null;
  readonly inserted: string | null;
  readonly deleted: string | null;
}

/** What the page tells the window. */
export type ToHost =
  /** The page is loaded and listening: the window opens the document for it. */
  | { readonly kind: "ready" }
  /** What the person changed. */
  | { readonly kind: "update"; readonly update: string }
  /** A file's content after a change, as rich text: the window saves it once the typing pauses. */
  | { readonly kind: "content"; readonly content: Readonly<Record<string, unknown>> }
  /** Where the selection is, as two relative positions; neither when the page lost it. */
  | { readonly kind: "selection"; readonly anchor: string | null; readonly head: string | null }
  | { readonly kind: "state"; readonly state: PageState }
  /** The comments and suggestions in the words, in the order they appear. */
  | { readonly kind: "notes"; readonly order: readonly { readonly kind: "comment" | "suggestion"; readonly id: string }[]; readonly suggestions: readonly PageSuggestion[] }
  /** The words a comment was begun on, once they are marked; none if nothing was selected. */
  | { readonly kind: "commentBegun"; readonly id: string; readonly quote: string | null }
  /** The person clicked words a comment is about. */
  | { readonly kind: "chooseComment"; readonly id: string }
  | { readonly kind: "openLink"; readonly href: string }
  /** The person renamed the document by its title on the page. */
  | { readonly kind: "rename"; readonly title: string };

interface HostWindow {
  readonly webkit?: { readonly messageHandlers?: { readonly document?: { readonly postMessage: (message: ToHost) => void } } };
  nativeDocument?: { receive: (message: FromHost) => void };
}

const host = window as unknown as HostWindow;

/** Tells the window something. Outside a window, as in a browser, nobody hears. */
export function tell(message: ToHost): void {
  host.webkit?.messageHandlers?.document?.postMessage(message);
}

/** Hears what the window says; returns what stops it. */
export function listen(handler: (message: FromHost) => void): () => void {
  host.nativeDocument = { receive: handler };
  return () => {
    if (host.nativeDocument?.receive === handler) delete host.nativeDocument;
  };
}

/** Bytes as base64. */
export function toBase64(bytes: Uint8Array): string {
  let binary = "";
  // In pieces: a whole document's bytes are more arguments than a call takes.
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(binary);
}
