/**
 * A text or Markdown file edited in Docs' editor (decision 0115, spec 8.4): Markdown formatted,
 * plain text as a paragraph a line. Each pause in typing hands the content on to be saved as a
 * new version of the same file. Before the first change to Markdown that a document cannot
 * keep, the person is told what saving loses; when someone else saved a newer version, the
 * editor says so and offers to reload.
 */

import type { JSONContent } from "@tiptap/core";
import { EditorContent, useEditor } from "@tiptap/react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button as AriaButton } from "react-aria-components";

import { Banner } from "../banner/Banner.tsx";
import { Button } from "../button/Button.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { useStrings } from "../l10n/Strings.tsx";
import { useStacked } from "../shell/Column.tsx";
import { DocLayout, DocToolbar } from "./Document.tsx";
import { documentExtensions } from "./schema.ts";

import "./document.css";

/** A text file's content as Scribant Rich Text, as the editor takes and gives it. */
export type TextFileContent = JSONContent;

/** How a text file is written back. */
export type TextFileFormat = "markdown" | "plain";

/** Where saving the file is. */
export type TextFileState =
  | { readonly kind: "saved" }
  | { readonly kind: "saving" }
  /** Saved on this device, to be sent when it is online. */
  | { readonly kind: "waiting" }
  /** Not saved: someone else saved a newer version. */
  | { readonly kind: "newer" }
  | { readonly kind: "failed"; readonly reason: string };

export interface TextFileEditorProps {
  /** The folders it is in, outermost first. */
  readonly path: readonly string[];
  readonly onPath: (index: number) => void;
  /** Closes the file, back to the folder it is in. */
  readonly onClose: () => void;
  readonly name: string;
  readonly format: TextFileFormat;
  /** Its content as Scribant Rich Text, as it was opened. A new value is not taken in: reload. */
  readonly content: JSONContent;
  /** Whether the person may change it. */
  readonly editable: boolean;
  /** It holds Markdown a document cannot keep, which saving loses: say so before editing. */
  readonly unkept: boolean;
  readonly state: TextFileState;
  /** The content after a pause in typing, and when the editor closes with changes not handed on. */
  readonly onSave: (content: JSONContent) => void;
  /** Opens the newest version, leaving this edit. */
  readonly onReload: () => void;
  /** Opens it in its app on this Mac: "TextEdit". */
  readonly app: string | null;
  readonly onOpenInApp: () => void;
  readonly imageUrl?: (file: string) => string;
  /** How long a pause in typing is before saving, in milliseconds. */
  readonly pause?: number;
}

