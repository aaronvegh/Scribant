/**
 * The composer (spec 8.1, 9.2, decision 0049): the editor that messages and mail are written in,
 * without collaboration, so formatting behaves as it does in documents. It holds Scribant Rich
 * Text and nothing else (`schema.ts`), and sends the document as the validator will accept it.
 *
 * As in the Chat mockup it is a text box with a row beneath: the caller's actions (attach), the
 * "Aa" toggle that shows the formatting bar above the text, and Send. Selecting text also shows a
 * small floating bar. Markdown shortcuts work as people type them: `**bold**`, `# `, `- `, `1. `,
 * `> `, three backticks, `---`.
 *
 * - `sendKey="enter"` (Chat): Enter sends; Shift+Enter breaks the line; in a list or code block
 *   Enter goes on as it does there. ⌘Enter sends too.
 * - `sendKey="modEnter"` (Mail): ⌘Enter sends and Enter is a new paragraph.
 *
 * Typing "@" offers the people and groups the caller gives. The length is counted as the
 * validator counts it; past the cap, Send is off and the composer says how far over it is.
 */

import { Extension, type Editor, type JSONContent } from "@tiptap/core";
import { Placeholder } from "@tiptap/extensions";
import { EditorContent, useEditor, useEditorState } from "@tiptap/react";
import { PluginKey } from "@tiptap/pm/state";
import { BubbleMenu } from "@tiptap/react/menus";
import {
  ArrowUp,
  Bold,
  CaseSensitive,
  Code,
  CodeSquare,
  Heading,
  Italic,
  Link as LinkIcon,
  List,
  ListOrdered,
  Quote,
  Strikethrough,
  Table,
  Underline,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useImperativeHandle, useRef, useState, type ReactNode, type Ref } from "react";
import { Toolbar, ToggleButton } from "react-aria-components";

import { Button } from "../button/Button.tsx";
import { useIdiom } from "../idiom/useIdiom.ts";
import { useStrings } from "../l10n/Strings.tsx";
import { formatShortcut } from "../menu/shortcut.ts";
import { TextField } from "../text-field/TextField.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { richTextChars, sendable } from "./count.ts";
import { MentionList, useMentionPicker, type MentionCandidate } from "./MentionList.tsx";
import { linkAllowed, MAX_RICH_TEXT_CHARS, richTextExtensions } from "./schema.ts";

export type { MentionCandidate } from "./MentionList.tsx";

import "../controls.css";
import "./composer.css";

/** What a caller can do to the composer from outside: insert an uploaded image, focus it. */
export interface ComposerHandle {
  readonly insertImage: (file: string, alt: string) => void;
  readonly focus: () => void;
}

export interface ComposerProps {
  /** Shown while empty, and its name for assistive technology: "Message #platform-dev". */
  readonly placeholder: string;
  readonly sendKey: "enter" | "modEnter";
  /**
   * Called with the document when the person sends. Return `false` to keep it in the
   * composer, if it could not be sent; otherwise the composer empties.
   */
  readonly onSend: (doc: JSONContent) => boolean | void;
  /** Called as the document changes, to keep a draft. */
  readonly onChange?: (doc: JSONContent) => void;
  /** A draft to start from. */
  readonly initialContent?: JSONContent;
  /** The people and groups whose names start with, or contain, `query`. */
  readonly mentions?: (query: string) => readonly MentionCandidate[];
  /** Where an image's file is drawn from. */
  readonly imageUrl?: (file: string) => string;
  /** The cap, if lower than 40,000 characters. */
  readonly max?: number;
  /** Buttons at the start of the bottom row, such as Attach. */
  readonly actions?: ReactNode;
  /** Above the words, inside the box: the files attached, as chips (decision 0076). */
  readonly above?: ReactNode;
  /**
   * Called with files pasted into the words, in place of the editor's own pasting; without
   * it, files pasted are ignored.
   */
  readonly onPasteFiles?: (files: readonly File[]) => void;
  /** Whether files are dragged over it, to be attached when let go. */
  readonly dropping?: boolean;
  /** A control joined to the end of Send, such as Chat's menu for sending later. */
  readonly sendMenu?: ReactNode;
  /** Words in place of "Send", such as "Send now" for a scheduled message. */
  readonly sendLabel?: string;
  readonly isDisabled?: boolean;
  /**
   * Whether Send may be pressed, for a composer that is part of a form, such as mail with its
   * recipients and subject: then it may send with no words. By default, when there are words.
   */
  readonly canSend?: boolean;
  /**
   * `box` (the default) is a framed box with its own row of actions and Send, as in Chat.
   * `document` is the words alone, unframed, filling a window such as Mail's compose window,
   * whose toolbar holds Send and the formatting toggle: see `formatting`.
   */
  readonly variant?: "box" | "document";
  /** `note`: words only the team sees, in the note's fill: a ticket's internal note. */
  readonly tone?: "note";
  /** Whether the formatting bar shows, for a `document` composer whose toggle is elsewhere. */
  readonly formatting?: boolean;
  readonly ref?: Ref<ComposerHandle>;
}

