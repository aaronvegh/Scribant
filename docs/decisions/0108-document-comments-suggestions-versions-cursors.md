# 0108: Collaborative documents: comments, suggestions, versions and cursors

- **Date:** 2026-11-22
- **Status:** Decided by Claude, delegated by Aaron.
- **Spec sections:** 5.8, 6.1, 7.8, 8.4
- **Follows:** [0013](0013-collaborative-editing.md), [0032](0032-presence.md), [0052](0052-chat-types-and-access.md), [0107](0107-document-sessions-and-storage.md)

## Question

This record is the second part of Phase 2 step 11. Decision 0107 covers how documents are stored and how sessions work. This part covers the rest of the step:

- comments anchored by marks;
- suggestion mode;
- named versions, comparing two and restoring one;
- document cursors in presence.

Spike 3 settled that a comment is a `comment` mark on the words it covers, carrying the comment's id (decision 0013). These questions stay open:

- **Comments:** where does a comment's text live, and who keeps a thread's rules?
- **Commenters:** someone with `comment` but not `edit` must add a mark to the document. What may their update change?
- **Suggestions:** how is a suggestion held, and who accepts it?
- **Versions:** what does a version hold, so that it can be shown, compared and restored?
- **Cursors:** how do they reach the others in a document, and how often?

## Decision

### Comments

- **The mark is in the document; the comment is an annotation.**
  - The editor adds a mark, `comment` or Tiptap's `comment--<hash>` for one that overlaps another, with the value `{id}`.
  - The comment is a shared annotation on the document, `coldline.docs.comment`, keyed by that id. Its value holds the `thread`, the `text` and, for a thread's first comment, the `quote`: the words as they were.
  - A thread's state is a per-object annotation, `coldline.docs.thread`, keyed by the thread's id, with `resolved`.
  - So comments are synced, searched and audited like any annotation, and work offline through the outbox. The mark moves with the words; the thread stays when the words are deleted.
- **A new built-in app, Docs (`coldline-docs-app`),** owns these kinds (decision 0052), so the store writes them only while the app acts. Its actions:

  | Action | Does |
  | --- | --- |
  | `comment.post` | Starts a thread on the words marked with `id`, or replies in `thread` |
  | `comment.edit` | Changes the author's own comment |
  | `comment.delete` | Deletes a comment. Someone else's needs `manage`. A thread's first comment takes its replies and its state with it |
  | `thread.resolve` | Resolves a thread, or reopens it |
  | `version.name`, `version.unname` | Names one of the document's versions, or takes its name away |

  - A comment's id is chosen by the client, because the mark already carries it. It must be new on the document.
  - A reply's thread must exist, and a reply reopens a resolved thread.
  - Commenting needs `comment`, and naming a version needs `edit`. The store checks both.
- **The client core** reads threads from the annotations it holds and the marks in the document. Each thread carries the words its mark covers now, or none once they are all deleted.

### What a commenter may send

- **A commenter's update is checked against the document,** in the transaction that stores it, after the row lock. `coldline-docs` applies it to a copy and compares the two. The update may only:
  - add comment marks, never take one away;
  - add words marked as the commenter's own suggested insertion, and take them out again;
  - mark words as the commenter's own suggested deletion, and take that mark away again.

  Everything else must stay the same: the words, their other marks, the paragraphs and their attributes, and other people's suggestions.
- **The update must follow on from what the server holds.** For each replica it comes from, it starts at or before that replica's last change the server has.
  - An editor's change that was refused is never stored. A later update from the same replica would then depend on it, and `yrs` would hold that update back, unseen by every version.
  - The server refuses such an update, and the client core refuses it before it is sent.
- **The client core runs the same check before sending.** A commenter's editor is told `DocumentAccess::Comment`, and an edit that is not a contribution is refused on the device.
  - Contributions made offline that the server then refuses are dropped from the device, so they do not block every later update.
- **Limits:** a commenter cannot suggest structure, such as a new paragraph or a heading. They suggest words within paragraphs. The document may hold only the editor's fragment, `default`.

### Suggestions

- **A suggestion is a mark in the document alone:** `insertion` on words added, or `deletion` on words to remove, with the value `{id, by, at}`. It needs no annotation, because it has no text of its own.
- **Accepting or rejecting one is an edit,** so it needs `edit`. `Account::resolve_suggestion` makes the update:
  - accepting an insertion takes its mark away, and rejecting it deletes the words;
  - accepting a deletion deletes the words, and rejecting it takes its mark away.

  The update reaches the server and everyone else through the session, as any edit does.

