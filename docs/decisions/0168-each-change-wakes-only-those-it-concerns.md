# 0168: Each change wakes only the subscribers it may concern

- **Date:** 2026-12-07
- **Status:** Decided by Claude, as delegated: how the server hands each change to its subscribers. Aaron chose to fix the server before building the large org on our instance, and to wake only those a change concerns. Found while building Phase 4's step 4, the large fixture org.
- **Spec sections:** 5.6, 6.4, 9.4
- **Builds on:** [0009](0009-events-and-audit.md), [0028](0028-annotations.md), [0030](0030-implicit-grants.md), [0166](0166-access-worked-out-where-it-changed.md), [0167](0167-the-large-fixture-org.md)

## Question

Step 4's large org has 16 teams under one org, with about 210 devices connected throughout while the fixture plays its history (0167). Our instance's first build of it failed, so Claude built it on the Mac, seven days of history at a time, and watched where the time went.

It slowed down as it went. With 16 teams, each day of history took longer than the one before: 8, 10, 16 and then 23 minutes, after which changes waited so long that a download ticket lapsed. On the box, two years of it would never finish. A real org of that size, with that many people connected, would be slowed down the same way.

Each change committed woke every connected subscriber in the org, and each opened a transaction of its own to read the new events. Five things then cost each of them far more than the change itself:

1. **The directory.** A subscriber read its user's whole directory again (people, groups, mailboxes, navigation and Home) after any change to a container, an annotation on one included, such as a read mark on a channel.
2. **The windows and notifications.** The statement narrowed to a changed subtree (0166) still found where every window in the scopes starts, and every notification the user holds, before narrowing.
3. **Access changes that reach only some people.** A mail item grants each recipient, and an issue its assignee (0030). Each is an access change of subtree reach, and every device subscribes to the org root, so every subscriber worked out its access again there: 94 times for each change, on average, at 17 ms each. In a week of history that one statement took 5⅓ hours of database time.
4. **App calls.** Each call an app made to the platform (4.13) read the caller's whole directory, to learn their org roles.
5. **The types.** Each transaction parsed the built-in type manifest again.

What should the server do instead?

## Decision

**The hub reads each event's head once for the org.** A head is what a subscriber needs to tell whether the event may concern it, without a transaction of its own: its reach, its object and where that is now, the person or group it changed, whether it is about an annotation and whose, whether its object is a navigation container or a mailbox, the object's owner, and its grantees, below. One task per org reads the heads as events arrive and keeps the last 512. Each subscriber looks through the heads after its cursor. If none may concern it, it moves its cursor past them and tells the client so, with no events. Otherwise it reads the events as before. A subscriber that has fallen behind the heads kept reads the events, as before. Heads are never sent to a client.

**A change of access names whom it reaches, when that is only some principals.** An event records its **grantees** when it changed only the grants some principals hold on its object: a granting field written (0030), or the grants an attachment gives (0076). Those principals, and nobody else, can now view more or less there; everyone else can view what they could before. Every other change of access names nobody, and may reach anyone, as before. A subscriber works out its user's access again for such a change only if its user or one of their groups is among the grantees.

**Past access, a change concerns a subscriber only if its user could see it.** A change that alters nobody's access but its grantees' leaves its object's viewers as they were: viewing comes from the grants at the object's boundary, which a new object without grants of its own shares with its container, and from the owner field (4.14, 4.12). So the subscriber is told of it only if its client holds the object, or holds its container, or its user owns the object. A change to a person, group or role, to a mailbox or to a navigation container still concerns every subscriber, as the directory may change.

**The directory is read again only when it may change.** That is after a change to a person, group or org role; a change that may alter access anywhere; a change to a mailbox; or a change to a navigation container that the user can view now, or could when the directory was last sent. An annotation leaves its object as it was, so never.

**The narrowed statement narrows its windows and notifications too.** Below a changed subtree, an object can be cut only by a window it is below, and kept only for a notification on it or below it. So only those windows and notifications are found.

**App calls read only what they need.** Platform calls read the caller's org roles alone, and the people, groups, mailboxes and Home each from their own reads, not the whole directory.

**The built-in types are parsed once per process.**

## Why

- **The cost follows the change, not the org.** A message in a channel now costs a subscriber that cannot see it a look at a few heads in memory, not a transaction, a directory and a recompute.
- **What a client is told is unchanged.** A subscriber that skips heads has nothing to send for them: no event it may see, no access gained or lost, no directory changed. The Phase 0 property test, which checks after every step that each client holds exactly what its user may view, now also writes and rewrites a note's granting field. It passes 96 random histories. With either new skip broken on purpose, it fails.
- **Grantees are exact, not guessed.** They are the principals whose rows the write added, removed or changed, taken from the same comparison that decides whether access changed at all. A grant, a revocation, a move, an inheritance switch or a transfer names nobody, so every subscriber still checks it. Grantees stay in the server, like the grants themselves.

## What it changed

Seven days of the large org's history, 16 teams, on the same Mac:

| | Day 2 | Day 3 | Day 4 | Day 5 |
| --- | --- | --- | --- | --- |
| Before | 8 min | 10 min | 16 min | 23 min, then a lapsed ticket |
| Heads, directory, windows, app calls | 5 min | 5 min | 6.8 min | 18 min |
| All, with grantees | 4 min | 3.4 min | 4.3 min | 5.3 min |

With all of it, the week took 23 minutes, and each day ran at 550 to 680 changes a minute, about as fast late on as early. The narrowed statement fell from 5⅓ hours of database time to 11 minutes.

## Consequences

- `scribant-store`: events have a `grantees` column, written for granting fields and attachment access. `Store::event_heads` and `Store::event_seq` read heads for the hub. The narrowed statement narrows its windows and notifications. `Store::my_org_roles`, `Store::people_and_groups` and `Store::home` serve app calls, and `Reader::principals` the subscribers.
- `scribant-events`: the hub keeps each org's recent heads and wakes subscribers with them. A subscriber skips what cannot concern it, reads the directory only when it may have changed, and works out access only for changes that reach its user.
- `scribant-plugin-host`: app calls use the narrower reads.
- `scribant-model`: the built-in registry is parsed once.
- Spec 5.6 and 6.4 say so.
- The server changes, so our instance needs the new image once this is merged.