export function Composer({
  placeholder,
  sendKey,
  onSend,
  onChange,
  initialContent,
  mentions,
  imageUrl,
  max = MAX_RICH_TEXT_CHARS,
  actions,
  sendMenu,
  sendLabel,
  isDisabled = false,
  canSend,
  variant = "box",
  tone,
  formatting: formattingShown,
  above,
  onPasteFiles,
  dropping = false,
  ref,
}: ComposerProps): ReactNode {
  const t = useStrings();
  const touch = useIdiom() === "touch";
  const [formattingChosen, setFormatting] = useState(false);
  const formatting = formattingShown ?? formattingChosen;
  const [linking, setLinking] = useState(false);
  const [length, setLength] = useState(0);
  const [empty, setEmpty] = useState(true);

  // The latest props, for the editor's handlers, which are made once.
  const latest = useRef({ onSend, onChange, mentions, sendKey, max, isDisabled, canSend, onPasteFiles, placeholder });
  latest.current = { onSend, onChange, mentions, sendKey, max, isDisabled, canSend, onPasteFiles, placeholder };

  const picker = useMentionPicker(mentions);

  const send = (editor: Editor): boolean => {
    const { max: cap, isDisabled: off, onSend: deliver, canSend: ready } = latest.current;
    const doc = sendable(editor.getJSON());
    if (off || (ready === undefined ? editor.isEmpty : !ready) || richTextChars(doc) > cap) {
      return true;
    }
    if (deliver(doc) !== false) {
      editor.commands.clearContent(true);
      // The next message is written straight away, as in Messages: the words keep the focus,
      // and on iOS the keyboard stays up (Aaron, 2026-11-26).
      editor.commands.focus();
    }
    return true;
  };

  const editor = useEditor({
    extensions: [
      ...richTextExtensions({
        ...(imageUrl === undefined ? {} : { imageUrl }),
        mentionSuggestion: picker.suggestion,
      }),
      // Read when drawn, so that a new placeholder shows without a new editor: a ticket's reply turning into a note.
      Placeholder.configure({ placeholder: () => latest.current.placeholder }),
      picker.extension,
      Extension.create({
        name: "scribantSend",
        // Before the lists' and code blocks' own Enter, so that this decides first.
        priority: 1000,
        addKeyboardShortcuts() {
          const inBlockThatTakesEnter = () =>
            this.editor.isActive("codeBlock") || this.editor.isActive("listItem") || this.editor.view.composing;
          return {
            // While the mention list is open, Enter chooses from it (the suggestion plugin).
            Enter: () => (latest.current.sendKey === "enter" && !picker.isOpen() && !inBlockThatTakesEnter() ? send(this.editor) : false),
            "Mod-Enter": () => send(this.editor),
            "Mod-Shift-u": () => {
              setLinking(true);
              return true;
            },
          };
        },
      }),
    ],
    content: initialContent ?? "",
    editable: !isDisabled,
    editorProps: {
      // Files pasted, such as a screenshot, are attached, never put in the words as data.
      handlePaste: (_view, event) => {
        const pasted = [...(event.clipboardData?.files ?? [])];
        if (pasted.length === 0) return false;
        latest.current.onPasteFiles?.(pasted);
        return true;
      },
      // Files dropped are the app's to attach (Tauri hands it a drop); the editor takes none.
      handleDrop: (_view, event) => (event.dataTransfer?.files.length ?? 0) > 0,
      attributes: {
        role: "textbox",
        "aria-multiline": "true",
        "aria-label": placeholder,
        class: "cl-composer-text",
      },
    },
    onUpdate: ({ editor: changed }) => {
      const doc = changed.getJSON();
      setLength(richTextChars(sendable(doc)));
      setEmpty(changed.isEmpty);
      latest.current.onChange?.(doc);
    },
  });

  useEffect(() => {
    editor.setEditable(!isDisabled);
  }, [editor, isDisabled]);

  // A new placeholder: named anew, and drawn again.
  useEffect(() => {
    if (editor.view.dom.getAttribute("aria-label") === placeholder) return;
    editor.view.dom.setAttribute("aria-label", placeholder);
    editor.view.dispatch(editor.state.tr);
  }, [editor, placeholder]);

  useEffect(() => {
    setLength(richTextChars(sendable(editor.getJSON())));
    setEmpty(editor.isEmpty);
  }, [editor]);

  // The formatting bubble is placed from the selection, and Tiptap moves it only when the window
  // resizes or scrolls. Layout also changes without either: a theme or density change on the
  // root, or the composer changing size. Each of those places it again.
  const [bubbleKey] = useState(() => new PluginKey("composerBubble"));
  useEffect(() => {
    const again = () => {
      if (!editor.isDestroyed) {
        editor.view.dispatch(editor.state.tr.setMeta(bubbleKey, "updatePosition"));
      }
    };
    const resized = new ResizeObserver(again);
    resized.observe(editor.view.dom);
    resized.observe(document.documentElement);
    const restyled = new MutationObserver(again);
    restyled.observe(document.documentElement, { attributes: true });
    return () => {
      resized.disconnect();
      restyled.disconnect();
    };
  }, [editor, bubbleKey]);

  useImperativeHandle(
    ref,
    () => ({
      insertImage: (file, alt) => {
        editor.chain().focus().insertContent({ type: "image", attrs: { file, alt } }).run();
      },
      focus: () => {
        editor.commands.focus();
      },
    }),
    [editor],
  );

  const over = length > max;
  const nearCap = length > max * 0.9;

  return (
    <div className="cl-composer" data-variant={variant} data-tone={tone} data-disabled={isDisabled || undefined} data-dropping={dropping || undefined}>
      {formatting && <FormattingBar editor={editor} onLink={() => setLinking(true)} />}
      {linking && <LinkRow editor={editor} onDone={() => setLinking(false)} />}
      {above}

      <EditorContent editor={editor} className="cl-composer-body" />

      <BubbleMenu editor={editor} pluginKey={bubbleKey} className="cl-composer-bubble" options={{ placement: "top" }}>
        <MarkButtons editor={editor} marks={["bold", "italic", "code"]} />
        <LinkButton editor={editor} onPress={() => setLinking(true)} />
      </BubbleMenu>

      {variant === "document" ? (
        nearCap && (
          <span className="cl-composer-count" data-over={over || undefined} aria-live="polite">
            {over ? t("composer-too-long", { over: length - max }) : t("composer-count", { count: length, max })}
          </span>
        )
      ) : (
      <div className="cl-composer-row">
        <div className="cl-composer-actions">
          {actions}
          <Tooltip content={t(formatting ? "composer-hide-formatting" : "composer-show-formatting")}>
            <ToggleButton className="cl-format-button" aria-label={t("composer-formatting")} isSelected={formatting} onChange={setFormatting}>
              <CaseSensitive aria-hidden="true" focusable="false" className="cl-format-icon" />
            </ToggleButton>
          </Tooltip>
        </div>
        {nearCap && (
          <span className="cl-composer-count" data-over={over || undefined} aria-live="polite">
            {over ? t("composer-too-long", { over: length - max }) : t("composer-count", { count: length, max })}
          </span>
        )}
        {/* Pressing Send leaves the focus in the words: a press that moved it would put iOS's
            keyboard away after every message. */}
        <div className="cl-composer-send" onMouseDown={(event) => event.preventDefault()}>
          {/* Under touch, iOS's round arrow, named as the button with words is (decision 0132). */}
          {touch ? (
            <Button variant="primary" icon={ArrowUp} aria-label={sendLabel ?? t("composer-send")} isDisabled={isDisabled || (canSend === undefined ? empty : !canSend) || over} onPress={() => send(editor)} />
          ) : (
            <Button variant="primary" isDisabled={isDisabled || (canSend === undefined ? empty : !canSend) || over} onPress={() => send(editor)}>
              {sendLabel ?? t("composer-send")}
            </Button>
          )}
          {sendMenu}
        </div>
      </div>
      )}

      <MentionList editor={editor} />
    </div>
  );
}

