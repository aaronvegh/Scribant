/**
 * A document's page in a native window (decision 0178). It mirrors the document the window
 * holds open in the core: the window hands it the document and each later update, and the page
 * hands back what the person types. What the window's bar does to the words comes as commands,
 * and the page tells the window what is in force at the selection and which comments and
 * suggestions the words carry, in their order.
 */

import {
  Avatar,
  ChatEnvironmentProvider,
  DocPage,
  notesIn,
  personColor,
  removeComment,
  TextFilePage,
  useCompareEditor,
  useDocEditor,
  useTextFileEditor,
  type ChatEnvironment,
  type RemoteCursor,
  type TextFileContent,
} from "@scribant/ui";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import * as Y from "yjs";

import { mentionCandidates, type Mentionable } from "../chat/logic.ts";
import { fromBase64 } from "../docs/docs.ts";
import { listen, tell, toBase64, type FromHost, type HostHead, type HostPerson, type PageState } from "./host.ts";

/** The editor `useDocEditor` makes. */
type Editor = ReturnType<typeof useDocEditor>;

/** Updates from the window, which the page does not send back. */
const HOST = Symbol("host");

/** What the window has said of the document, apart from its words. */
interface Told {
  readonly me: string;
  readonly editable: boolean;
  readonly suggesting: boolean;
  readonly renamable: boolean;
  readonly naming: boolean;
  readonly head: HostHead;
  readonly people: readonly HostPerson[];
  readonly cursors: readonly RemoteCursor[];
  readonly activeComment: string | null;
  /** The snapshot the document is shown against, while it is compared with a version. */
  readonly comparing: string | null;
}

/** A text or Markdown file the window opened in place of a document. */
interface FileTold {
  readonly content: TextFileContent;
  readonly plain: boolean;
  readonly editable: boolean;
  readonly head: HostHead;
  readonly people: readonly HostPerson[];
  /** Counts the times it was opened: opened again, as for a newer version, its words are made anew. */
  readonly opening: number;
}

/** Puts the window's colours and fonts on the page. */
function wear(look: Readonly<Record<string, string>>): void {
  for (const [name, value] of Object.entries(look)) {
    if (name.startsWith("--")) document.documentElement.style.setProperty(name, value);
  }
}

