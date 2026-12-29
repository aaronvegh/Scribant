/**
 * Suggestion mode (spec 8.4, decision 0108): changes become tracked changes for someone to
 * accept or reject, as marks on the text.
 *
 * - **Typing** adds words with an `insertion` mark, carrying the suggestion's id, who made it
 *   (`by`) and when (`at`, milliseconds since 1970). Words typed next to one's own suggestion
 *   join it.
 * - **Deleting** marks words with a `deletion` mark instead of removing them. Deleting words of
 *   one's own suggestion removes them, as they were never there. Typing over a selection does
 *   both: the old words marked deleted, the new ones inserted after them.
 * - **Anything else that changes the document** — a new paragraph, formatting, a table — is
 *   held back while suggesting: a mark on the text cannot say it. Comments still go on, and
 *   so do changes made elsewhere.
 *
 * Someone who may only comment always suggests: the server takes nothing else from them but
 * comments (decision 0108).
 */

import { Extension } from "@tiptap/core";
import type { Mark, MarkType, Node as PmNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { AddMarkStep, RemoveMarkStep, ReplaceStep } from "@tiptap/pm/transform";
import { ySyncPluginKey } from "@tiptap/y-tiptap";

/** Whether the editor is suggesting, by whom, and how new suggestions get their ids. */
export interface SuggestState {
  readonly on: boolean;
  readonly by: string;
  readonly newId: () => string;
}

export const suggestKey = new PluginKey<SuggestState>("scribant-suggest");

/** A transaction this plugin made itself, which it lets through. */
const OWN = "scribant-suggest-own";

const off: SuggestState = { on: false, by: "", newId: () => "" };

function types(doc: PmNode): { readonly insertion: MarkType; readonly deletion: MarkType } | null {
  const insertion = doc.type.schema.marks["insertion"];
  const deletion = doc.type.schema.marks["deletion"];
  return insertion === undefined || deletion === undefined ? null : { insertion, deletion };
}

/** The mark of kind `type` by `by` on the text touching `pos`, whose suggestion new words there join. */
function besideMark(doc: PmNode, pos: number, type: MarkType, by: string): Mark | null {
  const $pos = doc.resolve(pos);
  for (const node of [$pos.nodeBefore, $pos.nodeAfter]) {
    const mark = node?.marks.find((m) => m.type === type && m.attrs["by"] === by);
    if (mark !== undefined) return mark;
  }
  return null;
}

/** Marks `from`..`to` deleted, removing outright the words of `by`'s own insertions. Returns where the range now ends. */
function markDeleted(tr: Transaction, from: number, to: number, s: SuggestState): number {
  const t = types(tr.doc);
  if (t === null || from >= to) return to;
  const own: [number, number][] = [];
  const rest: [number, number][] = [];
  tr.doc.nodesBetween(from, to, (node: PmNode, pos: number) => {
    if (!node.isText) return true;
    const start = Math.max(pos, from);
    const end = Math.min(pos + node.nodeSize, to);
    if (start >= end) return false;
    const mine = node.marks.some((m) => m.type === t.insertion && m.attrs["by"] === s.by);
    const deleted = node.marks.some((m) => m.type === t.deletion);
    if (mine) own.push([start, end]);
    else if (!deleted) rest.push([start, end]);
    return false;
  });
  const beside = besideMark(tr.doc, from, t.deletion, s.by) ?? besideMark(tr.doc, to, t.deletion, s.by);
  const mark = beside ?? t.deletion.create({ id: s.newId(), by: s.by, at: Date.now() });
  const before = tr.steps.length;
  for (const [start, end] of rest) tr.addMark(start, end, mark);
  // Remove one's own suggested words, last first, so the earlier positions hold.
  for (const [start, end] of own.reverse()) tr.delete(start, end);
  return tr.mapping.slice(before).map(to);
}

/** Inserts `text` at `pos` in the transaction's document as a suggestion. */
function insertSuggested(tr: Transaction, pos: number, text: string, s: SuggestState): void {
  const t = types(tr.doc);
  if (t === null || text === "") return;
  const mark = besideMark(tr.doc, pos, t.insertion, s.by) ?? t.insertion.create({ id: s.newId(), by: s.by, at: Date.now() });
  // Keep the formatting where the words go, but not another suggestion's or a comment's marks.
  const marks = tr.doc
    .resolve(pos)
    .marks()
    .filter((m) => m.type !== t.insertion && m.type !== t.deletion && m.type.name !== "comment");
  tr.insert(pos, tr.doc.type.schema.text(text, [...marks, mark]));
}

/** Whether a step only adds or removes a comment mark, which is allowed while suggesting. */
function onlyComments(tr: Transaction): boolean {
  return tr.steps.every((step) => (step instanceof AddMarkStep || step instanceof RemoveMarkStep) && step.mark.type.name === "comment");
}

/** Whether a transaction only inserts plain text, as a keyboard, dictation or an input method does. */
function insertsText(tr: Transaction): boolean {
  return (
    tr.steps.length > 0 &&
    tr.steps.every((step) => {
      if (!(step instanceof ReplaceStep)) return false;
      const { from, to, slice } = step as unknown as { from: number; to: number; slice: { content: { childCount: number; firstChild: PmNode | null }; openStart: number; openEnd: number } };
      const text = slice.content.childCount === 1 && slice.content.firstChild?.isText === true;
      return from === to && text && slice.openStart === 0 && slice.openEnd === 0;
    })
  );
}

function state(editorState: EditorState): SuggestState {
  return suggestKey.getState(editorState) ?? off;
}

/** Deletes in suggestion mode: the selection, or one character beside the caret. */
function suggestDelete(view: { state: EditorState; dispatch: (tr: Transaction) => void }, forward: boolean): boolean {
  const s = state(view.state);
  if (!s.on) return false;
  const { from, to, empty } = view.state.selection;
  let start = from;
  let end = to;
  if (empty) {
    const $pos = view.state.doc.resolve(from);
    if (forward) {
      if ($pos.parentOffset >= $pos.parent.content.size) return true;
      end = from + 1;
    } else {
      if ($pos.parentOffset === 0) return true;
      start = from - 1;
    }
  }
  const tr = view.state.tr.setMeta(OWN, true);
  const mapped = markDeleted(tr, start, end, s);
  // The caret goes before the words marked, going back, or after them, going forward.
  const caret = forward ? mapped : tr.mapping.map(start, -1);
  tr.setSelection(TextSelection.create(tr.doc, Math.min(caret, tr.doc.content.size)));
  view.dispatch(tr.scrollIntoView());
  return true;
}

/** The suggestion mode extension. `get` is read for each transaction, so the mode follows the page. */
export const Suggesting = Extension.create<{ readonly get: () => SuggestState }>({
  name: "scribantSuggesting",
  // Before StarterKit's keys and plugins, so Backspace, Delete and Enter are its own while suggesting.
  priority: 1000,
  addOptions: () => ({ get: () => off }),
  addKeyboardShortcuts() {
    return {
      Backspace: ({ editor }) => suggestDelete(editor.view, false),
      Delete: ({ editor }) => suggestDelete(editor.view, true),
      "Mod-Backspace": ({ editor }) => suggestDelete(editor.view, false),
      // A new paragraph cannot be suggested: held back.
      Enter: ({ editor }) => state(editor.state).on,
      "Shift-Enter": ({ editor }) => state(editor.state).on,
    };
  },
  addProseMirrorPlugins() {
    const get = this.options.get;
    return [
      new Plugin<SuggestState>({
        key: suggestKey,
        state: {
          init: () => get(),
          apply: () => get(),
        },
        props: {
          handleTextInput(view, from, to, text) {
            const s = state(view.state);
            if (!s.on) return false;
            const tr = view.state.tr.setMeta(OWN, true);
            const at = from < to ? markDeleted(tr, from, to, s) : from;
            insertSuggested(tr, at, text, s);
            tr.setSelection(TextSelection.create(tr.doc, at + text.length));
            view.dispatch(tr.scrollIntoView());
            return true;
          },
          handlePaste(view, _event, slice) {
            const s = state(view.state);
            if (!s.on) return false;
            const text = slice.content.textBetween(0, slice.content.size, " ");
            const { from, to } = view.state.selection;
            const tr = view.state.tr.setMeta(OWN, true);
            const at = from < to ? markDeleted(tr, from, to, s) : from;
            insertSuggested(tr, at, text, s);
            view.dispatch(tr.scrollIntoView());
            return true;
          },
          handleDrop: (view) => state(view.state).on,
        },
        filterTransaction(tr) {
          const s = get();
          if (!s.on || !tr.docChanged) return true;
          // What this plugin made, what arrived from elsewhere, comments, and plain typing
          // (which `appendTransaction` marks) go through; nothing else does.
          if (tr.getMeta(OWN) === true || tr.getMeta(ySyncPluginKey) !== undefined) return true;
          return onlyComments(tr) || insertsText(tr);
        },
        appendTransaction(transactions, _old, newState) {
          const s = get();
          if (!s.on) return null;
          const t = types(newState.doc);
          if (t === null) return null;
          // Mark the words an input method or dictation typed, as typing does: each inserted
          // range, mapped through the steps and transactions after it.
          const ranges: [number, number][] = [];
          transactions.forEach((tr, n) => {
            if (!tr.docChanged || tr.getMeta(OWN) === true || tr.getMeta(ySyncPluginKey) !== undefined || !insertsText(tr)) return;
            tr.steps.forEach((step, i) => {
              const { from, slice } = step as unknown as { from: number; slice: { size: number } };
              let start = tr.mapping.slice(i + 1).map(from, -1);
              let end = tr.mapping.slice(i + 1).map(from + slice.size, 1);
              for (const later of transactions.slice(n + 1)) {
                start = later.mapping.map(start, -1);
                end = later.mapping.map(end, 1);
              }
              if (start < end) ranges.push([start, end]);
            });
          });
          if (ranges.length === 0) return null;
          const out = newState.tr.setMeta(OWN, true);
          for (const [start, end] of ranges) {
            const mark = besideMark(newState.doc, start, t.insertion, s.by) ?? t.insertion.create({ id: s.newId(), by: s.by, at: Date.now() });
            out.addMark(start, end, mark);
          }
          return out;
        },
      }),
    ];
  },
});

/** A suggestion as it stands in the text: what it adds and takes out, by its id. */
export interface SuggestionInText {
  readonly id: string;
  readonly by: string;
  /** When, in milliseconds since 1970; null if not known. */
  readonly at: number | null;
  readonly inserted: string | null;
  readonly deleted: string | null;
}

/**
 * The comments and suggestions in a document, in the order they first appear: each comment by
 * its id, and each suggestion with its words. A suggestion's words are joined across the
 * paragraphs they span.
 */
export function notesIn(doc: PmNode): { readonly order: readonly { readonly kind: "comment" | "suggestion"; readonly id: string }[]; readonly suggestions: ReadonlyMap<string, SuggestionInText> } {
  const order: { kind: "comment" | "suggestion"; id: string }[] = [];
  const seen = new Set<string>();
  const found = new Map<string, { by: string; at: number | null; inserted: string; deleted: string }>();
  doc.descendants((node) => {
    if (!node.isText) return true;
    for (const mark of node.marks) {
      const id = mark.attrs["id"];
      if (typeof id !== "string") continue;
      const name = mark.type.name;
      if (name !== "comment" && name !== "insertion" && name !== "deletion") continue;
      const kind = name === "comment" ? "comment" : "suggestion";
      if (!seen.has(`${kind}:${id}`)) {
        seen.add(`${kind}:${id}`);
        order.push({ kind, id });
      }
      if (kind === "suggestion") {
        const at = mark.attrs["at"];
        const by = mark.attrs["by"];
        const entry = found.get(id) ?? { by: typeof by === "string" ? by : "", at: typeof at === "number" ? at : null, inserted: "", deleted: "" };
        if (name === "insertion") entry.inserted += node.text ?? "";
        else entry.deleted += node.text ?? "";
        found.set(id, entry);
      }
    }
    return false;
  });
  const suggestions = new Map<string, SuggestionInText>();
  for (const [id, s] of found) {
    suggestions.set(id, { id, by: s.by, at: s.at, inserted: s.inserted === "" ? null : s.inserted, deleted: s.deleted === "" ? null : s.deleted });
  }
  return { order, suggestions };
}

/** Takes the comment mark `id` off every word it is on: a comment begun and then cancelled. */
export function removeComment(tr: Transaction, id: string): Transaction {
  const type = tr.doc.type.schema.marks["comment"];
  if (type === undefined) return tr;
  const ranges: [number, number, Mark][] = [];
  tr.doc.descendants((node, pos) => {
    if (!node.isText) return true;
    const mark = node.marks.find((m) => m.type === type && m.attrs["id"] === id);
    if (mark !== undefined) ranges.push([pos, pos + node.nodeSize, mark]);
    return false;
  });
  for (const [from, to, mark] of ranges) tr.removeMark(from, to, mark);
  return tr.setMeta(OWN, true);
}