### Versions

- **A version is what compaction makes** (decision 0107). Its history entry now holds the Yjs snapshot of the document then, base64-encoded, beside the editors.
- **Documents keep what they delete.** `coldline-docs` makes every document with `skip_gc`, so a snapshot can still show deleted words. The editor's Yjs document must be made with `gc: false` for the same reason, or what it sends would lose them.
- **A name is an annotation,** `coldline.docs.version`, keyed by the version's number. Only a version the document has had can be named.
- **Showing and comparing:** the editor builds a version from its snapshot, as y-prosemirror does, and compares two in the same way. `Account::document_versions` lists them, with their snapshots and names, and needs the device to be online.
- **Restoring** is an edit, so it needs `edit`. `Account::restore_document_version` replaces the document's content with the version's. The result is a new edit that everyone receives, so nothing is lost: the version before the restore stays in the history. Comment marks in the version come back with it.

### Cursors

- **A document can be watched in presence,** as a container is (decision 0032). Watching needs `view`.
- **`Presence.cursor(document, anchor, head)`** places the session's cursor, as two Yjs relative positions of at most 256 bytes each. An empty anchor takes it away.
  - The server takes at most one cursor every 50 ms from each session. A move within that time is not taken, and the client sends its latest one again after it.
  - A cursor goes when its session stops watching, leaves or loses `view`.
- **The watcher is told everyone else's cursor,** each with its user, beside who is online. Their own is left out, because their editor shows it already.
- **Like all presence,** cursors are held only in the server's memory.

## Why

- **Comments as annotations, rather than in the document,** because a comment needs `comment`, not `edit`. Its rules (one author edits it, a manager deletes it) are kept by an app on the SDK, where the store checks every verb. Text inside the Yjs document could be changed by anyone who edits it.
- **Suggestions in the document,** because a suggestion is a change to the text. It must move and merge with the text, as y-prosemirror's tracked changes do.
- **Checking a commenter's update by comparing the document before and after,** rather than reading the update's blocks, because that rule follows what the person sees. It holds however `yrs` encodes the change.
- **A snapshot per version, rather than a copy of the content,** because a snapshot is small. It names what the document held, which is all the editor needs to show or compare a version. Keeping deleted items costs space, but compaction keeps it to what was written.
- **Restore as a new edit,** because a CRDT cannot go back in time. Every replica must receive the change as it would any other.
- **50 ms for cursors,** because that is smooth enough to watch and is at most 20 messages a second for each person.

## Consequences

- `coldline-docs` gains:
  - marks: `comments`, `suggestions`, `resolve_suggestion` and `check_contribution`;
  - versions: `snapshot`, `at`, `restore` and `check_snapshot`;
  - `check_cursor` and `check_continues`.

  Its fuzz target covers each of them, with new seeds for a snapshot, a cursor and a comment mark.
- `coldline-model` gains the three annotation kinds and `DOCS_APP`.
- A new app crate, `coldline-docs-app`, is registered with the server.
- The store checks commenters' updates, and `open_document` returns `commentable`. Compaction keeps the snapshot.
- The protocol changes:
  - `openDoc` returns `commentable`;
  - `Presence.cursor` is added;
  - `PresenceListener.changed` carries `cursors`.
- The client core changes:
  - `DocumentEvent::Access` replaces `Editable`;
  - `PresenceView` carries `cursors`;
  - new: `document_threads`, `document_suggestions`, the comment and version actions, `document_versions`, `document_version_xml`, `resolve_suggestion`, `restore_document_version` and `set_cursor`.
- Tests:
  - `coldline-docs/tests/marks.rs` covers marks, contributions, suggestions, versions, restore and cursors;
  - `coldline-plugin-host/tests/docs.rs` covers the app's rules;
  - `coldline-store/tests/documents.rs` covers a commenter's update;
  - `coldline-events` covers cursors in its presence properties;
  - `coldline-client-core/tests/document_notes.rs` covers the second half of the step from end to end. A commenter comments and suggests, an editor accepts, a named version is restored, and a cursor reaches another client.
- The Mac app's editor (step 14) builds on this: the comments panel, suggestion mode, the version list and the cursors of others.