export function DocumentPage(): ReactNode {
  // The mirror keeps what is deleted, for versions to be shown against it.
  const [ydoc] = useState(() => new Y.Doc({ gc: false }));
  const [told, setTold] = useState<Told | null>(null);
  const [file, setFile] = useState<FileTold | null>(null);
  // Whether the words begin with the document's title as a heading.
  const [titled, setTitled] = useState(false);
  // What the window asks of the editor, once there is one.
  const act = useRef<((message: FromHost) => void) | null>(null);

  useEffect(() => {
    const onUpdate = (update: Uint8Array, origin: unknown): void => {
      if (origin !== HOST) tell({ kind: "update", update: toBase64(update) });
    };
    ydoc.on("update", onUpdate);
    const stop = listen((message) => {
      switch (message.kind) {
        case "open":
          wear(message.look);
          Y.applyUpdate(ydoc, fromBase64(message.state), HOST);
          setTold({ me: message.me, editable: message.editable, suggesting: message.suggesting, renamable: message.renamable, naming: message.naming, head: message.head, people: message.people, cursors: [], activeComment: null, comparing: null });
          break;
        case "openFile":
          wear(message.look);
          setFile((before) => ({
            content: message.content as TextFileContent,
            plain: message.plain,
            editable: message.editable,
            head: message.head,
            people: message.people,
            opening: (before?.opening ?? 0) + 1,
          }));
          break;
        case "update":
          Y.applyUpdate(ydoc, fromBase64(message.update), HOST);
          break;
        case "look":
          wear(message.look);
          break;
        case "access":
          setTold((now) => now && { ...now, editable: message.editable, suggesting: message.suggesting, renamable: message.renamable });
          setFile((now) => now && { ...now, editable: message.editable });
          break;
        case "head":
          setTold((now) => now && { ...now, head: message.head });
          setFile((now) => now && { ...now, head: message.head });
          break;
        case "people":
          setTold((now) => now && { ...now, people: message.people });
          break;
        case "cursors":
          setTold((now) => now && { ...now, cursors: message.cursors.map((c) => ({ person: c.person, anchor: fromBase64(c.anchor), head: fromBase64(c.head) })) });
          break;
        case "activeComment":
          setTold((now) => now && { ...now, activeComment: message.id });
          break;
        case "compare":
          setTold((now) => now && { ...now, comparing: message.snapshot });
          break;
        default:
          act.current?.(message);
      }
    });
    tell({ kind: "ready" });
    return () => {
      stop();
      ydoc.off("update", onUpdate);
    };
  }, [ydoc]);

  const people = told?.people ?? file?.people;
  const environment: ChatEnvironment = useMemo(() => {
    const known = new Map((people ?? []).map((p) => [p.id, p]));
    return {
      me: told?.me ?? "",
      // Each person in the colour the window gives them; someone it has not named, in the page's.
      person: (id) => ({ name: known.get(id)?.name ?? "", color: known.get(id)?.color ?? personColor(id) }),
      openLink: (href) => tell({ kind: "openLink", href }),
      now: () => new Date(),
    };
  }, [people, told?.me]);

  if (file !== null) {
    return (
      <ChatEnvironmentProvider value={environment}>
        <main className="cl-native-doc">
          <Head head={file.head} people={file.people} titled={titled || file.plain} />
          <FileWords key={file.opening} file={file} act={act} onTitled={setTitled} />
        </main>
      </ChatEnvironmentProvider>
    );
  }
  if (told === null) return null;
  return (
    <ChatEnvironmentProvider value={environment}>
      <main className="cl-native-doc">
        <Head
          head={told.head}
          people={told.people}
          titled={titled}
          renamable={told.renamable && told.comparing === null}
          naming={told.naming}
          onEnterWords={() => act.current?.({ kind: "command", name: "focus", at: "start" })}
        />
        {told.comparing === null ? (
          <Words ydoc={ydoc} told={told} act={act} onTitled={setTitled} />
        ) : (
          <Compared key={told.comparing} ydoc={ydoc} label={told.head.title} then={told.comparing} />
        )}
      </main>
    </ChatEnvironmentProvider>
  );
}

/**
 * The document's title and who it is by, above its words. Words that begin with the title as
 * a heading are their own title: it is not drawn twice.
 */
function Head({
  head,
  people,
  titled,
  renamable = false,
  naming = false,
  onEnterWords,
}: {
  readonly head: HostHead;
  readonly people: readonly HostPerson[];
  readonly titled: boolean;
  readonly renamable?: boolean;
  readonly naming?: boolean;
  readonly onEnterWords?: () => void;
}): ReactNode {
  const owner = head.owner === null ? undefined : people.find((p) => p.id === head.owner);
  return (
    <header>
      {!titled &&
        (renamable ? (
          <Title head={head} naming={naming} onEnterWords={onEnterWords} />
        ) : (
          <h1 className="cl-native-doc-title">{head.title}</h1>
        ))}
      <p className="cl-native-doc-byline">
        {owner !== undefined && <Avatar name={owner.name} color={owner.color} size="small" decorative />}
        {head.byline}
      </p>
    </header>
  );
}

/**
 * The title, typed over to rename the document. Return or Tab takes the name and goes on into
 * the words, Escape puts the name back, and leaving the title takes what was typed. A new
 * document's title is chosen when it opens, to be named first.
 */
function Title({ head, naming, onEnterWords }: { readonly head: HostHead; readonly naming: boolean; readonly onEnterWords: (() => void) | undefined }): ReactNode {
  const own = useRef<HTMLHeadingElement>(null);
  // The name last sent, until the window says the title anew: Return takes it, and so does
  // leaving the title as the words are entered.
  const sent = useRef<string | null>(null);

  // What the window says the title is, unless the person is typing it. The page owns the
  // heading's text, so React never writes over what is being typed.
  useLayoutEffect(() => {
    const title = own.current;
    sent.current = null;
    if (title !== null && document.activeElement !== title) title.textContent = head.title;
  }, [head]);

  useEffect(() => {
    const title = own.current;
    if (!naming || title === null) return;
    title.focus();
    const range = document.createRange();
    range.selectNodeContents(title);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);
  }, [naming]);

  const take = (): void => {
    const title = own.current;
    if (title === null) return;
    const name = (title.textContent ?? "").replace(/\s+/g, " ").trim();
    if (name === "") title.textContent = head.title;
    else if (name !== head.title && name !== sent.current) {
      sent.current = name;
      tell({ kind: "rename", title: name });
    }
  };

  return (
    <h1
      ref={own}
      className="cl-native-doc-title"
      contentEditable="plaintext-only"
      suppressContentEditableWarning
      spellCheck={false}
      onBlur={take}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing) return;
        if (event.key === "Enter" || (event.key === "Tab" && !event.shiftKey)) {
          event.preventDefault();
          take();
          onEnterWords?.();
        } else if (event.key === "Escape") {
          event.preventDefault();
          event.currentTarget.textContent = head.title;
          event.currentTarget.blur();
        }
      }}
    />
  );
}

