/**
 * The box a comment is written in: one plain paragraph, where typing "@" offers the people to
 * mention (decision 0114). A comment is kept as text, a mention as "@" and the name; the people
 * mentioned go with it, to be told.
 */

import { Extension, type Editor } from "@tiptap/core";
import { Placeholder } from "@tiptap/extensions";
import { EditorContent, useEditor, useEditorState } from "@tiptap/react";
import StarterKit from "@tiptap/starter-kit";
import { useRef, type ReactNode } from "react";

import { MentionList, mentionedPeople, useMentionPicker, type MentionCandidate } from "../composer/MentionList.tsx";
import { scribantMention } from "../composer/schema.ts";

/** A comment as written: its text, and the people it mentions, by id. */
export interface CommentDraft {
  readonly text: string;
  readonly mentions: readonly string[];
}

export interface CommentEditorOptions {
  /** Its name and placeholder: "Add a comment". */
  readonly label: string;
  readonly autoFocus?: boolean;
  /** The people whose names start with `query`; without it, "@" offers no one. */
  readonly mentions?: ((query: string) => readonly MentionCandidate[]) | undefined;
  /** Return was pressed with words in the box. */
  readonly onSubmit: (draft: CommentDraft) => void;
  readonly onEscape?: () => void;
}

/** What `editor` holds, as a comment; null when it holds no words. */
export function commentDraft(editor: Editor): CommentDraft | null {
  const text = editor.getText({ blockSeparator: "\n" }).trim();
  return text === "" ? null : { text, mentions: mentionedPeople(editor.getJSON()) };
}

/** The editor of a comment box. */
export function useCommentEditor({ label, autoFocus = false, mentions, onSubmit, onEscape }: CommentEditorOptions): Editor {
  const latest = useRef({ onSubmit, onEscape });
  latest.current = { onSubmit, onEscape };
  const picker = useMentionPicker(mentions);
  return useEditor({
    extensions: [
      StarterKit.configure({
        blockquote: false,
        bold: false,
        bulletList: false,
        code: false,
        codeBlock: false,
        hardBreak: false,
        heading: false,
        horizontalRule: false,
        italic: false,
        listItem: false,
        listKeymap: false,
        link: false,
        orderedList: false,
        strike: false,
        underline: false,
        trailingNode: false,
        dropcursor: false,
        gapcursor: false,
      }),
      scribantMention(picker.suggestion),
      picker.extension,
      Placeholder.configure({ placeholder: label }),
      Extension.create({
        name: "scribantCommentKeys",
        priority: 1000,
        addKeyboardShortcuts() {
          return {
            // While the "@" list is open, Return chooses from it.
            Enter: () => {
              if (picker.isOpen() || this.editor.view.composing) return false;
              const draft = commentDraft(this.editor);
              if (draft !== null) {
                latest.current.onSubmit(draft);
                this.editor.commands.clearContent(true);
              }
              return true;
            },
            Escape: () => {
              if (picker.isOpen()) return false;
              latest.current.onEscape?.();
              return latest.current.onEscape !== undefined;
            },
          };
        },
      }),
    ],
    autofocus: autoFocus ? "end" : false,
    editorProps: {
      attributes: { class: "cl-doc-comment-text", role: "textbox", "aria-label": label, "aria-multiline": "false" },
    },
  });
}

/** Whether the box holds words, kept up to date for a Post button. */
export function useCommentEmpty(editor: Editor): boolean {
  return useEditorState({ editor, selector: ({ editor: e }) => e.getText().trim() === "" });
}

/** The box itself, drawn as a text field, with its "@" list. */
export function CommentField({ editor }: { readonly editor: Editor }): ReactNode {
  return (
    <div className="cl-field cl-doc-comment-field">
      <div className="cl-input-box">
        <EditorContent editor={editor} className="cl-input" />
      </div>
      <MentionList editor={editor} />
    </div>
  );
}
