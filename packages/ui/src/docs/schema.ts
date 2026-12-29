/**
 * A document's schema: Scribant Rich Text, with the marks a document adds (spec 8.4, decision 0013).
 *
 * - `comment` anchors a comment to its text. It carries the comment's id, overlaps other comments,
 *   and typing at either edge does not extend it.
 * - `insertion` and `deletion` are suggestion mode's tracked changes, each with its suggestion's
 *   id, author and time, until someone accepts or rejects them.
 * - `ychange` is only in the editor that compares a version with now: what Yjs says was added
 *   or removed between them. It is never saved.
 */

import { getSchema, Mark, mergeAttributes, type Extensions, type JSONContent } from "@tiptap/core";
import { Node as PmNode } from "@tiptap/pm/model";

import { richTextExtensions, type SchemaOptions } from "../composer/schema.ts";

const Comment = Mark.create({
  name: "comment",
  inclusive: false,
  excludes: "",
  addAttributes: () => ({
    id: { default: null, parseHTML: (el) => el.getAttribute("data-comment"), renderHTML: (a) => ({ "data-comment": a["id"] }) },
  }),
  parseHTML: () => [{ tag: "span[data-comment]" }],
  renderHTML: ({ HTMLAttributes }) => ["span", mergeAttributes(HTMLAttributes, { class: "cl-doc-comment" }), 0],
});

function tracked(name: "insertion" | "deletion", tag: "ins" | "del") {
  return Mark.create({
    name,
    inclusive: false,
    addAttributes: () => ({
      id: { default: null, parseHTML: (el) => el.getAttribute("data-suggestion"), renderHTML: (a) => ({ "data-suggestion": a["id"] }) },
      by: { default: null, parseHTML: (el) => el.getAttribute("data-by"), renderHTML: (a) => ({ "data-by": a["by"] }) },
      // When, in milliseconds since 1970.
      at: { default: null, parseHTML: (el) => Number(el.getAttribute("data-at")) || null, renderHTML: (a) => (a["at"] === null ? {} : { "data-at": String(a["at"]) }) },
    }),
    parseHTML: () => [{ tag }],
    renderHTML: ({ HTMLAttributes }) => [tag, mergeAttributes(HTMLAttributes, { class: `cl-doc-${name}` }), 0],
  });
}

/** What changed between two versions, as the comparing editor shows it. */
const YChange = Mark.create({
  name: "ychange",
  inclusive: false,
  excludes: "",
  addAttributes: () => ({ user: { default: null }, type: { default: null }, color: { default: null } }),
  parseHTML: () => [],
  renderHTML: ({ mark }) => (mark.attrs["type"] === "removed" ? ["del", { class: "cl-doc-deletion" }, 0] : ["ins", { class: "cl-doc-insertion" }, 0]),
});

/** The extensions of a document: Scribant Rich Text, comments and suggestions. */
export function documentExtensions(options: SchemaOptions = {}): Extensions {
  return [...richTextExtensions(options), Comment, tracked("insertion", "ins"), tracked("deletion", "del")];
}

/** The extensions of the editor comparing a version with now: a document's, and what changed. */
export function comparingExtensions(options: SchemaOptions = {}): Extensions {
  return [...documentExtensions(options), YChange];
}

/** Where `phrase` first appears in `content`, as editor positions, or null. For stories and tests. */
export function findText(content: JSONContent, phrase: string): { readonly from: number; readonly to: number } | null {
  const doc = PmNode.fromJSON(getSchema(documentExtensions()), content);
  let found: { from: number; to: number } | null = null;
  doc.descendants((node, pos) => {
    if (found !== null) return false;
    if (!node.isTextblock) return true;
    const at = node.textContent.indexOf(phrase);
    if (at >= 0) {
      // Text in a textblock starts one position in; text nodes alone follow it.
      found = { from: pos + 1 + at, to: pos + 1 + at + phrase.length };
    }
    return false;
  });
  return found;
}
