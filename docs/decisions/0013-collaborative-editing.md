# 0013: Collaborative editing (Spike 3)

- **Date:** 2026-11-13
- **Status:** Accepted. Spike 3 passed on two Macs (2026-11-13). Aaron left the technical choices to Claude.
- **Spec sections:** 5.8, 9.2

## Question

Can the rich-text editor in React edit a document owned by `yrs` in the Rust core, across the Tauri bridge? If not, the plan's fallback is Yjs in the web view for the live editing session, with `yrs` on the server. Spec 9.2 also leaves the editor open: ProseMirror (through Tiptap) or Lexical, "whichever binds cleanly to `yrs`".

## Decision

**The core owns the document in `yrs`, and the editor is Tiptap 3 over a Yjs mirror.** The fallback is not needed.

- **The core holds the document.** It keeps the document as a log of updates on disk and syncs it with the server. The web view holds a Yjs mirror bound to the editor.
- **The mirror and the core exchange Yjs v1 updates over the Tauri bridge, as raw bytes:**
  - the whole state once, on opening;
  - after that, the web view's own updates in one direction, and the network's updates on a channel in the other.

  The mirror is a view: closing it loses nothing, and offline edits live in the core.
- **The core's `yrs` documents count text offsets in UTF-16 code units** (`OffsetKind::Utf16`), as Yjs does. With `yrs`'s default, byte offsets, every position after a non-ASCII character is wrong.
- **Comments are anchored by a `comment` mark on the text, not by relative positions alone.**
  - The mark carries the comment's id. It allows overlapping comments, and typing at either edge does not extend it.
  - The comment's body lives in a map in the same document.
  - The server and the core find a comment's text by reading the mark from the text's formatting attributes with `yrs`.
- **Editor choice: Tiptap (ProseMirror).** It bound cleanly through `@tiptap/extension-collaboration` and `@tiptap/y-tiptap`. Lexical was not tried, because the first candidate passed.

## Why

The evidence is in `spikes/3-collab-editing`. Versions:
- Tauri 2.12.5 and wry 0.57.2;
- `yrs` 0.28.1 and Yjs 13.6.33;
- Tiptap 3.33.1 and `@tiptap/y-tiptap` 3.3.0;
- macOS 27.2 (Apple M4 Pro) and macOS 27.2.1 (Apple M4).

| Condition | Result |
| --- | --- |
| Two Macs type into one document at once for 10 minutes | Pass. Two Macs on the same network typed for 10 minutes: 2,766 and 2,712 edits. The edits were inserts (with accented, CJK and emoji text), deletes, paragraph splits and joins, and bold. An earlier run on one Mac, with two app instances, also passed: 2,580 and 2,587 edits |
| Edits made offline merge on reconnect | Pass. On both runs, each client went offline 8 times, for 10 to 30 s, and kept typing. Everything merged on reconnecting. The headless test (`relay/tests/converge.rs`) also reopens a core from its log on disk |
| Both clients and the server end with identical document state | Pass. Both cores, both web views (their Yjs state read by `yrs`) and the relay end with the same document: 340 paragraphs, about 22,500 characters of XML. They also have the same state vector. On two Macs, the document ended with 359 paragraphs and about 24,800 characters of XML |
| A comment anchored to text survives edits around it | Pass with a comment **mark**: both editors and both cores (`yrs`) still find exactly the phrase. Edits ran right up to both edges of the phrase, and split and joined its paragraph. **Fail with relative positions alone**: see finding 1 |

Findings:

1. **Relative positions alone do not survive edits around a comment.**
   - The robot logged the moment it happened. Splitting the commented phrase's paragraph before the phrase collapsed the anchor to nothing on both clients.
   - Before that, the anchor's start had already drifted: text typed at the phrase's start edge was taken into the comment.
   - The cause: y-prosemirror applies a structural change by deleting the moved text and inserting it again as new Yjs items. A relative position still points at the deleted items.
   - Yjs and `yrs` agree on the collapsed result, so this is not a sync fault. Spec 5.8's "CRDT relative positions" needs the change below.
   - The comment mark is part of the text, so it moves with the text and held through every run.
2. **Offline edits need no outbox for documents.** On reconnecting, the core and the relay each send their state vector and answer the other's with what it lacks. That carries everything edited offline. The robot went offline for 10 to 30 s at a time, and the core restarted from its log in the headless test, without losing an edit.
3. **Splitting a surrogate pair.**
   - ProseMirror positions count UTF-16 code units, so a program can split an emoji in half. A person's keyboard cannot.
   - Yjs and `yrs` both turn the orphaned half into U+FFFD, and agree byte for byte (`split_surrogates_match_yjs`).
   - The editor's own state can briefly hold the lone half until Yjs's version reaches it. Product code that edits text programmatically (the assistant, suggestion mode) must move positions off a pair's middle.
4. **Web view timers are throttled while the window is hidden or the screen is locked,** even with `backgroundThrottling: disabled`. Messages on a Tauri channel are not. Anything in the web view that must keep time in the background should be driven from the core.
5. **The bridge carries Yjs updates comfortably.** Each client sent about 12 KB and received about 11 KB a minute, while making more than 250 edits a minute. Each update is one raw-bytes IPC call; none failed.
6. **macOS Local Network privacy blocks an app that reaches a server on the local network.**
   - The first two-Mac attempt failed because of it. The second Mac's client connected once, and then every connection failed with "No route to host". `curl` on the same Mac still reached the relay.
   - No prompt appeared, and the app was not listed in System Settings → Privacy & Security → Local Network. The client had been started from an SSH session as a bare binary, where macOS cannot ask.
   - The passing run carried the second Mac's connection through an SSH tunnel to its own loopback address, which the rule does not cover. The edits still crossed the network between the two Macs.
   - The Coldline app meets the same rule whenever its server is on the local network, as a self-hosted server often is. Its `Info.plist` needs `NSLocalNetworkUsageDescription`, and step 7 tests the signed app reaching a server on the local network.

## Consequences

- **Spec 5.8** changes: comments are anchored by a mark on the text, with the comment in the document; relative positions are not enough.
- **Spec 9.2** changes: the editor is Tiptap; the core owns the document and the web view holds a Yjs mirror.
- **`coldline-docs`** (spec 6.1):
  - uses `OffsetKind::Utf16` everywhere;
  - reads comment marks from formatting attributes, for search, notifications and the "comments on this text" view;
  - checks `edit` per update as 5.8 says.
- **Server sessions follow the relay's shape:** state vectors on opening, then updates both ways. The capnp `DocSession` carries these same two messages.
- **The Mac app (step 7)** declares `NSLocalNetworkUsageDescription` and is tested reaching a server on the local network (finding 6).
- **Lexical is not tried.** Tiptap met every condition, and nothing in the spike points to a reason to try another editor.
