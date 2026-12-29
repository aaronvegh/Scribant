# 0166: Access worked out again only where it changed, and the statement planned once

- **Date:** 2026-12-05
- **Status:** Decided by Claude, as delegated: how the server keeps its subscribers' access up to date. Found while starting Phase 4's step 4, the large fixture org.
- **Spec sections:** 5.6, 9.4
- **Builds on:** [0009](0009-events-and-audit.md), [0054](0054-message-windows-and-queued-actions.md), [0062](0062-private-channel-membership.md), [0068](0068-mail-in-the-client.md)

## Question

Step 4 builds an org at the scale of spec 9.4's budgets: hundreds of people, hundreds of thousands of messages and mail items, years of history. Before scaling it up, Claude timed today's fixture, `scribant fixtures --scale team`: about 15 people and 4,280 changes over three months.

It got slower as the org grew. Its first 500 changes took 1½ minutes; later ones took 10 to 16 minutes each, and after 77 minutes it had reached 3,500. PostgreSQL used about eleven cores throughout, on one statement: the one that works out which objects a subscriber may hold in its scopes, a dozen at a time, each taking 2 to 4 seconds.

The cause is in the server, not the fixture. After any event that may change who can see what, each connected subscriber worked out again everything its user may view in every scope it holds, then compared that with what its client holds (spec 5.6, "Access changes"). Such events are common: a mail item carries a grant for each recipient, and every member's device keeps the Mail container in sync. So each mail sent made every connected subscriber read everything it could see, at a cost of the people connected times the size of the org. A real org of the size step 4 builds would be slowed down the same way. What should the server do instead?

The statement itself was also slow for the size of the org. On the fixture's 3,368 objects, worked out in full for one person, it took 784 ms. PostgreSQL inlined its two helper queries: where each window starts (0054), and the person's notifications, which stay in the snapshot however old. It ran each again for every candidate row: here 1,570 times for the windows, each going through every child of the container and checking its access, 307,000 lookups in all. So its cost grew as the rows times the children of their container.

## Decision

**An access change is worked out again only where it reaches.** Each event says how far it may change access (`Reach`): not at all, the object and everything below it, or anywhere in the org.

- **A change to one subtree,** such as a grant or revocation, a move, an inheritance switch, a new object with grants of its own or a mail item with its recipients: each subscriber works out again only the changed objects and what is below them. It also checks what its client holds that was last seen there, by id, since it may have moved since. What the client holds anywhere else stays as it is.
- **A change that may reach anywhere,** such as a group's members, a role's verbs, a disabled user or a plugin's roles, and a lapsed grant, which has no event: the subscriber works out everything again, as before.
- **One batch, one recompute,** as before: every subtree reached by the batch's events is worked out in one go, at the moment the reader sees.
- **What the client is told is unchanged:** the same objects gained, the same lost, and the same objects that only moved out of the scopes. Windows apply as before (0054): the narrowed statement is the whole one with one more condition, so a gained object is sent only if a snapshot would hold it.

**The helper queries are worked out once.** Both are `MATERIALIZED`, so each window's start and the person's notifications are found once for the statement, not once for each row. On the same data and the same person it takes 28 ms, and returns the same rows.

## Why

- **It is what `Reach` already says.** `Subtree` was defined as "may change access to the object and everything below it". Nothing outside that subtree can have changed, so working it out again only re-reads what is known.
- **The cost follows the change, not the org.** A mail item now costs each subscriber a look at one item, not at everything they can see.
- **`MATERIALIZED` changes the plan, not the answer.** The helper queries refer to nothing in the outer row, so working each out once gives the same result. The rows returned on the fixture's data were compared and are identical.
- **It is checked against the same oracle.** The Phase 0 property test runs random histories of creates, moves, trash, grants, revocations, inheritance switches, group changes, disabled users, transfers, reconnections and scope changes. After every step each client must hold exactly what its user may view, object by object. It passes 640 histories with these changes, as it passed with the whole recompute.

## What it changed

The same fixture, on the same Mac, from its first change to its last step:

| | Before | Narrowed only | Both |
| --- | --- | --- | --- |
| 500 changes, early on | 88 s | 64 s | 64 s |
| 500 changes, late on | 905 to 990 s | 128 to 180 s | 70 to 74 s |
| All 4,280 changes and the finishing steps | not done after 77 minutes | 42 minutes | 11 minutes |

With both, each 500 changes takes about as long late in the history as early on, and PostgreSQL uses less than two cores where it used eleven. The finishing steps revoke devices, which reaches the whole org: narrowed only, they took 28 minutes of full recomputes; with the statement planned once, under two.

## Consequences

- `scribant-store`: the statement's helper queries are `MATERIALIZED`; `Reader::visible_within` and `Reader::viewable_within`, the same statements narrowed to some objects and what is below them.
- `scribant-events`: the subscriber collects the subtrees a batch's access changes reach and recomputes only those, unless one of them reaches the org or a grant has lapsed.
- Spec 5.6 says so.
- The server changes, so our instance needs the new image once this is merged.
