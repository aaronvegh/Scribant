/**
 * A document open in Docs (spec 8.4, 5.8; decisions 0013, 0108, 0112): its Yjs mirror kept in
 * step with the client core over the bridge's channel, the editor over it, the others' cursors,
 * and the comments, suggestions and versions beside it.
 *
 * The core owns the document. The mirror takes the whole document first, then each update made
 * elsewhere; every update the editor makes goes back to the core, which keeps it, sends it,
 * and resends it after a reconnection. Offline, editing goes on, and the core sends the
 * updates when it can.
 */

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import * as bridge from "@scribant/bridge";
import type { DocumentAccess, DocumentThread, DocumentVersion } from "@scribant/bridge";
import {
  Banner,
  CommentsPanel,
  CompareBar,
  DocHeader,
  DocLayout,
  DocPage,
  DocToolbar,
  NameSheet,
  notesIn,
  removeComment,
  useCompareEditor,
  useDocEditor,
  useStrings,
  VersionsPanel,
  type CommentsPanelProps,
  type DocPanel,
  type EditMode,
  type RemoteCursor,
  type SuggestionInText,
} from "@scribant/ui";
import * as Y from "yjs";

import { usePresence } from "../chat/hooks.ts";
import { mentionCandidates } from "../chat/logic.ts";
import { useLive } from "../useLive.ts";
import { fromBase64, threadOf, versionsOf } from "./docs.ts";

/** The editor `useDocEditor` makes. */
type Editor = ReturnType<typeof useDocEditor>;

/** Updates from the core, which the mirror does not send back. */
const CORE = Symbol("core");

interface Mirror {
  readonly ydoc: Y.Doc;
  /** Whether the whole document has arrived. */
  readonly ready: boolean;
  /** What the server says the person may do; null until a session opens. */
  readonly access: DocumentAccess | null;
  /** Whether the person can no longer see it. */
  readonly ended: boolean;
  /** Counts updates from elsewhere, for what is read from the core to follow them. */
  readonly changed: number;
}

/** The document's mirror, open in the core for as long as the component is shown. */
function useMirror(account: string, document: string, fail: (error: unknown) => void): Mirror {
  // The mirror keeps what is deleted, for versions to be shown against it.
  const [ydoc] = useState(() => new Y.Doc({ gc: false }));
  const [ready, setReady] = useState(false);
  const [access, setAccess] = useState<DocumentAccess | null>(null);
  const [ended, setEnded] = useState(false);
  const [changed, setChanged] = useState(0);
  useEffect(() => {
    let viewer: number | null = null;
    let closed = false;
    // The editor's updates made before the core gave the editor its number.
    const waiting: Uint8Array[] = [];
    const send = (open: number, update: Uint8Array): void => {
      bridge.editDocument(account, document, open, update).catch(fail);
    };
    const onUpdate = (update: Uint8Array, origin: unknown): void => {
      if (origin === CORE) return;
      if (viewer === null) waiting.push(update);
      else send(viewer, update);
    };
    ydoc.on("update", onUpdate);
    bridge
      .openDocument(account, document, {
        update: (update) => {
          if (closed) return;
          Y.applyUpdate(ydoc, update, CORE);
          setReady(true);
          setChanged((n) => n + 1);
        },
        message: (message) => {
          if (closed) return;
          if (message.kind === "access") setAccess(message.access);
          else setEnded(true);
        },
      })
      .then((opened) => {
        if (closed) {
          bridge.closeDocument(account, document, opened.viewer).catch((error: unknown) => console.debug("closing a document", error));
          return;
        }
        viewer = opened.viewer;
        // A message on the channel may have said it already, and more recently.
        setAccess((now) => now ?? opened.access);
        for (const update of waiting.splice(0)) send(opened.viewer, update);
      })
      .catch(fail);
    return () => {
      closed = true;
      ydoc.off("update", onUpdate);
      if (viewer !== null) bridge.closeDocument(account, document, viewer).catch((error: unknown) => console.debug("closing a document", error));
    };
  }, [account, document, ydoc, fail]);
  return { ydoc, ready, access, ended, changed };
}

