# 0064: When the shape of a held object changes, the device takes it again

- **Date:** 2026-11-17
- **Status:** Decided by Claude (delegated technical decision).
- **Spec sections:** 5.6, 5.11

## Question

At step 15, the Mac app on Aaron's own instance showed "Loading…" in Chat for ever. Once #50 made the error visible, it read: "local storage: missing field `inherits_capped`".

The client's store holds each object as the server sent it, as JSON. Decision 0052 added `inherits_capped` to the envelope. The app was enrolled by nightly.11, which predates that field, so every object it held lacks it. Later builds can't read those objects. The store's schema version was the same as the client's, so no migration noticed.

What should a client do with objects held in a shape it can no longer read?

## Decision

- **It forgets them and takes them again.** Migration 9 of the client store deletes every held object, and with them their ancestors, annotations, read-back history and verbs, which go by foreign key. It forgets the held scopes. It leaves the cursor, the directory, the account and the outbox as they are.
- At the next sign-in, the device holds no scopes, so it asks for the org root's scope once the directory names it, as a newly enrolled device does. The server sends the root's snapshot, and the device says it is live only once that snapshot is held (#52).
- **What the device has yet to send stays.** Changes not yet sent are in the outbox, not among the held objects, and are sent as before.
- **A field added to `Object` needs the same migration.** A unit test in the store lists the fields of a held object. Adding one fails the test, and its message says to add a migration that forgets what is held.

## Why

- **The server holds the truth** (spec 5.6). What a device holds is a copy it can always take again, so forgetting it loses nothing the device made.
- **A default for the missing field would be wrong.** An old client couldn't hold `inherits_capped`, so its copies don't say whether an announcement channel is capped. Reading them as uncapped would show the wrong thing until each object changed.
- **Taking everything again is rare and cheap.** It happens once per change to the envelope's fields, and a snapshot is how every device starts.

## Consequences

- The first sign-in after the update takes a fresh snapshot, so reading back past a window starts again, as after any resync.
- The account record and the directory are also held as JSON. Each field added to them since step 7 has a default, which is correct for those fields, so they need no migration.
