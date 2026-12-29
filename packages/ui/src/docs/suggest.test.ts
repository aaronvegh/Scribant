import assert from "node:assert/strict";
import { test } from "node:test";

import { getSchema } from "@tiptap/core";
import { EditorState } from "@tiptap/pm/state";

import { documentExtensions } from "./schema.ts";
import { notesIn, removeComment } from "./suggest.ts";

const schema = getSchema(documentExtensions());

const text = (words: string, marks: object[] = []) => ({ type: "text", text: words, ...(marks.length === 0 ? {} : { marks }) });
const comment = (id: string) => ({ type: "comment", attrs: { id } });
const insertion = (id: string, by: string, at: number) => ({ type: "insertion", attrs: { id, by, at } });
const deletion = (id: string, by: string, at: number) => ({ type: "deletion", attrs: { id, by, at } });

const doc = schema.nodeFromJSON({
  type: "doc",
  content: [
    { type: "paragraph", content: [text("We ship "), text("on Friday", [comment("c1")]), text(" "), text("first", [deletion("s1", "maya", 1000)]), text("from Monday", [insertion("s1", "maya", 1000)])] },
    { type: "paragraph", content: [text("Then "), text("tests", [comment("c2"), insertion("s2", "priya", 2000)]), text(" and "), text("more", [insertion("s2", "priya", 2000)])] },
  ],
});

test("notes come in the order they first appear, each once", () => {
  const { order } = notesIn(doc);
  assert.deepEqual(order, [
    { kind: "comment", id: "c1" },
    { kind: "suggestion", id: "s1" },
    { kind: "comment", id: "c2" },
    { kind: "suggestion", id: "s2" },
  ]);
});

test("a suggestion's words are what it adds and takes out", () => {
  const { suggestions } = notesIn(doc);
  assert.deepEqual(suggestions.get("s1"), { id: "s1", by: "maya", at: 1000, inserted: "from Monday", deleted: "first" });
  assert.deepEqual(suggestions.get("s2"), { id: "s2", by: "priya", at: 2000, inserted: "testsmore", deleted: null });
});

test("a cancelled comment's mark comes off its words, and only its", () => {
  const state = EditorState.create({ schema, doc });
  const after = state.apply(removeComment(state.tr, "c2")).doc;
  assert.deepEqual(
    notesIn(after).order.filter((n) => n.kind === "comment"),
    [{ kind: "comment", id: "c1" }],
  );
  assert.equal(after.textContent, doc.textContent);
  // The suggestion on the same words stays.
  assert.equal(notesIn(after).suggestions.get("s2")?.inserted, "testsmore");
});