/** Something read from the core about the document, read again a moment after it changes. */
function useRead<T>(read: (() => Promise<T>) | null, again: string): T | null {
  const [value, setValue] = useState<{ readonly key: string; readonly value: T } | null>(null);
  const latest = useRef(read);
  latest.current = read;
  const on = read !== null;
  useEffect(() => {
    if (!on) return;
    let live = true;
    const timer = window.setTimeout(() => {
      latest.current?.()
        .then((v) => {
          if (live) setValue({ key: again, value: v });
        })
        .catch((error: unknown) => console.debug("reading a document's notes", error));
    }, 250);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [on, again]);
  return on ? (value?.value ?? null) : null;
}

/** The comments and suggestions in the text, in its order, as the text changes. */
function useNotes(editor: Editor): ReturnType<typeof notesIn> {
  const [notes, setNotes] = useState(() => notesIn(editor.state.doc));
  useEffect(() => {
    let frame = 0;
    const update = (): void => {
      window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => setNotes(notesIn(editor.state.doc)));
    };
    update();
    editor.on("update", update);
    return () => {
      window.cancelAnimationFrame(frame);
      editor.off("update", update);
    };
  }, [editor]);
  return notes;
}

/** The panel's items: the comments and suggestions in the text's order, then comments whose words are gone. */
function panelItems(order: ReturnType<typeof notesIn>["order"], suggestions: ReadonlyMap<string, SuggestionInText>, threads: readonly DocumentThread[], draft: string | null): CommentsPanelProps["items"] {
  const byId = new Map(threads.map((t) => [t.id, t]));
  const shown = new Set<string>();
  const items: CommentsPanelProps["items"][number][] = [];
  for (const note of order) {
    if (note.kind === "comment") {
      const thread = byId.get(note.id);
      if (thread === undefined || shown.has(thread.id)) continue;
      shown.add(thread.id);
      items.push({ kind: "comment", thread: threadOf(thread) });
    } else {
      const s = suggestions.get(note.id);
      if (s === undefined) continue;
      items.push({ kind: "suggestion", suggestion: { id: s.id, by: s.by, at: new Date(s.at ?? Date.now()).toISOString(), inserted: s.inserted, deleted: s.deleted } });
    }
  }
  for (const thread of threads) {
    if (!shown.has(thread.id) && thread.id !== draft) items.push({ kind: "comment", thread: threadOf(thread) });
  }
  return items;
}

export interface OpenDocumentProps {
  readonly account: string;
  readonly document: string;
  readonly me: string;
  /** Its title, as the browser knows it. */
  readonly title: string;
  /** The folders above it, outermost first, named. */
  readonly path: readonly string[];
  readonly onPath: (index: number) => void;
  /** The file menu beside its title. */
  readonly menu: ReactNode;
  /** Docs' navigator, while the sidebar is shown. */
  readonly nav: ReactNode | null;
  readonly sidebar: boolean;
  readonly onSidebar: (shown: boolean) => void;
  readonly mode: EditMode;
  readonly onMode: (mode: EditMode) => void;
  readonly panel: DocPanel | null;
  readonly onPanel: (panel: DocPanel | null) => void;
  readonly onShare: () => void;
  /** Closes the document, back to its folder. */
  readonly onClose: () => void;
  /** The person's verbs on it, if known: what they may do while offline. */
  readonly verbs: ReadonlySet<string> | null;
  readonly online: boolean;
  /** Adds images from files, uploaded beside the document; returns their ids. */
  readonly onChooseImages: (() => Promise<readonly string[]>) | null;
  readonly fail: (error: unknown) => void;
  /** Set to what comments on the selection, for the menu bar. */
  readonly commentNow: { current: (() => void) | null };
  /** Told what the person may do as it changes, for iOS's bar to say under the title. */
  readonly onAccess?: (access: DocumentAccess) => void;
}

/** A document open in the editor, with its header, formatting bar, page and panel. */
export function OpenDocument(props: OpenDocumentProps): ReactNode {
  const t = useStrings();
  const mirror = useMirror(props.account, props.document, props.fail);
  if (!mirror.ready) {
    return (
      <div className="cl-doc-loading" aria-busy="true">
        {!props.online && <Banner tone="info" title={t("docs-app-not-here")} />}
      </div>
    );
  }
  return <ReadyDocument {...props} mirror={mirror} />;
}

/** What the person may do: as the server said, or, offline, as their verbs say. */
function accessFrom(access: DocumentAccess | null, verbs: ReadonlySet<string> | null, ended: boolean): DocumentAccess {
  if (ended) return "view";
  if (access !== null) return access;
  if (verbs === null || verbs.has("edit")) return "edit";
  return verbs.has("comment") ? "comment" : "view";
}