/** Where a file the document shows is read from: the window answers for it. */
function imageUrl(file: string): string {
  return `docs-file://file/${encodeURIComponent(file)}`;
}

/** What is in force at the selection. */
function stateOf(editor: Editor): PageState {
  const heading = [1, 2, 3].find((level) => editor.isActive("heading", { level })) ?? 0;
  const href: unknown = editor.getAttributes("link")["href"];
  return {
    bold: editor.isActive("bold"),
    italic: editor.isActive("italic"),
    underline: editor.isActive("underline"),
    strike: editor.isActive("strike"),
    link: editor.isActive("link") && typeof href === "string" ? href : null,
    bulletList: editor.isActive("bulletList"),
    orderedList: editor.isActive("orderedList"),
    heading,
    table: editor.isActive("table"),
    canUndo: editor.isEditable && editor.can().undo(),
    canRedo: editor.isEditable && editor.can().redo(),
    selected: !editor.state.selection.empty,
  };
}

/** The document's words, as the person may change them. */
function Words({
  ydoc,
  told,
  act,
  onTitled,
}: {
  readonly ydoc: Y.Doc;
  readonly told: Told;
  readonly act: { current: ((message: FromHost) => void) | null };
  readonly onTitled: (titled: boolean) => void;
}): ReactNode {
  const directory: Mentionable = useMemo(() => ({ people: told.people.map((p) => ({ id: p.id, name: p.name, active: true })), groups: [] }), [told.people]);
  const mentions = useCallback((query: string) => mentionCandidates(directory, query, told.me, false).filter((c) => c.kind === "user"), [directory, told.me]);
  const title = told.head.title;
  const editor = useDocEditor({
    label: title,
    ydoc,
    editable: told.editable,
    mode: told.suggesting ? "suggesting" : "editing",
    author: told.me,
    newId: () => crypto.randomUUID(),
    cursors: told.cursors,
    activeComment: told.activeComment,
    onChooseComment: (id) => tell({ kind: "chooseComment", id }),
    onSelection: (selection) => tell({ kind: "selection", anchor: selection === null ? null : toBase64(selection.anchor), head: selection === null ? null : toBase64(selection.head) }),
    imageUrl,
    mentions,
  });

  useReport(editor, title, onTitled, true, told.editable);

  // The chosen comment's words are brought into view.
  useEffect(() => {
    if (told.activeComment === null) return;
    const marked = [...editor.view.dom.querySelectorAll("[data-comment]")].find((element) => element.getAttribute("data-comment") === told.activeComment);
    marked?.scrollIntoView({ block: "center", behavior: "smooth" });
  }, [editor, told.activeComment]);

  useEffect(() => {
    act.current = (message) => {
      if (editor.isDestroyed) return;
      if (message.kind === "comment") {
        const { from, to, empty } = editor.state.selection;
        if (empty || !editor.isEditable) {
          tell({ kind: "commentBegun", id: message.id, quote: null });
          return;
        }
        const quote = editor.state.doc.textBetween(from, to, " ");
        editor.chain().focus().setMark("comment", { id: message.id }).run();
        tell({ kind: "commentBegun", id: message.id, quote });
      } else if (message.kind === "removeComment") {
        editor.view.dispatch(removeComment(editor.state.tr, message.id));
      } else if (message.kind === "caret") {
        // Off the words, what is dropped goes after the selection, never in place of it.
        const at = editor.view.posAtCoords({ left: message.x, top: message.y });
        editor.chain().focus().setTextSelection(at === null ? editor.state.selection.to : at.pos).run();
      } else if (message.kind === "command") {
        run(editor, message);
      }
    };
    return () => {
      act.current = null;
    };
  }, [editor, act]);

  return <DocPage editor={editor} />;
}