type MarkName = "bold" | "italic" | "underline" | "strike" | "code";

const MARKS: Readonly<Record<MarkName, { icon: LucideIcon; shortcut: string; toggle: (e: Editor) => boolean }>> = {
  bold: { icon: Bold, shortcut: "Meta+B", toggle: (e) => e.chain().focus().toggleBold().run() },
  italic: { icon: Italic, shortcut: "Meta+I", toggle: (e) => e.chain().focus().toggleItalic().run() },
  underline: { icon: Underline, shortcut: "Meta+U", toggle: (e) => e.chain().focus().toggleUnderline().run() },
  strike: { icon: Strikethrough, shortcut: "Shift+Meta+S", toggle: (e) => e.chain().focus().toggleStrike().run() },
  code: { icon: Code, shortcut: "Meta+E", toggle: (e) => e.chain().focus().toggleCode().run() },
};

function useMarkLabels(): Readonly<Record<MarkName, string>> {
  const t = useStrings();
  return {
    bold: t("composer-bold"),
    italic: t("composer-italic"),
    underline: t("composer-underline"),
    strike: t("composer-strike"),
    code: t("composer-code"),
  };
}

export interface FormatButtonProps {
  readonly icon: LucideIcon;
  readonly label: string;
  readonly shortcut?: string;
  readonly isSelected: boolean;
  readonly onPress: () => void;
  /** Dimmed and not pressable, as Undo with nothing to undo. */
  readonly isDisabled?: boolean;
}