function ReadyDocument({ account, document, me, title, path, onPath, menu, nav, sidebar, onSidebar, mode, onMode, panel, onPanel, onShare, onClose, verbs, online, onChooseImages, fail, commentNow, onAccess, mirror }: OpenDocumentProps & { readonly mirror: Mirror }): ReactNode {
  const t = useStrings();
  const access = accessFrom(mirror.access, verbs, mirror.ended);
  useEffect(() => onAccess?.(access), [onAccess, access]);
  // Someone who may only comment always suggests (decision 0108).
  const shownMode: EditMode = access === "comment" ? "suggesting" : mode;
  const [active, setActive] = useState<string | null>(null);
  const [draft, setDraft] = useState<{ readonly id: string; readonly quote: string } | null>(null);
  const [showResolved, setShowResolved] = useState(false);
  const [comparing, setComparing] = useState<string | null>(null);
  const [naming, setNaming] = useState(false);

  // The others here, and where they are.
  const presence = usePresence(account, [document]).get(document);
  const cursors: readonly RemoteCursor[] = useMemo(
    () => (presence?.cursors ?? []).filter((c) => c.user !== me && c.anchor !== "").map((c) => ({ person: c.user, anchor: fromBase64(c.anchor), head: fromBase64(c.head) })),
    [presence, me],
  );
  const others = useMemo(() => [...new Set((presence?.cursors ?? []).map((c) => c.user))].filter((u) => u !== me).map((person) => ({ person })), [presence, me]);

  const onSelection = useCallback(
    (selection: { readonly anchor: Uint8Array; readonly head: Uint8Array } | null) => {
      bridge
        .setCursor(account, document, selection === null ? [] : Array.from(selection.anchor), selection === null ? [] : Array.from(selection.head))
        .catch((error: unknown) => console.debug("placing the cursor", error));
    },
    [account, document],
  );
  const imageUrl = useCallback((file: string) => bridge.blobUrl(account, file), [account]);
  // "@" offers the org's people, in the words and in comments; they are told (decision 0114).
  const directoryLive = useLive(account, { kind: "directory" });
  const directory = directoryLive.state === "ready" ? directoryLive.value : null;
  const mentions = useCallback((query: string) => mentionCandidates(directory, query, me, false).filter((c) => c.kind === "user"), [directory, me]);
  const editor = useDocEditor({
    label: title,
    ydoc: mirror.ydoc,
    editable: access !== "view" && comparing === null,
    mode: shownMode,
    author: me,
    newId: () => crypto.randomUUID(),
    cursors,
    activeComment: active,
    onChooseComment: (id) => {
      setActive(id);
      onPanel("comments");
    },
    onSelection,
    imageUrl,
    mentions,
  });
  // Leaving takes the cursor away.
  useEffect(() => () => onSelection(null), [onSelection]);

  // Threads come from the core, as the comments are kept; read again as the document or its notes change.
  const [objectsChanged, setObjectsChanged] = useState(0);
  useEffect(() => {
    const stop = bridge.onChange((change) => {
      if (change.kind === "objects" && change.account === account) setObjectsChanged((n) => n + 1);
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, [account]);
  const [posted, setPosted] = useState(0);
  const threads = useRead(() => bridge.documentThreads(account, document), `${String(mirror.changed)}-${String(objectsChanged)}-${String(posted)}`) ?? [];
  // Read again as each version is made, 30 seconds after the first change since the last (spec 4.6).
  const versionsKey = `${String(online)}-${String(posted)}-${String(objectsChanged)}`;
  const versionViews: readonly DocumentVersion[] | null = useRead(panel === "versions" && online ? () => bridge.documentVersions(account, document) : null, versionsKey);
  const versions = versionViews === null ? null : versionsOf(versionViews);
  const notes = useNotes(editor);
  const items = panelItems(notes.order, notes.suggestions, threads, draft?.id ?? null);
  const open = threads.filter((th) => !th.resolved).length;

  const comment = (): void => {
    if (access === "view") return;
    const { from, to, empty } = editor.state.selection;
    if (empty) return;
    const id = crypto.randomUUID();
    const quote = editor.state.doc.textBetween(from, to, " ");
    editor.chain().focus().setMark("comment", { id }).run();
    setDraft({ id, quote });
    setActive(id);
    onPanel("comments");
  };
  commentNow.current = access === "view" || comparing !== null ? null : comment;
  useEffect(() => () => {
    commentNow.current = null;
  }, [commentNow]);
  const cancelDraft = (): void => {
    if (draft === null) return;
    editor.view.dispatch(removeComment(editor.state.tr, draft.id));
    setDraft(null);
  };

  const version = comparing === null ? undefined : versionViews?.find((v) => String(v.version) === comparing);
  const header = (
    <DocHeader
      path={path}
      onPath={onPath}
      title={title}
      menu={menu}
      sidebar={sidebar}
      onSidebar={onSidebar}
      presence={others}
      access={access}
      mode={shownMode}
      onMode={onMode}
      comments={open}
      panel={panel}
      onPanel={(next) => {
        if (next !== "versions") setComparing(null);
        onPanel(next);
      }}
      onClose={onClose}
      onShare={onShare}
    />
  );
  const shownPanel =
    panel === "comments" ? (
      <CommentsPanel
        items={items}
        active={active}
        draft={draft}
        canComment={access !== "view"}
        canResolve={access === "edit"}
        canManage={verbs?.has("manage") ?? false}
        showResolved={showResolved}
        onShowResolved={setShowResolved}
        onChoose={setActive}
        mentions={mentions}
        onPost={(id, body, mentioned) => {
          bridge
            .postDocumentComment(account, { document, id, text: body, quote: draft?.quote ?? null, thread: null, mentions: [...mentioned] })
            .then(() => setPosted((n) => n + 1))
            .catch(fail);
          setDraft(null);
        }}
        onCancelDraft={cancelDraft}
        onReply={(thread, body, mentioned) => {
          bridge
            .postDocumentComment(account, { document, id: crypto.randomUUID(), text: body, quote: null, thread, mentions: [...mentioned] })
            .then(() => setPosted((n) => n + 1))
            .catch(fail);
        }}
        onResolve={(thread, resolved) => {
          bridge
            .resolveDocumentThread(account, document, thread, resolved)
            .then(() => setPosted((n) => n + 1))
            .catch(fail);
        }}
        onDelete={(_thread, id) => {
          bridge
            .deleteDocumentComment(account, document, id)
            .then(() => setPosted((n) => n + 1))
            .catch(fail);
        }}
        onAccept={(id) => {
          bridge.resolveSuggestion(account, document, id, true).catch(fail);
        }}
        onReject={(id) => {
          bridge.resolveSuggestion(account, document, id, false).catch(fail);
        }}
        onClose={() => {
          cancelDraft();
          onPanel(null);
        }}
      />
    ) : panel === "versions" ? (
      <VersionsPanel
        versions={versions}
        chosen={comparing}
        onChoose={(id) => setComparing(id === versions?.[0]?.id ? null : id)}
        {...(access === "edit" && versions !== null && versions.length > 0 ? { onName: () => setNaming(true) } : {})}
        onClose={() => {
          setComparing(null);
          onPanel(null);
        }}
      />
    ) : null;
  const named = versionViews?.find((v) => String(v.version) === (comparing ?? versions?.[0]?.id));
  return (
    <>
      <DocLayout
        {...(sidebar && nav !== null ? { nav } : {})}
        header={header}
        toolbar={
          version !== undefined ? (
            <CompareBar
              version={version.name ?? t("docs-app-version-at", { at: new Date(version.at).toLocaleString() })}
              onRestore={() => {
                bridge.restoreDocumentVersion(account, document, version.snapshot).catch(fail);
                setComparing(null);
              }}
              onStop={() => setComparing(null)}
            />
          ) : (
            <>
              {mirror.ended && <Banner tone="danger" title={t("docs-app-ended")} />}
              {access !== "view" && (
                <DocToolbar
                  editor={editor}
                  onComment={comment}
                  suggesting={shownMode === "suggesting"}
                  {...(access === "edit" && onChooseImages !== null
                    ? {
                        onImage: () => {
                          onChooseImages()
                            .then((files) => {
                              if (files.length > 0) editor.chain().focus().insertContent(files.map((file) => ({ type: "image", attrs: { file, alt: "" } }))).run();
                            })
                            .catch(fail);
                        },
                      }
                    : {})}
                />
              )}
            </>
          )
        }
        page={version === undefined ? <DocPage editor={editor} /> : <ComparePage key={version.version} label={title} ydoc={mirror.ydoc} then={version.snapshot} imageUrl={imageUrl} />}
        {...(shownPanel === null ? {} : { panel: shownPanel })}
      />
      {naming && named !== undefined && (
        <NameSheet
          title={t("docs-app-name-version")}
          label={t("docs-app-version-name")}
          initial={named.name ?? ""}
          action={t("docs-app-save")}
          allowEmpty
          onDone={(name) => {
            bridge
              .nameDocumentVersion(account, document, named.version, name === "" ? null : name)
              .then(() => setPosted((n) => n + 1))
              .catch(fail);
          }}
          onClose={() => setNaming(false)}
        />
      )}
    </>
  );
}

/** The document now against a version: what was added since, and what was taken out. */
function ComparePage({ label, ydoc, then, imageUrl }: { readonly label: string; readonly ydoc: Y.Doc; readonly then: string; readonly imageUrl: (file: string) => string }): ReactNode {
  const snapshot = useMemo(() => fromBase64(then), [then]);
  const editor = useCompareEditor({ label, ydoc, then: snapshot, imageUrl });
  return <DocPage editor={editor} />;
}
