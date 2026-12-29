# 0112: Docs in the Mac app

- **Date:** 2026-11-23
- **Status:** Decided. Aaron approved the mockups (`focus-docs-file-manager.png` and the editor mockup, decision 0093) and delegated the rest; Claude decided it.
- **Spec sections:** 5.8, 8.4, 9.2
- **Plan:** Phase 2 step 14

## Question

Step 14 puts Docs in the Mac app: the browser in three views and the viewer, Docs' navigator and the file menu beside an open document, the editor with cursors, comments, suggestions and versions, the sharing dialog, uploading, and opening a file in its desktop app. It is done "when stories cover every new component and an end-to-end test edits a document from two clients". That raises these questions:

- Where does the browser's data come from, and what do Recent, Starred and Shared with me hold?
- How does the editor in the web view stay in step with the document the client core owns?
- What can be suggested, and what is held back while suggesting?
- How are comments made, cursors shared and versions compared?
- What does the viewer show, and how does a file reach its desktop app and come back?
- Which parts of the mockup have nothing behind them yet?

## Decision

### The browser's data, in the client core

- **Two live queries** (`browser.rs`) give the browser what the device holds, offline too, with the user's pending changes shown at once (marked `pending`):
  - `DocsNavigation`: the user's My files, if made, and the spaces they can see, each with its folders and, last, its Templates container.
  - `DocsListing { place }`: a container's items, folders first and then by name, with the path above it; or one of three lists.
- **Each item** carries its owner, sizes, when it changed and who changed it, a file's version and whether it has a thumbnail, who has it checked out, and who can reach it: the space's members, only its owner (My files), only those it is shared with (below a folder that stopped inheriting), or someone shared it from where the user cannot see.
- **Recent** holds what the user opened on this device (a local table, `docs_opened`, written when a document opens), and what they made or last changed anywhere, newest first, at most 50.
- **Starred** is a private annotation, `coldline.docs.starred`, which only the Docs app writes (`item.star`): a person's stars are theirs alone, and follow them to every device.
- **Shared with me** holds what the user can see but whose container they cannot: something shared with them alone.

### The document and its editor (decision 0013)

- **The core owns the document;** the web view holds a Yjs mirror, made with `gc: false` so that versions can be shown against it.
- **The bridge carries raw bytes** both ways. `openDocument` opens a channel: the whole document first, then each update made elsewhere, with JSON beside them saying what the user may do (`edit`, `comment` or `view`) and when they can no longer see it. `editDocument` sends each update the editor makes, as a raw body with the account, document and editor's number as headers.
- **The editor waits for the whole document** before it is made, so that it never starts from an empty page and writes one. Updates made before the core gives the editor its number wait, and go in order.
- **Offline,** the user may do what their verbs last said; the server's word replaces that once a session opens.

### Suggesting (decision 0108)

- **Typing** adds words with an `insertion` mark (its id, who and when). Words typed next to one's own suggestion join it.
- **Deleting** marks words with a `deletion` mark. Deleting words of one's own suggestion removes them, as though never typed. Typing over a selection does both.
- **What a mark cannot say is held back** while suggesting: a new paragraph, formatting, tables, a pasted structure (pasted as plain text). The formatting bar says so. Comments still go on.
- **Someone who may only comment always suggests,** and the header says what they can do in place of Editing and Suggesting.
- Accepting and rejecting go through the core (`resolveSuggestion`), and take `edit`.

### Comments, cursors and versions

- **A comment's id is chosen on the device.** Its mark goes on the words first; the comment is posted with the words as they read then. Cancelled, the mark comes off. The panel lists comments and suggestions in the order they come in the text, read from the editor, then comments whose words are all gone, with their words as they were, struck through. Resolved threads are hidden until asked for.
- **Cursors** are Yjs relative positions, so they follow the text. The editor reports the user's selection on every move (the core sends the latest at most every so often), and takes it away when the page loses focus or closes. Others' carets show in their colour, with their name.
- **Comparing a version** draws a read-only copy of the mirror against the version's snapshot, with what was added since and what was taken out. Versions are listed only online, from the server. Naming one and restoring one take `edit`.

### The browser, the viewer and files

