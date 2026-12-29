/**
 * The editor's schema: exactly the nodes, marks and attributes of Scribant Rich Text (spec 8.1,
 * decision 0027), whose one definition is `scribant_model::rich_text` in Rust. Tiptap's own
 * extensions add attributes the format does not have (a link's `target`, a list's `type`, a
 * cell's `colwidth`), and the validator refuses unknown attributes, so each such extension is
 * narrowed here to the format's. The editor's output is tested against the validator through
 * the fixtures beside this file (decision 0049).
 *
 * This module reads no DOM, so the schema can be built in Node to write those fixtures.
 */

import { mergeAttributes, Node, type AnyExtension, type Extensions } from "@tiptap/core";
import { Link } from "@tiptap/extension-link";
import { OrderedList } from "@tiptap/extension-list";
import Mention from "@tiptap/extension-mention";
import { TableCell, TableHeader, TableKit } from "@tiptap/extension-table";
import StarterKit from "@tiptap/starter-kit";

/** The most characters a body may hold (spec 5.13, 8.1): `MAX_RICH_TEXT_CHARS` in Rust. */
export const MAX_RICH_TEXT_CHARS = 40_000;
/** The most characters in a link's address, a mention's label or an image's alternative text. */
export const MAX_HREF_CHARS = 2_000;
export const MAX_LABEL_CHARS = 1_000;

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/**
 * Whether a link may go to `href`, by the validator's rule: an `https://`, `http://` or
 * `mailto:` address, or `coldline:` and an object's id, without spaces, at most 2,000
 * characters. Anything else, `javascript:` and `data:` among them, is refused.
 */
export function linkAllowed(href: string): boolean {
  if ([...href].length > MAX_HREF_CHARS || /[\s\p{Cc}]/u.test(href)) {
    return false;
  }
  if (href.startsWith("coldline:")) {
    return UUID.test(href.slice("coldline:".length));
  }
  return ["https://", "http://", "mailto:"].some((scheme) => href.length > scheme.length && href.slice(0, scheme.length).toLowerCase() === scheme);
}

/** Who a mention names: a user or group by id, or everyone online (`here`) or every member (`channel`). */
export type MentionKind = "user" | "group" | "here" | "channel";

export interface MentionAttrs {
  readonly kind: MentionKind;
  /** The principal's id; none for `here` and `channel`. */
  readonly id: string | null;
  /** The name as written. Readers see the current name. */
  readonly label: string;
}

/** What the schema needs from the page: none of it changes what a document holds. */
export interface SchemaOptions {
  /** The address an image's file is shown from: a `scribant-blob:` URL in the app. */
  readonly imageUrl?: (file: string) => string;
  /** Mentions' suggestion popup, from the composer; none where mentions are only shown. */
  readonly mentionSuggestion?: Record<string, unknown>;
  /** A collaborative document's editor, whose undo is Yjs's, per person, not the editor's own. */
  readonly collaborative?: boolean;
}

/** A link with only an address, opened by the app, not by a click in the editor. */
const ScribantLink = Link.extend({
  addAttributes() {
    return { href: { default: null } };
  },
}).configure({
  openOnClick: false,
  autolink: true,
  linkOnPaste: true,
  defaultProtocol: "https",
  protocols: ["mailto", "coldline"],
  isAllowedUri: (url) => linkAllowed(url),
  shouldAutoLink: (url) => linkAllowed(url),
});

/** An ordered list numbered from `start`, without Tiptap's `type`. */
const ScribantOrderedList = OrderedList.extend({
  addAttributes() {
    return {
      start: {
        default: 1,
        parseHTML: (element: HTMLElement) => (element.hasAttribute("start") ? Number.parseInt(element.getAttribute("start") ?? "", 10) || 1 : 1),
      },
    };
  },
});

/** A cell spanning columns and rows, without a stored width or alignment. */
const spans = {
  colspan: { default: 1, parseHTML: (element: HTMLElement) => Number(element.getAttribute("colspan") ?? 1) || 1 },
  rowspan: { default: 1, parseHTML: (element: HTMLElement) => Number(element.getAttribute("rowspan") ?? 1) || 1 },
};
const ScribantTableCell = TableCell.extend({ addAttributes: () => spans });
const ScribantTableHeader = TableHeader.extend({ addAttributes: () => spans });

/** A mention of a principal, or of `here` or `channel`, shown as "@" and its label. */
export function scribantMention(suggestion: Record<string, unknown> | undefined): AnyExtension {
  return Mention.extend({
    addAttributes() {
      return {
        kind: { default: "user", parseHTML: (element: HTMLElement) => element.getAttribute("data-kind") ?? "user" },
        id: { default: null, parseHTML: (element: HTMLElement) => element.getAttribute("data-id") },
        label: { default: "", parseHTML: (element: HTMLElement) => element.getAttribute("data-label") ?? "" },
      };
    },
    renderHTML({ node, HTMLAttributes }) {
      const attrs = node.attrs as MentionAttrs;
      return [
        "span",
        mergeAttributes(HTMLAttributes, {
          class: "cl-mention",
          "data-type": "mention",
          "data-kind": attrs.kind,
          ...(attrs.id === null ? {} : { "data-id": attrs.id }),
          "data-label": attrs.label,
        }),
        `@${attrs.label}`,
      ];
    },
    renderText({ node }) {
      return `@${(node.attrs as MentionAttrs).label}`;
    },
  }).configure(suggestion === undefined ? {} : { suggestion });
}

/**
 * An image of a file object, inline. It is drawn from the file through the app, never from a
 * web address (decision 0027), so pasted web images are not kept.
 */
function scribantImage(imageUrl: ((file: string) => string) | undefined): AnyExtension {
  return Node.create({
    name: "image",
    inline: true,
    group: "inline",
    atom: true,
    draggable: true,
    addAttributes() {
      return {
        file: { default: null, parseHTML: (element: HTMLElement) => element.getAttribute("data-coldline-file") },
        alt: { default: "", parseHTML: (element: HTMLElement) => element.getAttribute("alt") ?? "" },
      };
    },
    parseHTML() {
      return [{ tag: "img[data-coldline-file]" }];
    },
    renderHTML({ node }) {
      const file = String(node.attrs["file"] ?? "");
      return [
        "img",
        {
          class: "cl-image",
          "data-coldline-file": file,
          alt: String(node.attrs["alt"] ?? ""),
          ...(imageUrl === undefined ? {} : { src: imageUrl(file) }),
        },
      ];
    },
  });
}

/** The extensions of Scribant Rich Text, and nothing else. */
export function richTextExtensions(options: SchemaOptions = {}): Extensions {
  return [
    StarterKit.configure({
      heading: { levels: [1, 2, 3] },
      link: false,
      orderedList: false,
      // The composer's own Enter handling, and Undo, are in the composer. A collaborative
      // document undoes through Yjs, so that one person's undo never takes back another's.
      ...(options.collaborative === true ? { undoRedo: false as const } : {}),
    }),
    ScribantLink,
    ScribantOrderedList,
    TableKit.configure({ table: { resizable: false }, tableCell: false, tableHeader: false }),
    ScribantTableCell,
    ScribantTableHeader,
    scribantMention(options.mentionSuggestion),
    scribantImage(options.imageUrl),
  ];
}
