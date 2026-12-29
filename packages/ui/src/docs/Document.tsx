/**
 * A document open in Docs (Phase 2 step 14; spec 8.4): who else is in it, how the person is
 * changing it, its formatting bar, its page, and a panel beside the page for its comments and
 * suggestions or its versions.
 *
 * Made from the mockup's drafts (decision 0093). The page is `DocPage`, from `useDocEditor`.
 */

import type { Editor } from "@tiptap/core";
import { useEditorState } from "@tiptap/react";
import { Bold, Check, ChevronDown, ChevronLeft, ChevronRight, Copy as CopyIcon, Download, FolderInput, FolderOpen, History, ImageIcon, Italic, Link as LinkIcon, List, ListOrdered, MessageSquare, MessageSquarePlus, PanelLeft, Pencil, Redo2, Share2, Star, Strikethrough, Table, Trash2, Underline, Undo2, X } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button as AriaButton, ListBox, ListBoxItem, Toolbar, ToggleButton } from "react-aria-components";

import { Avatar } from "../avatar/Avatar.tsx";
import { Banner } from "../banner/Banner.tsx";
import { Button } from "../button/Button.tsx";
import { Tooltip } from "../tooltip/Tooltip.tsx";
import { useChat } from "../chat/environment.tsx";
import { FormatButton } from "../composer/Composer.tsx";
import { useStacked } from "../shell/Column.tsx";
import { useIdiom } from "../idiom/useIdiom.ts";
import { useStrings } from "../l10n/Strings.tsx";
import { useMailWords } from "../mail/words.ts";
import { Menu, MenuItem, MenuSeparator, MenuTrigger, Submenu } from "../menu/Menu.tsx";
import { Option } from "../option-list/OptionList.tsx";
import { SegmentedControl } from "../segmented/SegmentedControl.tsx";
import { Select } from "../select/Select.tsx";
import { LinkRow } from "../composer/Composer.tsx";
import type { MentionCandidate } from "../composer/MentionList.tsx";
import { CommentField, commentDraft, useCommentEditor, useCommentEmpty, type CommentDraft } from "./CommentBox.tsx";
import type { CommentThread, DocAccess, DocPanel, DocPresence, DocVersion, EditMode, Suggestion } from "./types.ts";
import { useSystemUndo, useUndoable } from "./undo.tsx";

import "./document.css";

export interface DocLayoutProps {
  /** Docs' navigator, beside the document while the sidebar is shown. */
  readonly nav?: ReactNode;
  readonly header: ReactNode;
  /** The formatting bar, or a bar saying what is being compared. */
  readonly toolbar: ReactNode;
  readonly page: ReactNode;
  /** The panel beside the page, if one is open. */
  readonly panel?: ReactNode;
}

/** Docs' navigator if shown, then the document: its header, its bar, its page and a panel. */
export function DocLayout({ nav, header, toolbar, page, panel }: DocLayoutProps): ReactNode {
  // In iOS's stack the places are the screen under the document, not a sidebar beside it
  // (decision 0127).
  const stacked = useStacked();
  return (
    <div className="cl-doc" data-stacked={stacked || undefined}>
      {nav !== undefined && nav !== null && !stacked && <div className="cl-doc-nav">{nav}</div>}
      <div className="cl-doc-main">
        {header}
        {toolbar}
        <div className="cl-doc-body">
          <div className="cl-doc-scroll">{page}</div>
          {panel !== undefined && panel !== null && <aside className="cl-doc-panel">{panel}</aside>}
        </div>
      </div>
    </div>
  );
}

export interface DocFileMenuHandlers {
  readonly onRename: () => void;
  readonly onMove: () => void;
  readonly onDuplicate: () => void;
  readonly onStar: () => void;
  readonly onDownload: (format: "pdf" | "docx" | "markdown") => void;
  readonly onShowInFolder: () => void;
  readonly onTrash: () => void;
}

