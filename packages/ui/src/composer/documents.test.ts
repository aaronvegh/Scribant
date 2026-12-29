import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { test } from "node:test";

import { getSchema, type JSONContent } from "@tiptap/core";

import { hasWords, richTextChars, sendable } from "./count.ts";
import { DOCUMENTS } from "./fixtures.ts";
import { linkAllowed, richTextExtensions } from "./schema.ts";

const FILE = new URL("./editor-documents.json", import.meta.url);
const schema = getSchema(richTextExtensions());

/** Each document as the editor holds it, with its length: what the Rust test checks. */
function documents(): string {
  const entries = Object.entries(DOCUMENTS).map(([name, json]) => {
    const doc = schema.nodeFromJSON(json).toJSON() as Record<string, unknown>;
    return { name, doc, chars: richTextChars(doc) };
  });
  return `${JSON.stringify(entries, null, 2)}\n`;
}

test("editor-documents.json is what the editor's schema makes of the fixtures", () => {
  const made = documents();
  if (process.env["SCRIBANT_UPDATE_DOCUMENTS"] !== undefined) {
    writeFileSync(FILE, made);
  }
  assert.equal(readFileSync(FILE, "utf8"), made, "run: SCRIBANT_UPDATE_DOCUMENTS=1 pnpm --filter @scribant/ui test");
});

test("a node or attribute outside the format is not in the schema", () => {
  assert.deepEqual(Object.keys(schema.nodes).sort(), [
    "blockquote", "bulletList", "codeBlock", "doc", "hardBreak", "heading", "horizontalRule", "image", "listItem", "mention",
    "orderedList", "paragraph", "table", "tableCell", "tableHeader", "tableRow", "text",
  ]);
  assert.deepEqual(Object.keys(schema.marks).sort(), ["bold", "code", "italic", "link", "strike", "underline"]);
  assert.deepEqual(Object.keys(schema.marks["link"]?.spec.attrs ?? {}), ["href"]);
  assert.deepEqual(Object.keys(schema.nodes["orderedList"]?.spec.attrs ?? {}), ["start"]);
  assert.deepEqual(Object.keys(schema.nodes["tableCell"]?.spec.attrs ?? {}), ["colspan", "rowspan"]);
  assert.deepEqual(Object.keys(schema.nodes["mention"]?.spec.attrs ?? {}), ["kind", "id", "label"]);
  assert.deepEqual(Object.keys(schema.nodes["image"]?.spec.attrs ?? {}), ["file", "alt"]);
});

test("links go only where the validator lets them", () => {
  for (const good of ["https://example.com", "HTTP://EXAMPLE.COM", "mailto:ada@example.com", "coldline:019a0000-0000-7000-8000-000000000004"]) {
    assert.ok(linkAllowed(good), good);
  }
  for (const bad of ["javascript:alert(1)", "data:text/html,x", "https://", "ftp://x", "https://a b", "coldline:nope", "//example.com", `https://${"a".repeat(2000)}`]) {
    assert.ok(!linkAllowed(bad), bad);
  }
});

test("the length counts characters, line ends, and one for each mention, image and break", () => {
  const counted = (name: string) => richTextChars(DOCUMENTS[name] ?? { type: "doc" });
  assert.equal(counted("empty"), 1);
  assert.equal(counted("wide characters"), [..."abé😀 naïve 日本"].length + 1);
  assert.equal(counted("hard break"), "line one".length + 1 + "line two".length + 1);
});

test("a document is sent without the empty paragraphs the editor keeps at its end", () => {
  const empty = { type: "paragraph" };
  const table = DOCUMENTS["table"]?.content ?? [];
  assert.deepEqual(sendable({ type: "doc", content: [...table, empty, empty] }), { type: "doc", content: table });
  assert.deepEqual(sendable({ type: "doc", content: [empty, { type: "paragraph", content: [{ type: "text", text: "a" }] }, empty] }), {
    type: "doc",
    content: [empty, { type: "paragraph", content: [{ type: "text", text: "a" }] }],
  });
  assert.deepEqual(sendable({ type: "doc", content: [empty] }), { type: "doc", content: [empty] });
});

test("a document has words only once the person wrote something", () => {
  const paragraph = (...content: JSONContent[]): JSONContent => ({ type: "paragraph", content });
  const doc = (...content: JSONContent[]): JSONContent => ({ type: "doc", content });
  // The editor's empty document, and the empty lines a signature is written under.
  assert.equal(hasWords(null), false);
  assert.equal(hasWords(doc({ type: "paragraph" })), false);
  assert.equal(hasWords(doc({ type: "paragraph" }, { type: "paragraph" })), false);
  assert.equal(hasWords(doc(paragraph({ type: "text", text: "  " }, { type: "hardBreak" }))), false);
  assert.equal(hasWords(doc(paragraph({ type: "text", text: "Hi" }))), true);
  assert.equal(hasWords(doc(paragraph({ type: "mention", attrs: { id: "p", label: "Ada" } }))), true);
  assert.equal(hasWords(doc({ type: "image", attrs: { src: "blob:x" } })), true);
});
