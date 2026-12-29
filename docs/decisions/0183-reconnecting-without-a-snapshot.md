# 0183: Reconnecting without a snapshot

- **Date:** 2026-12-17
- **Status:** Decided by Claude, as delegated: the plan's stabilisation step 3, "reconnecting without being sent everything again" ([0173](0173-stabilisation-and-a-lighter-process.md))
- **Spec sections:** 5.6
- **Builds on:** [0009](0009-events-and-audit.md), [0166](0166-access-worked-out-where-it-changed.md), [0168](0168-each-change-wakes-only-those-it-concerns.md)

## Question

A client that reconnects sends its cursor. If access may have changed anywhere in the org since then, the server sends a snapshot of every scope, because it cannot know what the client still holds (0009).

Access changes often. Every mail item grants its recipients, a file attached in a conversation grants its readers, and a direct conversation grants its people. In the team fixture's last 30 days, 650 of 6,882 events changed access. Every one named its grantees, and none reached the whole org. Measured against that history, a client reconnecting after 10 minutes got a snapshot 12% of the time, after an hour 45%, and after a night 92%. On a local copy of the fixture (`scribant measure --sync`), a reconnect with nothing to send took 145 ms; one after a single access change took 2.0 s and sent 1,625 objects. The large org's device holds about twenty times as much. How can a reconnect send only what changed?

## Decision

**A reconnect sends a snapshot only when access may have changed anywhere**: a change that reaches the whole org, a lapsed grant of the user's, or more than 1,000 changed objects since the cursor.

**A change that names its grantees concerns only them.** If the user and their groups are not among them, it is replayed like any other event, as it is for a client that stayed connected (0168).

**Elsewhere, the server asks the client.** Where access may have changed for the user only at some objects, the server calls `SyncListener.held` with those objects. The client answers with every object it holds at or below them, each with its ancestors. The server takes that as what the client holds there, and what the user can view now as what it holds elsewhere. Then it replays the events after the cursor. Their access changes work out what the client gained and lost, only where they reached (0166), as for a client that stayed connected.

- **The answer is awaited with no transaction open.** Afterwards the server checks the cursor again. If access changed somewhere else meanwhile, it sends a snapshot.
- **A client that cannot answer**, from before this decision, gets a snapshot, as before.
- **A batch's gains and losses come before its events.** The subscriber now works them out before delivering any of the batch's events, not at the first event that changed access. An event earlier in the batch carries its object as it is now. Delivered first, it made an object the change had just made viewable count as held, so the client was never told it gained it and never fetched its annotations. The new property test found this on reconnecting. It could also happen to a connected client whose batch held both events.

## Why

- **The client knows what it holds; the server does not.** Asking only where access changed keeps the question small, and it is asked only when something concerns the user.
- **It reuses what the connected path already does.** Gains, losses and moves are worked out by the same narrowed recompute (0166), so the rules are the same either way.
- **Nothing is sent that the user may not see.** Gains come from what the user can view now. Losses come from what the client said it holds. The server never names an object to a client that did not already have it.

## What it changed

On the same local copy, a reconnect after an access change takes about 200 ms, with no snapshot, where it took 2.0 s; one with nothing to send still takes about 150 ms. A space shared with the user while away arrives as a gain.

The events crate's random histories now include clients that go away and come back. A second property test keeps one client away through changes that take access away, and checks after it catches up that it holds exactly what it may see, with their annotations. With the client's answer ignored, that test fails.

## Consequences

- `scribant-store`: `CursorCheck::Regions`, from `Reader::check_cursor`, lists the objects where access may have changed for the user.
- `scribant-events`: `Delivery::Held` asks the client, through `HeldReply`. Each batch's gains and losses come before its events.
- `scribant-proto`: `SyncListener.held` and `HeldObject`. The method is new, so older clients answer that it is unimplemented, and get a snapshot.
- `scribant-client-core`: `LocalStore::held_within` answers it.
- `scribant measure --sync` times one reconnect and says whether it was a snapshot.
- Not changed: a reconnect still works out everything the user can view, for what it holds elsewhere. On the large org a reconnect with nothing to send takes about 2.4 s, against 145 ms on the fixture. That is the next cost to look at.
- Spec 5.6 says so. The server changes, so our instance needs the new image once this is merged.
