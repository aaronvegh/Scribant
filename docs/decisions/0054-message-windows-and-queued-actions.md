# 0054: Message windows in sync, reading back, Chat's live queries, and actions in the outbox

- **Date:** 2026-11-16
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 13, piece 3.
- **Spec sections:** 5.6, 5.7, 9.2

## Question

The client syncs the whole org through the root's container scope (0010). With Chat, that would bring every message ever posted to every device, at sign-in and at every resync. Spec 5.6 names windows on a `container` scope, "for example the last 30 days or 500 messages of a channel", but left them to the apps. Piece 3 must settle:

- what a window holds, and who sets it;
- how the client reads back past the window, and what happens to what it read back;
- how the server still tells the client what it has lost, when it no longer knows what the client holds;
- whether messages belong in the navigation tree, since a message is a container of its replies;
- how the client shows a conversation and a thread;
- how the client queues Chat's actions while offline, since Chat's types are written only through the app (0052, 0053).

## Decision

### Windows

- **A container type declares its window**, as `capabilities.window`: how many of its newest children a sync snapshot holds, each with everything below it. It is from 1 to 10,000. Channels and direct conversations hold their newest 200 messages, with their replies.
- **Only snapshots and gained objects are windowed.** Events are not. Every change to an object in a scope is sent, however old the object, so what the client has read back stays current. This replaces "cached as normal, but not kept live" in 5.6: keeping read-back messages live costs nothing more, and an edit or a deleted message never shows wrong.
- **A scope below the window is not cut by it.** A `container` scope on an old message holds its whole thread, and an `object` scope always holds its object.
- **Notifications are kept, however old.** A message holding one of the user's notifications, and what is above it, stays in their snapshot, so the inbox shows an unread mention from long ago.
- **"Newest" is by id.** Ids are UUIDv7s, so their order is the order the objects were made in. An index on `(org_id, parent_id, id)` serves the window and reading back.

### What the server tells the client it has lost

- **The subscriber keeps everything the user may hold, not only the window.** That is, every viewable object in the scopes, with no window applied. When access changes, it reports as lost anything in that set the user can no longer view, so a message the client read back is deleted when it should be.
- **Gained objects are windowed.** Being added to a busy private channel fetches its newest 200 messages, not its whole history.

### Reading back

- **`objects.list` gains `older` and `before`.** With `older`, it gives the page just older than `before`, or the newest page, still oldest first, and `more` says whether older ones remain.
- **`deep`** brings everything below each child, so messages come with their replies, in pages of 50. **`withAnnotations`** brings the annotations the user may see on all of them.
- **The client remembers which conversations it holds back to the start.** A resync forgets every page read back, and that record, since the snapshot may have dropped what the user lost. Pages are read again when needed.
- **A page fetched while a resync arrived is not applied.** It might bring back something the user lost. The client counts resyncs, and compares the count at the start and the end of the fetch.
- Reading back never alerts. Only what sync delivers is new.

### The navigation tree

- **A type may leave the navigation tree**, with `capabilities.navigation = false`. A message does: it holds replies, but it is not a place.
- **The Direct container is in everyone's tree**, as in a snapshot (0052).

### Chat in the client

- **Two live queries, `conversation` and `thread`.**
  - `conversation` gives a conversation's messages, oldest first. Each has its reply count, the time of the last reply, who replied, its reactions by emoji, and whether it is pinned. Replies posted to the conversation too are included. The result also says whether the client holds the conversation back to its start.
  - `thread` gives a message and its replies.
- **The user's actions show at once, as Chat will apply them:**
  - a message posted, edited or deleted;
  - a reaction set or cleared;
  - a message pinned or unpinned.

  Each is marked pending until it is final.
- **A post Chat refused stays in the conversation, marked refused, until the user discards it.** Other refused actions show only in the outbox, and the server's copy stands.

### Actions in the outbox

- **An outbox entry may ask an app to act.** Its mutation id is the action's id, so the app runs it at most once (0053). It names the object it concerns:
  - for a new message, the message's id, which the client chooses;
  - otherwise, the message or channel it changes.

  It waits for the user's earlier changes to that object, and never rebases: an input that needs a base version carries it.
- **A batch is sent in order.** Each run of mutations goes in one `mutate`, and each action in its own `act`, so a reply is sent after the message it answers.
- **A done action reports a sequence number.** Everything the action wrote is at or below it. The client treats the action as final once its cursor reaches that number, as for a mutation (5.6, "Consistency").
- **Refusals:**
  - a refusal in words, or by the app's manifest, is a new outcome, `refused`, shown in the app's words;
  - a failure of the server leaves the action pending, to be sent again on the next connection.
  - a server older than the client, with no `apps`, leaves the action and what follows it pending until a later connection, as after an upgrade. The client still connects and syncs: it asks for `apps` without waiting for the answer.
- **The account has calls for Chat's message actions, and one general call, `act`, for any action.** The general call serves channels and direct conversations now, and the other apps later. Reading back, `load_older`, needs the device to be online.

## Why

- **The type sets the window, and the app owns the type.** A window is about how the type is used, which the app knows. A 200-message window covers about a week of a busy small-team channel, and the messages a person scrolls back through without waiting.
- **Unwindowed events and an unwindowed record of what the user may hold** keep two promises of 5.6, whatever the client has read back: what the client holds is current, and what the user lost is deleted. Windowing only what is sent, never what is checked, makes windows a matter of size, not of security.
- **The resync count** closes the one race that could leave something the user lost on the device: a page in flight when access changed.
- **Ordering actions with mutations, in one outbox,** means a person offline can create a channel, post in it and react, and it all arrives in the order they did it.

## Consequences

- **Spec:** 5.6 gains windows, reading back, and the unwindowed record of what a client may hold. 5.7 gains actions in the outbox and the `refused` outcome. 9.2 gains the `conversation` and `thread` live queries.
- **Model:** the `window` and `navigation` capabilities. Chat's channel and direct types set a window of 200, and its message type leaves the tree.
- **Store:** windowed `visible` and unwindowed `viewable_in`, `children_before`, `below_all`, `annotations_on_all` and `head`, with an index for each.
- **Proto, additive:**
  - `objects.list` gains `older`, `before`, `deep` and `withAnnotations`, and returns annotations;
  - a done action's `Outcome` gains `seq`.
- **Events:** the subscriber tracks what a client may hold and windows only what it sends.
- **Client:**
  - an `act` operation in the outbox, with the `acted` and `refused` outcomes;
  - `conversation` and `thread` live queries;
  - Chat's calls, and reading back, with its record in the local store's fifth migration;
  - Tauri commands, and the bridge regenerated.
- **Tests:**
  - windows, notified messages, the navigation tree and reading back, on PostgreSQL;
  - windowed gains and complete losses, in the subscriber;
  - reading back over RPC, with a done action's sequence number;
  - the client's views, pending actions, ordering and read-back pages, in the client core.