- **Three views,** as the Finder: a list sorted by its column headings (folders first), icons with thumbnails, and columns down the path with the chosen item's details at the end. Filters (all, the user's own, changed this week) and a search by name narrow the place shown.
- **New** makes a document, one from a template (the space's own, then the built-in starters named in the user's language; outside a space, the starters), a folder, an import of Markdown or Word, or an upload. Files dropped on the browser upload into the folder shown. Each takes `create_child` on the folder, and is held back where nothing can be made, as in Recent.
- **The right-click menu** on an item opens, opens in its app, renames, moves, stars, shares, copies its link and moves it to the trash. A document's file menu adds duplicate (a document made with it as the template), download as PDF, Word or Markdown, and show in its folder.
- **The viewer** shows an image, video, audio or PDF as it is, and an Office file through the PDF the converter made of it (decision 0110). Anything else shows its icon and offers its app. Download saves a plain copy through the Save panel.
- **Opening a file in its app** writes a copy, opens it, and watches it; once a save settles, Docs offers to upload it as a new version, on the file and in the browser. The app's name comes from Launch Services through `osascript`, so no `unsafe` code is needed.
- **Images in a document** are uploaded into its folder, as an import's are (decision 0111).
- **The sharing sheet** lists everyone with access and where it comes from, adds people and groups with a role, changes a role (by revoking and granting again), and removes direct grants. It needs `share`; stopping inheritance needs `manage`, and is offered on folders, the only containers it applies to.
- **Links** to a document, a folder or a file in a space, My files or a folder open in Docs. A file elsewhere, such as one attached to a message, still opens in the Mac's app for it (decision 0078).

### What the mockup showed that is left out

- **The storage meter:** there is no storage quota to measure against.
- **"Linked from" a channel:** nothing records where an item was shared from.
- **Open beside:** one app shows in one column; the page's sidebar button already keeps the navigator beside a document.
- **Viewers apart from editors** in the header's presence: presence says who has the document open, not what they may do in it.

## Why

- **Live queries in the core,** like every other list in the app, so the browser works offline and shows the user's own changes at once.
- **A private annotation for stars,** written only by the Docs app, so that a star is the person's own and the store keeps that rule however a client writes.
- **Raw bytes over a channel,** as decision 0013 chose: JSON would triple the size of every update, and the editor needs the order the core sends them in.
- **Holding back what a mark cannot say,** because a suggestion someone else accepts or rejects must be exactly what it shows. A tracked paragraph or format change needs more than marks; it can come later without changing this.
- **Leaving out what has nothing behind it,** following the rule that nothing is faked: each is a later step's to add, with its data.

## Consequences

- `coldline-model`: the annotation `coldline.docs.starred`.
- `coldline-docs-app`: the action `item.star`, and read access to folders and files.
- The client core: the `browser` module, the live queries `DocsNavigation` and `DocsListing`, `docs_opened`, `star_item`, `move_object` and `set_inherits`, and local migration 15 (`docs_opened`).
- The app crate (`docs.rs`): the document channel, opening a copy in its app and watching for saves, the Open and Save panels for import, export and upload, and the Docs commands in the bridge.
- `@coldline/ui`: the editor on Yjs (`useDocEditor`, `useCompareEditor`), the Suggesting extension, `notesIn`, the browser's and editor's components made real, and new sheets (`NameSheet`, `MoveSheet`, `TemplateSheet`), each with stories.
- The app: Docs in the bar between Mail and Issues, with its menu commands.
- Tests:
  - `coldline-client-core/tests/browser.rs`: navigation, a folder's items, Recent, Starred and Shared with me, across two devices with one going offline;
  - `coldline-plugin-host/tests/docs.rs`: stars are each person's own;
  - `coldline-client-core/tests/documents.rs` (step 11): two clients edit one document through `Account::open_document` and `edit_document`, the calls the bridge wraps, one of them offline, and end with the same text;
  - the story `Docs/Parts/Two Editors`: two editors in the browser kept in step through a stand-in for the core that speaks the bridge's protocol, each showing the other's caret; and `Suggesting Changes`, which types, takes back and deletes as a suggestion;
  - unit tests for the browser's data and the panel's notes.
- The Tauri channel itself, between the web view and the core, is exercised by the running app, not by an automated test: Tauri has no harness for a web view in CI.