export function FormatButton({ icon: Icon, label, shortcut, isSelected, onPress, isDisabled = false }: FormatButtonProps): ReactNode {
  const hint = shortcut === undefined ? label : `${label} ${formatShortcut(shortcut)}`;
  return (
    <Tooltip content={hint}>
      <ToggleButton className="cl-format-button" aria-label={label} isSelected={isSelected} isDisabled={isDisabled} onChange={onPress}>
        <Icon aria-hidden="true" focusable="false" className="cl-format-icon" />
      </ToggleButton>
    </Tooltip>
  );
}

function MarkButtons({ editor, marks }: { readonly editor: Editor; readonly marks: readonly MarkName[] }): ReactNode {
  const labels = useMarkLabels();
  const active = useEditorState({
    editor,
    selector: ({ editor: e }) => Object.fromEntries(marks.map((m) => [m, e.isActive(m)])) as Record<MarkName, boolean>,
  });
  return (
    <>
      {marks.map((mark) => (
        <FormatButton
          key={mark}
          icon={MARKS[mark].icon}
          label={labels[mark]}
          shortcut={MARKS[mark].shortcut}
          isSelected={active[mark]}
          onPress={() => MARKS[mark].toggle(editor)}
        />
      ))}
    </>
  );
}

/** The link button, pressed while the caret is in a link. */
function LinkButton({ editor, onPress }: { readonly editor: Editor; readonly onPress: () => void }): ReactNode {
  const t = useStrings();
  const isLink = useEditorState({ editor, selector: ({ editor: e }) => e.isActive("link") });
  return <FormatButton icon={LinkIcon} label={t("composer-link")} shortcut="Shift+Meta+U" isSelected={isLink} onPress={onPress} />;
}

