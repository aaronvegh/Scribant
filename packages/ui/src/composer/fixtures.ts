/**
 * Documents the editor makes, one for each node, mark and attribute of Scribant Rich Text, as
 * people write them. `documents.test.ts` puts each through the editor's schema, as the editor
 * would hold it, and keeps the result in `editor-documents.json`; the Rust validator's test
 * (`scribant-model/tests/editor_documents.rs`) checks that each is accepted, already canonical,
 * and counted as here (decision 0049). The stories type some of them and expect these.
 */

import type { JSONContent } from "@tiptap/core";

export const ADA = "019a0000-0000-7000-8000-000000000001";
export const DESIGNERS = "019a0000-0000-7000-8000-000000000002";
export const PHOTO = "019a0000-0000-7000-8000-000000000003";
export const ROADMAP = "019a0000-0000-7000-8000-000000000004";

const text = (value: string, marks?: JSONContent["marks"]): JSONContent => ({ type: "text", text: value, ...(marks === undefined ? {} : { marks }) });
const p = (...content: JSONContent[]): JSONContent => ({ type: "paragraph", ...(content.length === 0 ? {} : { content }) });
const doc = (...content: JSONContent[]): JSONContent => ({ type: "doc", content });
const item = (...content: JSONContent[]): JSONContent => ({ type: "listItem", content });

export const DOCUMENTS: Readonly<Record<string, JSONContent>> = {
  empty: doc(p()),
  plain: doc(p(text("Ship it on Monday."))),
  "two paragraphs": doc(p(text("First.")), p(text("Second."))),
  "hard break": doc(p(text("line one"), { type: "hardBreak" }, text("line two"))),
  "every mark": doc(
    p(
      text("bold", [{ type: "bold" }]),
      text(" "),
      text("italic", [{ type: "italic" }]),
      text(" "),
      text("underline", [{ type: "underline" }]),
      text(" "),
      text("strike", [{ type: "strike" }]),
      text(" "),
      text("code", [{ type: "code" }]),
      text(" "),
      text("all", [{ type: "bold" }, { type: "italic" }, { type: "underline" }, { type: "strike" }]),
    ),
  ),
  links: doc(
    p(
      text("web", [{ type: "link", attrs: { href: "https://example.com/a?b=c" } }]),
      text(" "),
      text("plain", [{ type: "link", attrs: { href: "http://example.com" } }]),
      text(" "),
      text("mail", [{ type: "link", attrs: { href: "mailto:ada@example.com" } }]),
      text(" "),
      text("roadmap", [{ type: "link", attrs: { href: `coldline:${ROADMAP}` } }, { type: "bold" }]),
    ),
  ),
  "headings": doc(
    { type: "heading", attrs: { level: 1 }, content: [text("One")] },
    { type: "heading", attrs: { level: 2 }, content: [text("Two")] },
    { type: "heading", attrs: { level: 3 }, content: [text("Three")] },
  ),
  "bullet list": doc({ type: "bulletList", content: [item(p(text("a"))), item(p(text("b")), { type: "bulletList", content: [item(p(text("nested")))] })] }),
  "ordered list": doc({ type: "orderedList", content: [item(p(text("first"))), item(p(text("second")))] }),
  "ordered list from 3": doc({ type: "orderedList", attrs: { start: 3 }, content: [item(p(text("third")))] }),
  quote: doc({ type: "blockquote", content: [p(text("Quoted.")), { type: "bulletList", content: [item(p(text("in a quote")))] }] }),
  "code block": doc({ type: "codeBlock", content: [text("let x = 1;\nlet y = 2;")] }),
  "code block with language": doc({ type: "codeBlock", attrs: { language: "rust" }, content: [text("fn main() {}")] }),
  rule: doc(p(text("above")), { type: "horizontalRule" }, p(text("below"))),
  mentions: doc(
    p(
      { type: "mention", attrs: { kind: "user", id: ADA, label: "Ada Lovelace" } },
      text(" and "),
      { type: "mention", attrs: { kind: "group", id: DESIGNERS, label: "designers" } },
      text(", "),
      { type: "mention", attrs: { kind: "here", id: null, label: "here" } },
      text(" "),
      { type: "mention", attrs: { kind: "channel", id: null, label: "channel" } },
    ),
  ),
  image: doc(p(text("See "), { type: "image", attrs: { file: PHOTO, alt: "the whiteboard" } }), p({ type: "image", attrs: { file: PHOTO } })),
  table: doc({
    type: "table",
    content: [
      { type: "tableRow", content: [{ type: "tableHeader", content: [p(text("Name"))] }, { type: "tableHeader", content: [p(text("Due"))] }] },
      { type: "tableRow", content: [{ type: "tableCell", content: [p(text("Release"))] }, { type: "tableCell", content: [p(text("Monday"))] }] },
      { type: "tableRow", content: [{ type: "tableCell", attrs: { colspan: 2 }, content: [p()] }] },
    ],
  }),
  "wide characters": doc(p(text("abé😀 naïve 日本"))),
};
