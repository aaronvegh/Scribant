/**
 * A document's page: the editor over Scribant Rich Text, with comments and suggestions as marks,
 * and the carets and selections of others in it (spec 8.4, 5.8; decisions 0013, 0032, 0108).
 *
 * The content is the document's Yjs mirror, bound to the editor by Tiptap's collaboration
 * extension; the mirror exchanges updates with the client core, which owns the document. The
 * mirror must be made with `gc: false`, so that what it deletes stays for versions to show.
 *
 * Others' cursors arrive as Yjs relative positions, which follow the text as it changes; the
 * person's own selection is reported the same way, for the core to share.
 */

import { Extension, type Editor } from "@tiptap/core";
import Collaboration from "@tiptap/extension-collaboration";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { EditorContent, useEditor } from "@tiptap/react";
import { absolutePositionToRelativePosition, relativePositionToAbsolutePosition, ySyncPluginKey } from "@tiptap/y-tiptap";
import { useEffect, useRef, type ReactNode } from "react";
import * as Y from "yjs";

import { useChat } from "../chat/environment.tsx";
import { MentionList, useMentionPicker, type MentionCandidate } from "../composer/MentionList.tsx";
import { comparingExtensions, documentExtensions } from "./schema.ts";
import { Suggesting, type SuggestState } from "./suggest.ts";
import type { CursorAt, EditMode, RemoteCursor } from "./types.ts";

import "./doc-editor.css";

/** The Yjs field the document is kept in, as the core keeps it (`scribant_docs::FRAGMENT`). */
export const FIELD = "default";

interface Shown {
  readonly cursors: readonly (RemoteCursor & { readonly name: string; readonly color: string })[];
  readonly activeComment: string | null;
}

const key = new PluginKey<Shown>("scribant-doc-shown");

/** Where a cursor is in the editor now, or null if its text is gone. */
function resolve(state: EditorState, at: CursorAt): number | null {
  if (typeof at === "number") return at;
  const sync = ySyncPluginKey.getState(state);
  if (sync === undefined || at.length === 0) return null;
  try {
    const relative = Y.decodeRelativePosition(at);
    return relativePositionToAbsolutePosition(sync.doc, sync.type, relative, sync.binding.mapping);
  } catch {
    return null;
  }
}

/** Inline highlights for the comment chosen; a caret and a name flag for each other person. */
function decorations(state: EditorState, shown: Shown): DecorationSet {
  const found: Decoration[] = [];
  if (shown.activeComment !== null) {
    state.doc.descendants((node, pos) => {
      if (node.isText && node.marks.some((m) => m.type.name === "comment" && m.attrs["id"] === shown.activeComment)) {
        found.push(Decoration.inline(pos, pos + node.nodeSize, { class: "cl-doc-comment-active" }));
      }
    });
  }
  const end = state.doc.content.size;
  for (const cursor of shown.cursors) {
    const anchor = resolve(state, cursor.anchor);
    const head = resolve(state, cursor.head);
    if (anchor === null || head === null) continue;
    const style = `--cl-cursor: var(--cl-glyph-${cursor.color})`;
    const [from, to] = [Math.min(anchor, head, end), Math.min(Math.max(anchor, head), end)];
    if (from < to) found.push(Decoration.inline(from, to, { class: "cl-doc-selection", style }));
    found.push(
      Decoration.widget(
        Math.min(head, end),
        () => {
          const caret = document.createElement("span");
          caret.className = "cl-doc-cursor";
          caret.setAttribute("style", style);
          caret.setAttribute("aria-hidden", "true");
          const flag = document.createElement("span");
          flag.className = "cl-doc-cursor-name";
          flag.textContent = cursor.name;
          caret.append(flag);
          return caret;
        },
        { key: `cursor-${cursor.person}-${head}`, side: 1 },
      ),
    );
  }
  return DecorationSet.create(state.doc, found);
}

const empty: Shown = { cursors: [], activeComment: null };