/** What can be done to the document as a file: name, place, copy, star, export, trash. */
export function DocFileMenu({ folder, starred, on }: { readonly folder: string; readonly starred: boolean; readonly on: DocFileMenuHandlers }): ReactNode {
  const t = useStrings();
  return (
    <MenuTrigger>
      <Button variant="quiet" icon={ChevronDown} aria-label={t("doc-file-menu")} />
      <Menu aria-label={t("doc-file-menu")}>
        <MenuItem icon={Pencil} onAction={on.onRename}>
          {t("doc-rename")}
        </MenuItem>
        <MenuItem icon={FolderInput} onAction={on.onMove}>
          {t("doc-move")}
        </MenuItem>
        <MenuItem icon={CopyIcon} shortcut="Meta+D" onAction={on.onDuplicate}>
          {t("doc-duplicate")}
        </MenuItem>
        <MenuItem icon={Star} onAction={on.onStar}>
          {starred ? t("doc-unstar") : t("doc-star")}
        </MenuItem>
        <MenuSeparator />
        <Submenu label={t("doc-download")} icon={Download}>
          <MenuItem onAction={() => on.onDownload("pdf")}>{t("doc-download-pdf")}</MenuItem>
          <MenuItem onAction={() => on.onDownload("docx")}>{t("doc-download-docx")}</MenuItem>
          <MenuItem onAction={() => on.onDownload("markdown")}>{t("doc-download-markdown")}</MenuItem>
        </Submenu>
        <MenuItem icon={FolderOpen} onAction={on.onShowInFolder}>
          {t("doc-show-in", { folder })}
        </MenuItem>
        <MenuSeparator />
        <MenuItem icon={Trash2} variant="danger" onAction={on.onTrash}>
          {t("doc-trash")}
        </MenuItem>
      </Menu>
    </MenuTrigger>
  );
}

export interface DocHeaderProps {
  /** The folders the document is in, outermost first: "Platform", "Releases". */
  readonly path: readonly string[];
  /** One of those folders was chosen, to show it in the browser. */
  readonly onPath: (index: number) => void;
  readonly title: string;
  /** The file menu, after the title. */
  readonly menu: ReactNode;
  /** Whether Docs' navigator is shown beside the document. */
  readonly sidebar: boolean;
  readonly onSidebar: (shown: boolean) => void;
  /** The others with it open. */
  readonly presence: readonly DocPresence[];
  /** What the person may do: edit, or only suggest and comment, or only read. */
  readonly access: DocAccess;
  readonly mode: EditMode;
  readonly onMode: (mode: EditMode) => void;
  /** Open comments, for the button that shows them. */
  readonly comments: number;
  readonly panel: DocPanel | null;
  readonly onPanel: (panel: DocPanel | null) => void;
  readonly onShare: () => void;
  /** Closes the document, back to the folder it is in. */
  readonly onClose: () => void;
}

