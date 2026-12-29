# 0172: A snapshot comes newest first, and says how large it is

- **Date:** 2026-12-10
- **Status:** Decided by Aaron: a device getting the org shows its progress as a bar under the toolbar, with a line saying how much has come, while everything stays usable and fills in underneath. Decided by Claude, as delegated: the order of a snapshot, its size, and the directory sent first.
- **Spec sections:** 5.6, 9.4
- **Builds on:** [0028](0028-annotations.md), [0054](0054-message-windows-and-queued-actions.md), [0089](0089-measuring-the-performance-budgets.md)

## Question

A device that joins the large org, or one that must take its scopes again (5.6), showed a blank window for a long while: over a minute for the Owner's 50,000 objects. Several things happened in turn:

1. The server read the whole snapshot, which took 3 to 8 seconds, before it sent the directory or anything else.
2. It then sent the objects in id order, which is oldest first. The first parts held the org's setup and its oldest messages.
3. The device had no way to know how much was still to come.

Can the org fill in as it comes, with what matters first, and say how far it has got?

## Decision

**The directory goes first.** The server sends it as soon as it has read it, before it reads the snapshot. The org's name and people show at once.

**A snapshot comes in order:**
- each object after the objects it is in, so spaces, channels, mailboxes and lists come before what they hold;
- among objects as deep as each other, the newest first, so this week's messages and mail come before last year's.

The window of each container is unchanged (0054). The parts are split as before, and each annotation still follows its object (0028).

**Each part says how many objects the whole snapshot holds** (`total`). A server that does not say sends 0.

**The app shows a bar under the toolbar while a snapshot arrives**, with "Getting *org*… *n* of *total*", built in the app's next step. Lists fill in underneath as parts arrive, and the bar goes when the snapshot is in.

## Why

- **What a person looks for first comes first.** The sidebars are in the first part, and recent conversations come soon after, so the window is usable long before the oldest history arrives.
- **Order costs nothing.** The server already holds the whole snapshot before it sends it. Sorting it is a fraction of the time it takes to read.
- **A count, not a guess.** The server knows the size exactly, so the bar shows true progress rather than a spinner.
- **Old clients and servers still work together.** The new field is an addition: an old client ignores it, and a new client shows the bar without a count when it is 0.

## Consequences

- `scribant-proto`: `resync` has `total`.
- `scribant-server`: snapshots are ordered and carry their total. `scribant-events` sends the directory before it reads a snapshot.
- `scribant-client-core` and the app: the bar, in a change of their own, after its story is approved.
- Spec 5.6 says so.
- Still to do in step 5: a device that reconnects after any change of access in the org is sent everything again (5.6). This decision makes that faster to show, not rarer.