const ShownExtension = Extension.create({
  name: "scribantDocShown",
  addProseMirrorPlugins: () => [
    new Plugin<Shown>({
      key,
      state: {
        init: () => empty,
        apply: (tr, value) => (tr.getMeta(key) as Shown | undefined) ?? value,
      },
      props: { decorations: (state) => decorations(state, key.getState(state) ?? empty) },
    }),
  ],
});

/** The person's selection as Yjs relative positions, encoded, for the core to share; null where there is none. */
export function relativeSelection(editor: Editor): { readonly anchor: Uint8Array; readonly head: Uint8Array } | null {
  const sync = ySyncPluginKey.getState(editor.state);
  if (sync === undefined) return null;
  const { anchor, head } = editor.state.selection;
  try {
    return {
      anchor: Y.encodeRelativePosition(absolutePositionToRelativePosition(anchor, sync.type, sync.binding.mapping)),
      head: Y.encodeRelativePosition(absolutePositionToRelativePosition(head, sync.type, sync.binding.mapping)),
    };
  } catch {
    return null;
  }
}

export interface DocEditorOptions {
  /** What the page is, for assistive technology: the document's title. */
  readonly label: string;
  /** The document's Yjs mirror, made with `gc: false`. */
  readonly ydoc: Y.Doc;
  /** False for someone who can only read it. */
  readonly editable: boolean;
  /** Whether changes are made straight in, or suggested. */
  readonly mode: EditMode;
  /** Who suggestions are by: the person, by id. */
  readonly author: string;
  /** A new id for a suggestion. */
  readonly newId: () => string;
  /** Where the others in the document are. */
  readonly cursors?: readonly RemoteCursor[];
  /** The comment chosen in the panel, highlighted on the page. */
  readonly activeComment?: string | null;
  /** A comment's text was clicked. */
  readonly onChooseComment?: (id: string) => void;
  /** The person's selection moved, or the page lost focus (null). */
  readonly onSelection?: (selection: { readonly anchor: Uint8Array; readonly head: Uint8Array } | null) => void;
  /** The address an image's file is shown from. */
  readonly imageUrl?: (file: string) => string;
  /** The people whose names start with `query`, to mention in the words (decision 0114). */
  readonly mentions?: (query: string) => readonly MentionCandidate[];
}

/** Decorations and the cursors' names, shared by both editors. */
function useShown(editor: Editor, cursors: readonly RemoteCursor[], activeComment: string | null): void {
  const { person } = useChat();
  const named = cursors.map((c) => ({ ...c, name: person(c.person).name, color: person(c.person).color }));
  const shownKey = JSON.stringify({ named: named.map((c) => [c.person, Array.from(typeof c.anchor === "number" ? [c.anchor] : c.anchor), Array.from(typeof c.head === "number" ? [c.head] : c.head)]), activeComment });
  useEffect(() => {
    if (editor.isDestroyed) return;
    editor.view.dispatch(editor.state.tr.setMeta(key, { cursors: named, activeComment } satisfies Shown));
    // `shownKey` holds everything shown, so the cursors are sent again only when they move.
  }, [editor, shownKey]);
}