export function DocHeader({ path, onPath, title, menu, sidebar, onSidebar, presence, access, mode, onMode, comments, panel, onPanel, onShare, onClose }: DocHeaderProps): ReactNode {
  const t = useStrings();
  const { person } = useChat();
  const toggle = (which: DocPanel) => onPanel(panel === which ? null : which);
  // In iOS's stack the system's bar names the document and goes back, and the places are the
  // screen under it, so there is no sidebar to show (decision 0127).
  const stacked = useStacked();
  // There the header holds only who else is here, so with no one else it takes no room
  // (decision 0149).
  if (stacked && presence.length === 0) return null;
  return (
    <header className="cl-doc-header" data-stacked={stacked || undefined}>
      <div className="cl-doc-header-start">
        {!stacked && (
          <>
            <Tooltip content={t("doc-close")}>
              <Button variant="quiet" icon={ChevronLeft} aria-label={t("doc-close")} onPress={onClose} />
            </Tooltip>
            <ToggleButton className="cl-doc-panel-toggle" isSelected={sidebar} onChange={onSidebar} aria-label={t("doc-sidebar")}>
              <PanelLeft className="cl-doc-panel-toggle-icon" aria-hidden="true" focusable="false" />
            </ToggleButton>
          </>
        )}
        <div className="cl-doc-heading" hidden={stacked}>
          <nav className="cl-doc-path" aria-label={t("doc-path")}>
            {path.map((folder, i) => (
              <span key={folder} className="cl-doc-path-step">
                {i > 0 && <ChevronRight className="cl-doc-path-sep" aria-hidden="true" focusable="false" />}
                <AriaButton className="cl-doc-path-button" onPress={() => onPath(i)}>
                  {folder}
                </AriaButton>
              </span>
            ))}
          </nav>
          <div className="cl-doc-title-row">
            <h2 className="cl-doc-title">{title}</h2>
            {menu}
          </div>
        </div>
      </div>
      <div className="cl-doc-header-end">
        <ul className="cl-doc-presence" aria-label={t("doc-presence", { count: presence.length })}>
          {presence.map((p) => (
            <li key={p.person} className="cl-doc-presence-person">
              <Avatar name={person(p.person).name} color={person(p.person).color} size="small" />
            </li>
          ))}
        </ul>
        {/* In iOS's stack the mode is the bar's: Suggest Changes in its menu, and what is on under
            the title (decision 0149). */}
        {stacked ? null : access === "edit" ? (
          <SegmentedControl
            aria-label={t("doc-mode")}
            options={[
              { id: "editing", label: t("doc-mode-editing") },
              { id: "suggesting", label: t("doc-mode-suggesting") },
            ]}
            value={mode}
            onChange={(id) => onMode(id === "suggesting" ? "suggesting" : "editing")}
          />
        ) : (
          <span className="cl-doc-access">{access === "comment" ? t("doc-access-comment") : t("doc-access-view")}</span>
        )}
        {/* In iOS's stack these are items of the system's bar (decision 0130). */}
        {!stacked && (
          <>
            <ToggleButton className="cl-doc-panel-toggle" isSelected={panel === "comments"} onChange={() => toggle("comments")} aria-label={t("doc-comments-count", { count: comments })}>
              <MessageSquare className="cl-doc-panel-toggle-icon" aria-hidden="true" focusable="false" />
              {comments > 0 && <span aria-hidden="true">{comments}</span>}
            </ToggleButton>
            <ToggleButton className="cl-doc-panel-toggle" isSelected={panel === "versions"} onChange={() => toggle("versions")} aria-label={t("doc-versions")}>
              <History className="cl-doc-panel-toggle-icon" aria-hidden="true" focusable="false" />
            </ToggleButton>
            <Button variant="primary" icon={Share2} onPress={onShare}>
              {t("doc-share")}
            </Button>
          </>
        )}
      </div>
    </header>
  );
}

type Block = "paragraph" | "h1" | "h2" | "h3";

export interface DocToolbarProps {
  readonly editor: Editor;
  /** Comments on the selection; none for someone who may not comment. */
  readonly onComment?: () => void;
  /** Inserts an image from a file; none where none can be added. */
  readonly onImage?: () => void;
  /** Whether changes are suggested: formatting cannot be, so it is held back. */
  readonly suggesting: boolean;
}

