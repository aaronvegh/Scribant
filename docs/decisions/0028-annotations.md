# 0028: Annotations are rows beside objects, delivered as events on their object

- **Date:** 2026-11-14
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 4.4, 5.6, 5.7, 6.3, 8.1

## Question

Spec 8.1 calls for annotations: small records attached to an object, with no permissions of their own. Shared ones (reactions, pins, approval decisions) are seen by everyone who can view the object. Private ones (read position, saved items, reminders, mail folders and flags, drafts) are seen only by their owner. Phase 1 step 3 must decide:

- how they are stored: as rows beside objects with their own events, or as objects of hidden types (the plan's decisions table);
- who may set and clear them;
- how they sync, so that a private one never reaches another user's device and shared ones follow access changes;
- what happens when two changes meet.

## Decision

**Kinds are declared in manifests, beside types:**

```toml
[annotation."acme.reaction"]
shared = true            # seen by everyone who can view the object; false: by its holder only
per = "person"           # each person holds their own (the default); "object": one per object
keyed = true             # several per holder, told apart by a key such as an emoji
on = ["acme.message"]    # the types it may annotate; leave out for any type
verb = "comment"         # shared kinds only: the verb needed on the object to set it

[annotation."acme.reaction".fields]
note = { kind = "text", max = 100 }
```

- A kind's name is in its manifest's namespace, like a type's. A kind is registered once; registering it again with a different declaration is refused, so a changed kind needs a new name.
- A kind with one per object (`per = "object"`) must be shared and has no keys.
- A shared kind needs `comment` unless it names another verb. A custom verb needs `on`, and every type in `on` must declare it. A private kind names no verb.
- The value is a record checked against `fields` with the same rules as a body: at most 256 KiB, and a key is 1 to 64 characters without control characters. A reference in a value needs `view` on its target, as in a body (decision 0027).
- Built-in kinds come from `coldline_model::builtin::manifest()`; registered ones are in `annotation_kinds`.

**Storage is rows beside objects.** The `annotations` table holds one row per (org, object, kind, holder, key). Holder is null for a kind with one per object, and the uniqueness treats nulls as equal. Each row has an id, a version (1 when set, then one more each time it is set to a new value), the value, and who set it and when. Deleting an object deletes its annotations.

**Who may do what.** Everything follows from the object (`coldline_authz::annotations`):

| Action | Needs |
| --- | --- |
| See a shared annotation | `view` on the object |
| See a private annotation | `view` on the object, and being its holder |
| Set one's own | `view`, and for a shared kind its verb |
| Set one for a kind with one per object | its verb |
| Clear one's own | `view` |
| Clear someone else's shared one | `manage`, to moderate |
| Clear one for a kind with one per object | its verb |

A person sets only their own. Someone else's private annotation is answered as not found, never as forbidden, so that its existence is not revealed (decision 0008).

**Changes are events on the annotated object.**

- `annotation_set` and `annotation_cleared` are written to the event log with the object's id and path, and do not change the object's version. They change no one's access.
- An event about a private annotation names its holder in `events.private_to`. The feed gives it to that user alone; for anyone else it is filtered out like an event on an object they cannot view.
- The audit details hold the annotation's id, kind and holder, never its key or value, which may be content (decision 0009).

**Sync.**

- A snapshot of a scope carries the annotations the user may see on its objects. Each object is followed by its annotations, so a snapshot in several parts never has an annotation before its object.
- An event about an annotation carries the change (set, with the whole annotation, or cleared, with its id) instead of the object.
- When access is gained, the client fetches each gained object and then its annotations, with `Objects.annotations`. When access is lost, the client deletes the object and, with it, its annotations.
- The client applies a set annotation only if it holds the object and the version is newer. It keeps one annotation per (object, kind, holder, key), which deletes any older one with another id.

**Writes and conflicts.**

- `annotate` and `clearAnnotation` are mutations like the others, in the same batches and with the same results. `committed` also carries the annotation's id and version (0 when cleared).
- They have no base version: the last one set wins, as each annotation has one writer or is a simple flag. Setting the same value again changes nothing and writes no event. Clearing what is not there commits with no annotation.
- In the client's outbox an annotation change waits for earlier annotation changes on the same object, or for the object's creation. An edit of the object never waits for an annotation change and is never rebased by one, because an annotation's commit reports a version of the object the user has not seen.
- The client shows its pending annotation changes on top of what it holds until they are final. Whether a new one belongs to the user or to the object is read from an annotation of the same kind already held, then from the built-in kinds; otherwise it is the user's, the default. The server's copy replaces it once final.

## Why

- **Not objects of hidden types.** Objects carry grants, ownership, inheritance and their own access checks. Annotations must not have any of these. They would also need their own scopes, and the event filter would have to learn that some objects are private to one person. Rows beside objects reuse what exists: the object's access decides everything, and the feed already filters by object.
- **Events on the object** keep annotations in the org's one event order. A client therefore never sees a reaction before the message it is on, and catch-up, the cursor and resync work unchanged. A private annotation's event names its holder, so filtering is one comparison and needs no access check.
- **Last write wins** fits what annotations hold: one person's flag, read position or folder; a pin anyone with `edit` may move. A base version would turn two taps of a reaction on two devices into a conflict to resolve by hand.
- **Not found for someone else's private annotation** follows decision 0008: ids reveal nothing.
- **Kinds registered once** avoid migrating values. Annotations are small and live briefly, so a new name is cheap.

## Consequences

- **Tests:**
  - `crates/coldline-authz/tests/properties.rs` checks seeing, setting and clearing against the reference model for every role, holder and kind shape;
  - `crates/coldline-store/tests/annotations.rs` (real PostgreSQL) covers registering kinds, the rules above, versions, no-op sets, references in values, private events and cascading deletes;
  - `crates/coldline-events/tests/subscribers.rs`, the property test of delivery, now also sets and clears annotations, and checks after every step that no user's devices ever hold another user's private annotation, and that each holds exactly the annotations it should;
  - `crates/coldline-client-core/tests/annotations.rs` runs two users' devices against a real server: private ones stay private, shared ones follow a grant and its removal, refusals are shown, and offline changes are sent on reconnect;
  - unit tests of the client's store and outbox cover applying, replacing and cascading, and that annotation changes never rebase the object.
- **Fuzzing:** a `read_annotation` target for the protocol's annotation reader. The server connection target's seeds now set and clear annotations and fetch them.
- **The SDK** (step 4) exposes annotations to apps, and Chat (step 13) and Mail (step 16) declare their built-in kinds: reactions, pins, saved items, read positions, folders and flags.
- **The Tauri bridge** gets annotation commands with the client foundations (step 12), when the UI first needs them.
- **Notification preferences** (step 8) may be private annotations, as the plan suggests.
- **Personal export** (spec 11) includes the user's private annotations from the `annotations` table.
