# 0032: Presence: in memory, per container, worked out again whenever access changes

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 5.8, 6.1, 8.2, 8.6

## Question

Phase 1 step 7 adds presence: online status and typing, held in memory, sent only to people who can view the conversation, and rate-limited (5.8). `@here` reads it (8.2). The test: presence never reaches someone without access, and a restarted node rebuilds it from live connections. The spec does not say:

- what online status relates to, since a person is not a container;
- what makes a session count as online, and what "idle" is, which notifications need (8.6: mobile is notified only after the desktop has been idle for 2 minutes);
- what access typing needs;
- how presence learns that access has changed, since it holds nothing in the database;
- where it lives among the crates.

## Decision

**Presence is per container.** A client watches the containers it shows (`Presence.watch`), and for each it is told everyone online who can view that container, and everyone typing there. Someone's online status is seen only through a container that both people can view, so presence reveals nothing the directory and the container's members would not.

- Watching needs `view` on the container, and a container the user cannot view is refused as not found (decision 0008). Only containers have presence. A session watches at most 256.
- A delivery is the container's whole presence: who is online, each marked active or idle, and who is typing, in id order. A slow client is sent the latest state when it is ready, not every change.
- When the watcher can no longer view the container, the watch ends (`ended`), and the client forgets what it was shown.

**Online means connected, from the app.** A session is online from the moment its client calls `Session.presence` until the connection ends, or the client drops the capability. The app calls it on every connection; the CLI and scripts never do, so they never show their user as online. A user is active while any of their sessions is active. The client says when the user goes idle (`setActive`); the threshold is the UI's to set (2 minutes, for 8.6).

**Typing needs the right to post.** A typing signal needs `createChild` on the container, and a watch on it. The server takes one signal per user per container every 3 seconds; one not renewed lapses after 6, and `typing(false)` withdraws it. Typing ends when the session that sent it leaves or stops watching, and when the user may no longer post. The client sends at most one signal every 3 seconds, however often the UI calls.

**Access is worked out again whenever it may have changed.** Each org's presence is one task. It holds which watched containers each online user can view and post in, read through `coldline-store` as that user, so `coldline-authz` decides as it does everywhere.

- It reads access again for everyone online whenever the org commits an event that may change access (one with `access` set: grants, inheritance, groups, a disabled user, moves, trash), and when an online user's grant lapses, which happens with no event.
- Content-only events, such as messages, cost one small query.
- If the store cannot be read, presence holds every change back until it can, rather than show something worked out from access that may be out of date.

**A restarted node rebuilds it from live connections.** Nothing is written down, so a restarted server knows nobody. Each client calls `Session.presence` again as it reconnects, sends whether it is idle, and watches again what the UI watches. Presence then shows exactly who is connected. The UI does nothing; the client core keeps what it watches across connections, and shows nothing while offline.

**`@here`:** `Presence::online_in(container)` returns the users online now who can view it, checked against the store at that moment. It needs `view` on the container. The mention itself comes with Chat (step 13).

**Where it lives.** In `coldline-events`, beside the event hub: presence is permission-filtered fan-out, which is that crate's job (6.1), and it follows the hub's wake-ups. Its core is a pure state machine, and the actor around it does the reads.

## What waits, and for what

- **Document cursors** (5.8) come with the Docs app, on the document's own session.
- **Presence across several server nodes** comes with running more than one node. Phase 1 runs one.
- **`@here` in a message** and its notification: steps 8 and 13.
- **Sending `idle` after 2 minutes without input** is the shell's work, in step 12.

## Why

- **Per container** follows the spec's rule that presence goes only to those who can view what it relates to. An org-wide online list would tell everyone who is around, including people who share nothing with them.
- **Connected from the app**, because a script's connection does not mean a person is there.
- **Working access out again on every change that may alter it**, because presence has no event log of its own, and caching access without following its changes is exactly the leak the test looks for. One query per event is small; recomputing only on access changes keeps it so.
- **Holding back on failure**, because showing stale presence is a leak, and missing a few seconds of typing is not.

## Consequences

- `coldline-events` gains `presence`: `Presence::join`, `Member::{watch, unwatch, typing, set_active, next}`, `Presence::online_in`, reached through `Hub::presence`.
- `coldline-store`'s reader gains `rooms`, which says what the user may do in each container they can view, and `access_changed_after`.
- The protocol gains `Session.presence @5`, the `Presence` and `PresenceListener` interfaces, and `PresenceEntry`.
- The client core gains `watch_presence`, `unwatch_presence`, `presence`, `set_active`, `typing` and `stop_typing`, and `Change::Presence`; the bridge gains the same commands.
- Tests:
  - a property test of the state machine against a reference model, for any history of sessions, watches, typing, time and access;
  - tests against the real store, of grants, groups, a disabled user and a lapsed grant;
  - a client test across a server restart.