/** The formatting bar: the paragraph's style, marks, lists, inserting, and commenting. */
export function DocToolbar({ editor, onComment, onImage, suggesting }: DocToolbarProps): ReactNode {
  const t = useStrings();
  const stacked = useStacked();
  const touch = useIdiom() === "touch";
  const [linking, setLinking] = useState(false);
  const [styling, setStyling] = useState(false);
  useSystemUndo(editor);
  const undoable = useUndoable(editor);
  const state = useEditorState({
    editor,
    selector: ({ editor: e }) => ({
      block: (e.isActive("heading", { level: 1 }) ? "h1" : e.isActive("heading", { level: 2 }) ? "h2" : e.isActive("heading", { level: 3 }) ? "h3" : "paragraph") satisfies Block as Block,
      bold: e.isActive("bold"),
      italic: e.isActive("italic"),
      underline: e.isActive("underline"),
      strike: e.isActive("strike"),
      link: e.isActive("link"),
      bullet: e.isActive("bulletList"),
      ordered: e.isActive("orderedList"),
      table: e.isActive("table"),
    }),
  });
  const chain = () => editor.chain().focus();
  // While suggesting, or for someone who may not edit, only words change, as suggestions.
  const formatting = editor.isEditable && !suggesting;
  const setBlock = (block: Block) => {
    if (block === "paragraph") chain().setParagraph().run();
    else chain().setHeading({ level: block === "h1" ? 1 : block === "h2" ? 2 : 3 }).run();
  };
  return (
    <>
    <Toolbar className="cl-doc-toolbar" aria-label={t("composer-formatting")} data-held={!formatting || undefined} data-stacked={stacked || undefined}>
      {/* Under touch there is no Edit menu and no ⌘Z without a keyboard: Undo and Redo lead the
          bar, as in the keyboard's bar of Apple's Notes (decision 0149). */}
      {touch && editor.isEditable && (
        <div className="cl-doc-toolbar-group">
          <FormatButton icon={Undo2} label={t("doc-undo")} shortcut="Meta+Z" isSelected={false} isDisabled={!undoable.canUndo} onPress={() => chain().undo().run()} />
          <FormatButton icon={Redo2} label={t("doc-redo")} shortcut="Shift+Meta+Z" isSelected={false} isDisabled={!undoable.canRedo} onPress={() => chain().redo().run()} />
        </div>
      )}
      {formatting && (
      <>
      <div className="cl-doc-style">
        {touch ? (
          <TouchStyleButton name={blockName(t, state.block)} open={styling} onPress={() => setStyling(!styling)} />
        ) : (
        <Select
          label={t("doc-style")}
          hideLabel
          selectedKey={state.block}
          onSelectionChange={(key) => {
            const block = BLOCKS.find((b) => b === key);
            if (block !== undefined) setBlock(block);
          }}
        >
          <Option id="paragraph">{t("doc-style-body")}</Option>
          <Option id="h1">{t("doc-style-title")}</Option>
          <Option id="h2">{t("doc-style-heading")}</Option>
          <Option id="h3">{t("doc-style-subheading")}</Option>
        </Select>
        )}
      </div>
      <div className="cl-doc-toolbar-group">
        <FormatButton icon={Bold} label={t("composer-bold")} shortcut="Meta+B" isSelected={state.bold} onPress={() => chain().toggleBold().run()} />
        <FormatButton icon={Italic} label={t("composer-italic")} shortcut="Meta+I" isSelected={state.italic} onPress={() => chain().toggleItalic().run()} />
        <FormatButton icon={Underline} label={t("composer-underline")} shortcut="Meta+U" isSelected={state.underline} onPress={() => chain().toggleUnderline().run()} />
        <FormatButton icon={Strikethrough} label={t("composer-strike")} shortcut="Shift+Meta+S" isSelected={state.strike} onPress={() => chain().toggleStrike().run()} />
        <FormatButton icon={LinkIcon} label={t("composer-link")} shortcut="Shift+Meta+U" isSelected={state.link} onPress={() => setLinking(true)} />
      </div>
      <div className="cl-doc-toolbar-group">
        <FormatButton icon={List} label={t("composer-bullet-list")} shortcut="Shift+Meta+8" isSelected={state.bullet} onPress={() => chain().toggleBulletList().run()} />
        <FormatButton icon={ListOrdered} label={t("composer-numbered-list")} shortcut="Shift+Meta+7" isSelected={state.ordered} onPress={() => chain().toggleOrderedList().run()} />
        <FormatButton icon={Table} label={t("composer-table")} isSelected={state.table} onPress={() => chain().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run()} />
        {onImage !== undefined && <FormatButton icon={ImageIcon} label={t("doc-image")} isSelected={false} onPress={onImage} />}
      </div>
      </>
      )}
      {/* In iOS's stack the bar says "Suggesting" under the title (decision 0149). */}
      {!formatting && editor.isEditable && !stacked && <span className="cl-doc-toolbar-note">{t("doc-suggesting-note")}</span>}
      {onComment !== undefined && (
        <div className="cl-doc-toolbar-group">
          <FormatButton icon={MessageSquarePlus} label={t("doc-comment-add")} shortcut="Alt+Meta+M" isSelected={false} onPress={onComment} />
        </div>
      )}
    </Toolbar>
    {styling && formatting && (
      <StyleRow
        block={state.block}
        onChoose={(block) => {
          setBlock(block);
          setStyling(false);
        }}
      />
    )}
    {linking && <LinkRow editor={editor} onDone={() => setLinking(false)} />}
    </>
  );
}