/** The editor of a document, for its page and its formatting bar to share. */
export function useDocEditor({ label, ydoc, editable, mode, author, newId, cursors = [], activeComment = null, onChooseComment, onSelection, imageUrl, mentions }: DocEditorOptions): Editor {
  const picker = useMentionPicker(mentions);
  const choose = useRef(onChooseComment);
  choose.current = onChooseComment;
  const selection = useRef(onSelection);
  selection.current = onSelection;
  const suggest = useRef<SuggestState>({ on: mode === "suggesting" && editable, by: author, newId });
  suggest.current = { on: mode === "suggesting" && editable, by: author, newId };
  const editor = useEditor(
    {
      extensions: [
        ...documentExtensions({ collaborative: true, mentionSuggestion: picker.suggestion, ...(imageUrl === undefined ? {} : { imageUrl }) }),
        picker.extension,
        Collaboration.configure({ document: ydoc, field: FIELD }),
        Suggesting.configure({ get: () => suggest.current }),
        ShownExtension,
      ],
      editable,
      immediatelyRender: true,
      editorProps: {
        // A page only read still takes focus, to scroll and select it.
        attributes: { class: "cl-doc-text", "aria-label": label, role: "textbox", "aria-multiline": "true", "aria-readonly": String(!editable), tabindex: "0" },
        handleClick: (view, pos) => {
          const mark = view.state.doc.resolve(pos).marks().find((m) => m.type.name === "comment");
          const id = mark?.attrs["id"];
          if (typeof id === "string") choose.current?.(id);
          return false;
        },
      },
      onSelectionUpdate: ({ editor: e }) => {
        if (e.isFocused) selection.current?.(relativeSelection(e));
      },
      onBlur: () => selection.current?.(null),
    },
    // Another document makes another editor.
    [ydoc],
  );
  useEffect(() => {
    if (!editor.isDestroyed && editor.isEditable !== editable) editor.setEditable(editable);
  }, [editor, editable]);
  // The title can arrive after the page: its name follows it.
  useEffect(() => {
    if (!editor.isDestroyed) editor.view.dom.setAttribute("aria-label", label);
  }, [editor, label]);
  useShown(editor, cursors, activeComment);
  return editor;
}

export interface CompareOptions {
  readonly label: string;
  /** The document's mirror, which the comparison copies and never changes. */
  readonly ydoc: Y.Doc;
  /** The version compared with now: its Yjs snapshot. */
  readonly then: Uint8Array;
  readonly imageUrl?: (file: string) => string;
}

/**
 * A page that shows the document now against an earlier version: what was added since, and
 * what was taken out. It is drawn from a copy of the mirror, read only.
 */
export function useCompareEditor({ label, ydoc, then, imageUrl }: CompareOptions): Editor {
  const copy = useRef<Y.Doc | null>(null);
  if (copy.current === null) {
    copy.current = new Y.Doc({ gc: false });
    Y.applyUpdate(copy.current, Y.encodeStateAsUpdate(ydoc));
  }
  const editor = useEditor(
    {
      extensions: [...comparingExtensions({ collaborative: true, ...(imageUrl === undefined ? {} : { imageUrl }) }), Collaboration.configure({ document: copy.current, field: FIELD })],
      editable: false,
      immediatelyRender: true,
      editorProps: { attributes: { class: "cl-doc-text", "aria-label": label, role: "textbox", "aria-multiline": "true", "aria-readonly": "true", tabindex: "0" } },
    },
    [ydoc],
  );
  useEffect(() => {
    if (editor.isDestroyed) return;
    // The binding is made a moment after the editor, and draws the document as it is first:
    // the comparison is drawn once it is there.
    let drawn = false;
    const draw = (): void => {
      const sync = ySyncPluginKey.getState(editor.state);
      const doc = copy.current;
      if (drawn || doc === null || sync?.binding == null) return;
      drawn = true;
      try {
        sync.binding.renderSnapshot(Y.snapshot(doc), Y.decodeSnapshot(then));
      } catch {
        // A snapshot this document never had shows the document as it is.
      }
    };
    draw();
    editor.on("transaction", draw);
    return () => {
      editor.off("transaction", draw);
    };
  }, [editor, then]);
  useEffect(() => () => copy.current?.destroy(), []);
  return editor;
}

/** The page itself. */
export function DocPage({ editor }: { readonly editor: Editor }): ReactNode {
  return (
    <>
      <EditorContent editor={editor} className="cl-doc-page" />
      <MentionList editor={editor} />
    </>
  );
}

/** A new, empty mirror for a document, as the editor needs it. */
export function newMirror(): Y.Doc {
  return new Y.Doc({ gc: false });
}

/** A mirror holding `content`, for stories and tests: Scribant Rich Text as JSON. */
export { prosemirrorJSONToYDoc } from "@tiptap/y-tiptap";