/** The formatting bar, shown by the "Aa" toggle: marks, then blocks. */
function FormattingBar({ editor, onLink }: { readonly editor: Editor; readonly onLink: () => void }): ReactNode {
  const t = useStrings();
  const state = useEditorState({
    editor,
    selector: ({ editor: e }) => ({
      heading: e.isActive("heading"),
      bullet: e.isActive("bulletList"),
      ordered: e.isActive("orderedList"),
      quote: e.isActive("blockquote"),
      codeBlock: e.isActive("codeBlock"),
      table: e.isActive("table"),
    }),
  });
  const chain = () => editor.chain().focus();
  return (
    <Toolbar className="cl-composer-toolbar" aria-label={t("composer-formatting")}>
      <div className="cl-composer-group">
        <MarkButtons editor={editor} marks={["bold", "italic", "underline", "strike", "code"]} />
        <LinkButton editor={editor} onPress={onLink} />
      </div>
      <div className="cl-composer-group">
        <FormatButton
          icon={Heading}
          label={t("composer-heading")}
          shortcut="Alt+Meta+2"
          isSelected={state.heading}
          onPress={() => chain().toggleHeading({ level: 2 }).run()}
        />
        <FormatButton icon={List} label={t("composer-bullet-list")} shortcut="Shift+Meta+8" isSelected={state.bullet} onPress={() => chain().toggleBulletList().run()} />
        <FormatButton
          icon={ListOrdered}
          label={t("composer-numbered-list")}
          shortcut="Shift+Meta+7"
          isSelected={state.ordered}
          onPress={() => chain().toggleOrderedList().run()}
        />
        <FormatButton icon={Quote} label={t("composer-quote")} shortcut="Shift+Meta+B" isSelected={state.quote} onPress={() => chain().toggleBlockquote().run()} />
        <FormatButton
          icon={CodeSquare}
          label={t("composer-code-block")}
          shortcut="Alt+Meta+C"
          isSelected={state.codeBlock}
          onPress={() => chain().toggleCodeBlock().run()}
        />
        <FormatButton
          icon={Table}
          label={t("composer-table")}
          isSelected={state.table}
          onPress={() => (state.table ? chain().deleteTable().run() : chain().insertTable({ rows: 2, cols: 2, withHeaderRow: true }).run())}
        />
      </div>
    </Toolbar>
  );
}

/** Adding, changing or removing the link on the selection: the composer's, and a document's. */
export function LinkRow({ editor, onDone }: { readonly editor: Editor; readonly onDone: () => void }): ReactNode {
  const t = useStrings();
  const current = editor.getAttributes("link")["href"];
  const [href, setHref] = useState(typeof current === "string" ? current : "");
  const [refused, setRefused] = useState(false);
  const done = () => {
    onDone();
    editor.commands.focus();
  };
  const apply = () => {
    const address = href.trim();
    if (!linkAllowed(address)) {
      setRefused(true);
      return;
    }
    editor.chain().focus().extendMarkRange("link").setLink({ href: address }).run();
    onDone();
  };
  return (
    <form
      className="cl-composer-link"
      onSubmit={(event) => {
        event.preventDefault();
        apply();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          done();
        }
      }}
    >
      <TextField
        label={t("composer-link-address")}
        value={href}
        onChange={(value) => {
          setHref(value);
          setRefused(false);
        }}
        placeholder={t("composer-link-example")}
        autoFocus
        spellCheck="false"
        autoComplete="off"
        {...(refused ? { isInvalid: true, errorMessage: t("composer-link-not-allowed") } : {})}
      />
      <div className="cl-composer-link-actions">
        {typeof current === "string" && (
          <Button
            variant="quiet"
            onPress={() => {
              editor.chain().focus().extendMarkRange("link").unsetLink().run();
              onDone();
            }}
          >
            {t("composer-link-remove")}
          </Button>
        )}
        <Button variant="quiet" onPress={done}>
          {t("composer-link-cancel")}
        </Button>
        <Button variant="primary" type="submit">
          {t("composer-link-apply")}
        </Button>
      </div>
    </form>
  );
}