const BLOCKS = ["paragraph", "h1", "h2", "h3"] as const satisfies readonly Block[];

function blockName(t: ReturnType<typeof useStrings>, block: Block): string {
  switch (block) {
    case "paragraph":
      return t("doc-style-body");
    case "h1":
      return t("doc-style-title");
    case "h2":
      return t("doc-style-heading");
    case "h3":
      return t("doc-style-subheading");
  }
}

/**
 * Under touch, the paragraph's style, which opens the styles in a row under the bar. A pop-up
 * took the editor's focus, so choosing a style dropped the selection and the keyboard (Aaron,
 * 2026-12-02); this button, and the row, never take it (decision 0149).
 */
function TouchStyleButton({ name, open, onPress }: { readonly name: string; readonly open: boolean; readonly onPress: () => void }): ReactNode {
  const t = useStrings();
  return (
    <AriaButton className="cl-doc-style-button" aria-label={t("doc-style-now", { style: name })} aria-expanded={open} preventFocusOnPress onPress={onPress}>
      <span className="cl-doc-style-name">{name}</span>
      <ChevronDown className="cl-doc-style-chevron" aria-hidden />
    </AriaButton>
  );
}

/** The paragraph styles in a row, under touch, each chosen without leaving the text. */
function StyleRow({ block, onChoose }: { readonly block: Block; readonly onChoose: (block: Block) => void }): ReactNode {
  const t = useStrings();
  return (
    <Toolbar className="cl-doc-style-row" aria-label={t("doc-style")}>
      {BLOCKS.map((each) => (
        <ToggleButton
          key={each}
          className="cl-doc-style-choice"
          data-block={each}
          isSelected={each === block}
          preventFocusOnPress
          onChange={() => onChoose(each)}
        >
          {blockName(t, each)}
        </ToggleButton>
      ))}
    </Toolbar>
  );
}

/** While a version is compared with now: what is shown, and the way back or to restore it. */
export function CompareBar({ version, onRestore, onStop }: { readonly version: string; readonly onRestore: () => void; readonly onStop: () => void }): ReactNode {
  const t = useStrings();
  return (
    <div className="cl-doc-compare">
      <Banner
        tone="info"
        icon={History}
        title={t("doc-compare-title", { version })}
        actions={
          <>
            <Button onPress={onStop}>{t("doc-compare-stop")}</Button>
            <Button variant="primary" onPress={onRestore}>
              {t("doc-restore")}
            </Button>
          </>
        }
      >
        {t("doc-compare-key")}
      </Banner>
    </div>
  );
}

function PanelTop({ title, onClose }: { readonly title: string; readonly onClose: () => void }): ReactNode {
  const t = useStrings();
  return (
    <div className="cl-doc-panel-top">
      <h3 className="cl-doc-panel-title">{title}</h3>
      <Button variant="quiet" icon={X} aria-label={t("doc-panel-close")} onPress={onClose} />
    </div>
  );
}