/** The editor, its header and its formatting bar, laid out as a document is. */
export function TextFileEditor({
  path,
  onPath,
  onClose,
  name,
  format,
  content,
  editable,
  unkept,
  state,
  onSave,
  onReload,
  app,
  onOpenInApp,
  imageUrl,
  pause = 1000,
}: TextFileEditorProps): ReactNode {
  const t = useStrings();
  // In iOS's stack the system's bar names the file and goes back (decision 0127).
  const stacked = useStacked();
  // Markdown that would be lost is edited only once the person has said to go on.
  const [accepted, setAccepted] = useState(!unkept);
  const blocked = state.kind === "newer";
  const mayEdit = editable && accepted && !blocked;
  const save = useRef(onSave);
  save.current = onSave;
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const unsaved = useRef<JSONContent | null>(null);
  const flush = (): void => {
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = null;
    const next = unsaved.current;
    unsaved.current = null;
    if (next !== null) save.current(next);
  };
  const editor = useEditor(
    {
      extensions: documentExtensions({ ...(imageUrl === undefined ? {} : { imageUrl }) }),
      content,
      editable: mayEdit,
      immediatelyRender: true,
      editorProps: {
        attributes: { class: "cl-doc-text", "aria-label": name, role: "textbox", "aria-multiline": "true", "aria-readonly": String(!mayEdit), tabindex: "0" },
      },
      onUpdate: ({ editor: e }) => {
        unsaved.current = e.getJSON();
        if (timer.current !== null) clearTimeout(timer.current);
        timer.current = setTimeout(flush, pause);
      },
      onBlur: flush,
    },
    [],
  );
  // Choosing Edit Anyway puts the cursor in the page, once it may be edited. The formatting bar
  // reads the editor's own flag, so it is drawn again once the flag has changed.
  const focusNext = useRef(false);
  const [editableNow, setEditableNow] = useState(mayEdit);
  useEffect(() => {
    if (editor.isDestroyed) return;
    if (editor.isEditable !== mayEdit) editor.setEditable(mayEdit);
    setEditableNow(mayEdit);
    if (mayEdit && focusNext.current) {
      focusNext.current = false;
      editor.view.focus();
    }
  }, [editor, mayEdit]);
  // What was typed before closing is saved.
  useEffect(() => flush, []);

  const status =
    state.kind === "saving"
      ? t("text-file-saving")
      : state.kind === "waiting"
        ? t("text-file-waiting")
        : state.kind === "saved"
          ? t("text-file-saved")
          : null;

  const header = (
    <header className="cl-doc-header">
      <div className="cl-doc-header-start">
        {!stacked && (
          <Tooltip content={t("text-file-close")}>
            <Button variant="quiet" icon={ChevronLeft} aria-label={t("text-file-close")} onPress={onClose} />
          </Tooltip>
        )}
        <div className="cl-doc-heading" hidden={stacked}>
          <nav className="cl-doc-path" aria-label={t("doc-path")}>
            {path.map((folder, i) => (
              <span key={`${String(i)}-${folder}`} className="cl-doc-path-step">
                {i > 0 && <ChevronRight className="cl-doc-path-sep" aria-hidden="true" focusable="false" />}
                <AriaButton className="cl-doc-path-button" onPress={() => onPath(i)}>
                  {folder}
                </AriaButton>
              </span>
            ))}
          </nav>
          <div className="cl-doc-title-row">
            <h2 className="cl-doc-title">{name}</h2>
            <span className="cl-text-file-kind">{format === "markdown" ? t("text-file-markdown") : t("text-file-plain")}</span>
          </div>
        </div>
      </div>
      <div className="cl-doc-header-end">
        {status !== null && (
          <span className="cl-text-file-status" role="status">
            {status}
          </span>
        )}
        <Button onPress={onOpenInApp}>{app === null ? t("files-open") : t("files-open-in", { app })}</Button>
      </div>
    </header>
  );

  const banner = blocked ? (
    <Banner
      tone="info"
      title={t("text-file-newer")}
      actions={
        <Button variant="primary" onPress={onReload}>
          {t("text-file-reload")}
        </Button>
      }
    >
      {t("text-file-newer-more")}
    </Banner>
  ) : state.kind === "failed" ? (
    <Banner tone="danger" title={t("text-file-failed")}>
      {state.reason}
    </Banner>
  ) : editable && !accepted ? (
    <Banner
      tone="info"
      title={t("text-file-unkept")}
      actions={
        <Button
          onPress={() => {
            focusNext.current = true;
            setAccepted(true);
          }}
        >
          {t("text-file-edit-anyway")}
        </Button>
      }
    >
      {t("text-file-unkept-more")}
    </Banner>
  ) : null;

  return (
    <DocLayout
      header={header}
      toolbar={
        <>
          {banner !== null && <div className="cl-text-file-banner">{banner}</div>}
          {format === "markdown" && mayEdit && editableNow && <DocToolbar editor={editor} suggesting={false} />}
        </>
      }
      page={<EditorContent editor={editor} className="cl-doc-page" data-format={format} />}
    />
  );
}

export interface TextFilePageOptions {
  readonly label: string;
  /** Its content as Scribant Rich Text, as it was opened. A new value is not taken in. */
  readonly content: JSONContent;
  readonly editable: boolean;
  readonly imageUrl?: (file: string) => string;
  /** The content after each change: the host decides when a pause is long enough to save. */
  readonly onChange: (content: JSONContent) => void;
}

/**
 * A text or Markdown file's page alone, for a host that draws what is round it: the native Mac
 * app's window (decision 0179). The editor is the one [`TextFileEditor`] uses.
 */
export function useTextFileEditor({ label, content, editable, imageUrl, onChange }: TextFilePageOptions): ReturnType<typeof useEditor> {
  const changed = useRef(onChange);
  changed.current = onChange;
  const editor = useEditor(
    {
      extensions: documentExtensions({ ...(imageUrl === undefined ? {} : { imageUrl }) }),
      content,
      editable,
      immediatelyRender: true,
      editorProps: {
        attributes: { class: "cl-doc-text", "aria-label": label, role: "textbox", "aria-multiline": "true", "aria-readonly": String(!editable), tabindex: "0" },
      },
      onUpdate: ({ editor: e }) => changed.current(e.getJSON()),
    },
    [],
  );
  useEffect(() => {
    if (editor.isDestroyed) return;
    if (editor.isEditable !== editable) editor.setEditable(editable);
    editor.view.dom.setAttribute("aria-readonly", String(!editable));
  }, [editor, editable]);
  return editor;
}

/** The page [`useTextFileEditor`] makes, drawn as a document's is. */
export function TextFilePage({ editor, format }: { readonly editor: ReturnType<typeof useEditor>; readonly format: TextFileFormat }): ReactNode {
  return <EditorContent editor={editor} className="cl-doc-page" data-format={format} />;
}