/**
 * Tells the window what is in force where the selection is, for its bar, and, for a document,
 * which comments and suggestions the words carry, in their order: each when it changes. Also
 * says whether the words begin with the title.
 */
function useReport(editor: Editor, title: string, onTitled: (titled: boolean) => void, notes: boolean, editable: boolean): void {
  useEffect(() => {
    const last = { state: "", notes: "" };
    const report = (): void => {
      if (editor.isDestroyed) return;
      const state = { kind: "state" as const, state: stateOf(editor) };
      const text = JSON.stringify(state);
      if (text !== last.state) tell(state);
      last.state = text;
      if (notes) {
        const found = notesIn(editor.state.doc);
        const carried = { kind: "notes" as const, order: found.order, suggestions: [...found.suggestions.values()] };
        const listed = JSON.stringify(carried);
        if (listed !== last.notes) tell(carried);
        last.notes = listed;
      }
      const first = editor.state.doc.firstChild;
      onTitled(first !== null && first.type.name === "heading" && first.textContent.trim().toLocaleLowerCase() === title.trim().toLocaleLowerCase());
    };
    report();
    editor.on("transaction", report);
    editor.on("focus", report);
    return () => {
      editor.off("transaction", report);
      editor.off("focus", report);
    };
  }, [editor, editable, title, onTitled, notes]);
}

/** A text or Markdown file's words: not shared as they are typed, and handed to the window after each change. */
function FileWords({ file, act, onTitled }: { readonly file: FileTold; readonly act: { current: ((message: FromHost) => void) | null }; readonly onTitled: (titled: boolean) => void }): ReactNode {
  const editor = useTextFileEditor({
    label: file.head.title,
    content: file.content,
    editable: file.editable,
    imageUrl,
    onChange: (content) => tell({ kind: "content", content }),
  });
  useReport(editor, file.head.title, onTitled, false, file.editable);
  useEffect(() => {
    act.current = (message) => {
      if (!editor.isDestroyed && message.kind === "command") run(editor, message);
    };
    return () => {
      act.current = null;
    };
  }, [editor, act]);
  return <TextFilePage editor={editor} format={file.plain ? "plain" : "markdown"} />;
}

/** Does what the window's bar asks to the selection. */
function run(editor: Editor, command: Extract<FromHost, { kind: "command" }>): void {
  const chain = editor.chain().focus();
  switch (command.name) {
    case "bold":
      chain.toggleBold().run();
      break;
    case "italic":
      chain.toggleItalic().run();
      break;
    case "underline":
      chain.toggleUnderline().run();
      break;
    case "strike":
      chain.toggleStrike().run();
      break;
    case "paragraph":
      chain.setParagraph().run();
      break;
    case "heading":
      if (command.level === 1 || command.level === 2 || command.level === 3) chain.setHeading({ level: command.level }).run();
      break;
    case "bulletList":
      chain.toggleBulletList().run();
      break;
    case "orderedList":
      chain.toggleOrderedList().run();
      break;
    case "table":
      chain.insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run();
      break;
    case "link":
      if (command.href === null || command.href === undefined || command.href === "") chain.extendMarkRange("link").unsetLink().run();
      else chain.extendMarkRange("link").setLink({ href: command.href }).run();
      break;
    case "image":
      if (command.files !== undefined && command.files.length > 0) chain.insertContent(command.files.map((file) => ({ type: "image", attrs: { file, alt: "" } }))).run();
      break;
    case "undo":
      chain.undo().run();
      break;
    case "redo":
      chain.redo().run();
      break;
    case "focus":
      if (command.at === "start") editor.chain().focus("start").run();
      else chain.run();
      break;
  }
}

/** The document now against a version: what was added since, and what was taken out. */
function Compared({ ydoc, label, then }: { readonly ydoc: Y.Doc; readonly label: string; readonly then: string }): ReactNode {
  const snapshot = useMemo(() => fromBase64(then), [then]);
  const editor = useCompareEditor({ label, ydoc, then: snapshot, imageUrl });
  return <DocPage editor={editor} />;
}