function Who({ id, at }: { readonly id: string; readonly at: string }): ReactNode {
  const { person, now } = useChat();
  const words = useMailWords(now());
  const who = person(id);
  return (
    <div className="cl-doc-who">
      <Avatar name={who.name} color={who.color} size="small" decorative />
      <span className="cl-doc-who-name">{who.name}</span>
      <span className="cl-doc-who-time">{words.short(new Date(at))}</span>
    </div>
  );
}

export interface CommentsPanelProps {
  /** The comments and suggestions, in the order they come in the document. */
  readonly items: readonly ({ readonly kind: "comment"; readonly thread: CommentThread } | { readonly kind: "suggestion"; readonly suggestion: Suggestion })[];
  /** The comment chosen: shown on the page, with a box to reply. */
  readonly active: string | null;
  /** A comment being written on words just marked, not yet posted. */
  readonly draft?: { readonly id: string; readonly quote: string } | null;
  /** Whether the person may comment, and so reply and resolve. */
  readonly canComment: boolean;
  /** Whether they may accept and reject suggestions: those who may edit. */
  readonly canResolve: boolean;
  /** Whether they may delete anyone's comment: those who may manage the document. */
  readonly canManage?: boolean;
  /** Whether resolved threads show. */
  readonly showResolved: boolean;
  readonly onShowResolved: (shown: boolean) => void;
  readonly onChoose: (id: string) => void;
  /** Posts the new comment: its words, and the people it mentions, by id. */
  readonly onPost?: (draft: string, body: string, mentions: readonly string[]) => void;
  readonly onCancelDraft?: () => void;
  readonly onReply: (thread: string, body: string, mentions: readonly string[]) => void;
  /** The people whose names start with `query`, to mention in a comment. */
  readonly mentions?: (query: string) => readonly MentionCandidate[];
  readonly onResolve: (thread: string, resolved: boolean) => void;
  readonly onDelete?: (thread: string, comment: string) => void;
  readonly onAccept: (suggestion: string) => void;
  readonly onReject: (suggestion: string) => void;
  readonly onClose: () => void;
}

