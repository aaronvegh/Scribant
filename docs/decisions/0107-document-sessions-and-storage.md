# 0107: Collaborative documents: sessions and storage

- **Date:** 2026-11-22
- **Status:** Decided by Claude, delegated by Aaron. The `smallstr` advisory ignore below needs Aaron's agreement, as every advisory ignore has.
- **Spec sections:** 4.4, 4.6, 5.8, 5.11, 6.1, 6.9, 8.4
- **Follows:** [0013](0013-collaborative-editing.md), [0032](0032-presence.md)

## Question

Phase 2 step 11 brings collaborative documents. This record covers the first part: how a document is stored, how a session works, and how edits made offline reach the server. The second part covers comments, suggestion mode, named versions and document cursors, with a record of its own. The step is done when two clients edit one document, one of them offline, and both end with the same text. A viewer's update must be refused, and the update decoder must be fuzzed.

Spike 3 settled the editor and the shape of a session (decision 0013). The core owns the document in `yrs`, and the editor holds a Yjs mirror. A session exchanges state vectors, then streams updates both ways. These questions stay open:

- **The document's object:** what does its body hold, and where does it live?
- **Storage:** where is the content kept, and when is it compacted?
- **The session:** how does `objects.openDoc` look, and how do updates reach the sessions on other nodes?
- **Size:** how do large updates and whole documents cross a connection whose messages are at most 1 MiB?
- **Access:** how is `edit` checked on every update, and how does a session end when its user loses `view`?
- **The client:** where does it keep a document offline, and how does it know which edits the server has?

## Decision

### The document object

- **`coldline.docs.document`** sits in a space. Folders and My files come with the Files app (step 12).
  - Its body holds only its `title`.
  - Its content is a collaborative document, kept beside the object.
  - It keeps edit history (`versioned = "edits"`).
- **A type declares `capabilities.collaborative`** for content of this kind.
  - Only Coldline's own types may declare it. The content follows Tiptap's schema, which only Coldline's editor knows until plugins come in Phase 4.
  - A collaborative type is not a container: what it holds is in its document.

### Storage (spec 4.6)

- **Two tables:**
  - `documents` holds, for each document, a snapshot (one Yjs v1 update) and the number of the last update merged into it.
  - `document_updates` holds the updates sent since, numbered in order, each with its session, its editor and when it came.

  Both go with the object when it is purged, and row-level security keeps each to its org.
- **The store makes the empty content** in the transaction that creates the document.
- **Compaction:** a job, `compact_document`, merges the updates into a new snapshot and removes them.
  - The first update after each snapshot queues the job, to run 30 seconds later. Its key names that snapshot, so a burst of typing is merged once.
  - An update stored while the job runs sees a newer snapshot, and queues the next job itself.
  - The job also makes the document's next version. It is modified by the last editor, at the time of their last update, with `content` among its properties and the editors in its history. So lists and sync see when a document was last edited, without an event for every keystroke.
  - Searchable text is extracted from the snapshot in step 15.
- **Forgiving merges:** an update `yrs` cannot apply, though it was checked when stored, is left out of the merge and logged. One bad update cannot stop a document from opening or being compacted.

### The session (spec 5.8)

- **`Objects.openDoc(id, stateVector, listener)`** needs `view`. It returns:
  - a `DocSession`;
  - the server's state vector;
  - whether the user may send updates: they hold `edit` and the document is live.

  The listener is sent what the client lacks, then every update anyone else stores while the session is open. The client answers the server's state vector with an update of what the server lacks. Dropping the session ends it.
- **`DocSession.update(part, more)`** sends a Yjs v1 update in parts, of at most 512 KiB each, with at most 8 MiB in one update. The server checks it with `coldline-docs` before storing it.
- **`edit` is checked on every update,** in the transaction that stores it, on a live document. A viewer is refused, and someone who cannot see the document is told it does not exist.
- **What a session receives is always read through the store as its user,** with `view` checked on every read.
  - Each stored update is announced on one PostgreSQL channel, `coldline_documents`, as `<org> <document> <n>`. The announcement carries no content.
  - Each node listens once, and wakes the sessions watching that document. Each session reads what is new as its user.
  - A session is never sent its own updates back.
  - When the updates it lacks have been compacted, it is sent the whole document, which the client merges with what it holds.
  - Once its user cannot see the document, the next update ends the session (`DocListener.ended`) instead of reaching them.

### Updates are fuzzed

`coldline-docs` reads every update and state vector that crosses the network. It turns any panic in `yrs` into an error, and after one refuses to use that document again. Its fuzz target, `crates/coldline-docs/fuzz` `update`, reads, applies and answers any bytes, starting from seeds of genuine updates. It runs with the others in `scripts/fuzz.sh`.

### The client (spec 5.11)

- **The core keeps every update** it has made or been sent, in the account's encrypted database, so a document opens offline. Opening a document with a long log merges the log into one update.
- **Edits are counted.** For each document, the core counts the edits the user has made on the device, and how many of them the server has stored.
  - An edit counts as stored once the server has stored an update that holds it.
  - There is no outbox for documents: the exchange of state vectors carries everything the server lacks.
- **On every connection,** the engine opens a session for each open document, and for each document with edits not yet stored. The core sends what the server lacks; edits made while that is sent are sent too, before the session takes live edits.
- **The editor:**
  - `Account::open_document` gives the editor the whole document to fill its mirror;
  - `edit_document` takes each update the editor makes;
  - updates from elsewhere reach the editor as `DocumentEvent::Updated`;
  - `Editable` says whether the user may edit;
  - `Ended` says the document is gone.
- **A viewer's edits:**
  - once the server has said the user may only view, an edit is refused on the device;
  - edits made offline by someone who turns out to be a viewer stay on the device and are not sent.
- **A lost or purged document** is deleted from the device with its object.

### The `smallstr` advisory

`yrs` uses `smallstr`, which RustSec lists as unmaintained (RUSTSEC-2026-0215), though it has no known vulnerability. There is no `yrs` without it. `deny.toml` ignores that advisory, as it ignores others of the kind. A vulnerability advisory has its own ID, and still fails the check.

## Why

- **Snapshots and updates, rather than a `yrs` document kept in memory on the server,** because sessions need not stick to a node (spec 6.9). Every node reads the same rows, and a restarted node loses nothing.
- **An announcement without content, read back through the store,** because every byte a session receives is then read with its user's access checked at that moment. A `NOTIFY` payload is also limited to 8,000 bytes.
- **A version per compaction, not per update,** because a version is an event, and every subscriber of the space would receive one for each keystroke.
- **Counting edits on the client, rather than an outbox,** because Spike 3 showed that the exchange of state vectors carries everything edited offline (decision 0013, finding 2). The count only says whether a document needs a session when the device connects.

## Consequences

- `coldline-docs` is a new crate, used by the store, the server and the client core.
- The store gains a migration, the `compact_document` job and `StoreError::DocumentRefused`.
- The protocol gains `Objects.openDoc`, `DocSession` and `DocListener`.
- The client's local database gains `documents` and `document_updates` (schema 13).
- Tests:
  - `coldline-store/tests/documents.rs` covers access, trash, compaction and purging;
  - `coldline-server/tests/documents.rs` covers sessions over RPC: updates in parts, viewers refused, and a session ended with its user's access;
  - `coldline-client-core/tests/documents.rs` is the step's test: two clients, one offline and restarted, end with the same text, and a viewer cannot edit.
- The Mac app's editor (step 14) uses the client core's API. The second part of step 11 adds comments, suggestion mode, named versions, comparing and restoring them, and document cursors in presence.
