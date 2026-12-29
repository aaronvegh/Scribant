/**
 * A document's length as the validator counts it against the cap (decision 0027): its text's
 * characters, plus one for each paragraph, heading and code block's end, and one for each
 * mention, image and hard break. Characters are Unicode scalar values, as Rust's `chars()`.
 * The fixtures test that both sides agree.
 */

import type { JSONContent } from "@tiptap/core";

const LINE_ENDS = new Set(["paragraph", "heading", "codeBlock"]);
const ONE_EACH = new Set(["mention", "image", "hardBreak"]);

export function richTextChars(node: JSONContent): number {
  let count = 0;
  if (node.type === "text") {
    count += [...(node.text ?? "")].length;
  } else if (node.type !== undefined && ONE_EACH.has(node.type)) {
    count += 1;
  }
  for (const child of node.content ?? []) {
    count += richTextChars(child);
  }
  if (node.type !== undefined && LINE_ENDS.has(node.type)) {
    count += 1;
  }
  return count;
}

/**
 * The document as it is sent: without the empty paragraphs the editor keeps at the end, so that
 * a cursor can always go below a table or a code block.
 */
export function sendable(doc: JSONContent): JSONContent {
  const content = [...(doc.content ?? [])];
  while (content.length > 1 && content.at(-1)?.type === "paragraph" && (content.at(-1)?.content ?? []).length === 0) {
    content.pop();
  }
  return { ...doc, content };
}

/**
 * Whether the document holds anything the person wrote: text that is not only spaces, a mention
 * or an image. The editor's empty document is one empty paragraph, which the length counts as a
 * line's end, so the length cannot say this.
 */
export function hasWords(doc: JSONContent | null): boolean {
  if (doc === null) return false;
  if (doc.type === "text") return (doc.text ?? "").trim() !== "";
  if (doc.type === "mention" || doc.type === "image") return true;
  return (doc.content ?? []).some(hasWords);
}