/** Comments and suggestions beside the page. */
export function CommentsPanel({
  items,
  active,
  draft = null,
  canComment,
  canResolve,
  canManage = false,
  showResolved,
  onShowResolved,
  onChoose,
  onPost,
  onCancelDraft,
  onReply,
  mentions,
  onResolve,
  onDelete,
  onAccept,
  onReject,
  onClose,
}: CommentsPanelProps): ReactNode {
  const t = useStrings();
  const { person, me } = useChat();
  const resolved = items.filter((i) => i.kind === "comment" && i.thread.resolved === true).length;
  const shown = items.filter((i) => showResolved || i.kind !== "comment" || i.thread.resolved !== true);
  return (
    <section className="cl-doc-panel-pane" aria-label={t("doc-comments")}>
      <PanelTop title={t("doc-comments")} onClose={onClose} />
      {resolved > 0 && (
        <div className="cl-doc-panel-option">
          <Button variant="quiet" onPress={() => onShowResolved(!showResolved)}>
            {showResolved ? t("doc-comments-hide-resolved") : t("doc-comments-show-resolved", { count: resolved })}
          </Button>
        </div>
      )}
      {shown.length === 0 && draft === null && <p className="cl-doc-panel-empty">{t("doc-comments-none")}</p>}
      <ul className="cl-doc-cards">
        {draft !== null && onPost !== undefined && (
          <li>
            <article className="cl-doc-card" data-active aria-label={t("doc-comment-on", { quote: draft.quote })}>
              <p className="cl-doc-card-quote">“{draft.quote}”</p>
              <DraftBox mentions={mentions} onPost={(body) => onPost(draft.id, body.text, body.mentions)} onCancel={() => onCancelDraft?.()} />
            </article>
          </li>
        )}
        {shown.map((item) =>
          item.kind === "comment" ? (
            <li key={item.thread.id}>
              <article className="cl-doc-card" data-active={item.thread.id === active || undefined} data-resolved={item.thread.resolved === true || undefined} aria-label={t("doc-comment-on", { quote: item.thread.quote })}>
                <button type="button" className="cl-doc-card-quote" onClick={() => onChoose(item.thread.id)} data-orphaned={item.thread.orphaned === true || undefined}>
                  “{item.thread.quote}”
                </button>
                {item.thread.messages.map((m) => (
                  <div key={m.id} className="cl-doc-message">
                    <Who id={m.by} at={m.at} />
                    <p className="cl-doc-message-body">{m.body}</p>
                    {onDelete !== undefined && (m.by === me || canManage) && item.thread.id === active && (
                      <Button variant="quiet" icon={Trash2} aria-label={t("doc-comment-delete", { name: person(m.by).name })} onPress={() => onDelete(item.thread.id, m.id)} />
                    )}
                  </div>
                ))}
                {item.thread.resolved === true ? (
                  canComment && (
                    <div className="cl-doc-card-actions">
                      <Button variant="quiet" onPress={() => onResolve(item.thread.id, false)}>
                        {t("doc-comment-reopen")}
                      </Button>
                    </div>
                  )
                ) : (
                  canComment &&
                  item.thread.id === active && <ReplyBox mentions={mentions} onReply={(body) => onReply(item.thread.id, body.text, body.mentions)} onResolve={() => onResolve(item.thread.id, true)} />
                )}
              </article>
            </li>
          ) : (
            <li key={item.suggestion.id}>
              <article className="cl-doc-card" data-kind="suggestion" aria-label={t("doc-suggestion-by", { name: person(item.suggestion.by).name })}>
                <Who id={item.suggestion.by} at={item.suggestion.at} />
                <p className="cl-doc-suggestion">
                  <SuggestionWords suggestion={item.suggestion} />
                </p>
                {canResolve && (
                  <div className="cl-doc-card-actions">
                    <Button icon={Check} onPress={() => onAccept(item.suggestion.id)}>
                      {t("doc-suggestion-accept")}
                    </Button>
                    <Button variant="quiet" icon={X} onPress={() => onReject(item.suggestion.id)}>
                      {t("doc-suggestion-reject")}
                    </Button>
                  </div>
                )}
              </article>
            </li>
          ),
        )}
      </ul>
    </section>
  );
}

type Mentions = ((query: string) => readonly MentionCandidate[]) | undefined;

/** Writing a new comment, posted with Return or the button. */
function DraftBox({ mentions, onPost, onCancel }: { readonly mentions: Mentions; readonly onPost: (body: CommentDraft) => void; readonly onCancel: () => void }): ReactNode {
  const t = useStrings();
  const editor = useCommentEditor({ label: t("doc-comment-new"), autoFocus: true, mentions, onSubmit: onPost, onEscape: onCancel });
  const empty = useCommentEmpty(editor);
  return (
    <div className="cl-doc-card-reply">
      <CommentField editor={editor} />
      <div className="cl-doc-card-actions">
        <Button variant="quiet" onPress={onCancel}>
          {t("doc-comment-cancel")}
        </Button>
        <Button
          variant="primary"
          isDisabled={empty}
          onPress={() => {
            const draft = commentDraft(editor);
            if (draft !== null) onPost(draft);
          }}
        >
          {t("doc-comment-post")}
        </Button>
      </div>
    </div>
  );
}

/** Replying to the comment chosen, or resolving it. */
function ReplyBox({ mentions, onReply, onResolve }: { readonly mentions: Mentions; readonly onReply: (body: CommentDraft) => void; readonly onResolve: () => void }): ReactNode {
  const t = useStrings();
  const editor = useCommentEditor({ label: t("doc-comment-reply"), mentions, onSubmit: onReply });
  return (
    <div className="cl-doc-card-reply">
      <CommentField editor={editor} />
      <Button variant="quiet" icon={Check} onPress={onResolve}>
        {t("doc-comment-resolve")}
      </Button>
    </div>
  );
}

function SuggestionWords({ suggestion }: { readonly suggestion: Suggestion }): ReactNode {
  const t = useStrings();
  // Spaces at either end are part of the change, but not worth quoting.
  const inserted = suggestion.inserted?.trim() ?? null;
  const deleted = suggestion.deleted?.trim() ?? null;
  if (inserted !== null && deleted !== null) return t("doc-suggestion-replace", { deleted, inserted });
  if (inserted !== null) return t("doc-suggestion-add", { text: inserted });
  return t("doc-suggestion-delete", { text: deleted ?? "" });
}

export interface VersionsPanelProps {
  /** Newest first. The first is the document as it is now. Null while asked for, or offline. */
  readonly versions: readonly DocVersion[] | null;
  /** The version compared with now, if any. */
  readonly chosen: string | null;
  readonly onChoose: (id: string) => void;
  /** Names the version chosen, or the latest; none for someone who may not edit. */
  readonly onName?: () => void;
  readonly onClose: () => void;
}

/** The document's versions: named ones, and those kept as people edited. */
export function VersionsPanel({ versions, chosen, onChoose, onName, onClose }: VersionsPanelProps): ReactNode {
  const t = useStrings();
  const { person, now } = useChat();
  const words = useMailWords(now());
  if (versions === null) {
    return (
      <section className="cl-doc-panel-pane" aria-label={t("doc-versions")}>
        <PanelTop title={t("doc-versions")} onClose={onClose} />
        <p className="cl-doc-panel-empty">{t("doc-versions-unknown")}</p>
      </section>
    );
  }
  const [current] = versions;
  if (current === undefined) {
    return (
      <section className="cl-doc-panel-pane" aria-label={t("doc-versions")}>
        <PanelTop title={t("doc-versions")} onClose={onClose} />
        <p className="cl-doc-panel-empty">{t("doc-versions-none")}</p>
      </section>
    );
  }
  return (
    <section className="cl-doc-panel-pane" aria-label={t("doc-versions")}>
      <PanelTop title={t("doc-versions")} onClose={onClose} />
      {onName !== undefined && (
        <div className="cl-doc-versions-name">
          <Button onPress={onName}>{t("doc-version-name")}</Button>
        </div>
      )}
      <ListBox
        className="cl-doc-versions"
        aria-label={t("doc-versions")}
        selectionMode="single"
        selectedKeys={[chosen ?? current?.id ?? ""]}
        onSelectionChange={(keys) => {
          if (keys === "all") return;
          const [key] = keys;
          if (key !== undefined) onChoose(String(key));
        }}
      >
        {versions.map((v, i) => {
          const when = t("doc-version-when", { date: words.date(new Date(v.at)), time: words.time(new Date(v.at)) });
          const title = i === 0 ? t("doc-version-current") : (v.name ?? when);
          return (
            <ListBoxItem key={v.id} id={v.id} textValue={title} className="cl-doc-version" data-named={v.name !== null || undefined}>
              <span className="cl-doc-version-title">{title}</span>
              <span className="cl-doc-version-when">{i === 0 || v.name !== null ? when : null}</span>
              <span className="cl-doc-version-by">
                {v.by.map((id) => (
                  <span key={id} className="cl-doc-version-person">
                    <span className="cl-doc-version-dot" style={{ background: `var(--cl-glyph-${person(id).color})` }} aria-hidden="true" />
                    {person(id).name}
                  </span>
                ))}
              </span>
            </ListBoxItem>
          );
        })}
      </ListBox>
    </section>
  );
}
