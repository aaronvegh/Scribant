# 0061: All Members, open spaces, and the org's home

- **Date:** 2026-11-16
- **Status:** Decided. Aaron chose the product questions: every org has #home in an open space named for the org; everyone is in #home and nobody leaves it; everyone posts there; orgs that exist get it on the next server start; All Members holds Contributor on open spaces. Claude made the technical choices.
- **Spec sections:** 4.8, 8.2

## Question

Trying Chat in the app, Aaron found a new org had no spaces, so no channel could be made: "There is no space you can make a channel in." Looking into it found three gaps:

- **Open spaces did not work.** Spec 8.2 said anyone in the org can join an open space "because the All Members group holds Viewer". No such group existed. An open space reached only the person who made it, the same as a restricted one.
- **Viewer was the wrong role.** Open channels inherit the space's grants. With Viewer, a member who joined an open channel still could not post in it, and Chat would show it as read-only.
- **No space could be made from the app.** The client core could make one, and the policy lets every member by default, but Chat had no way to ask.

Aaron also asked that every org start with a default channel, "Home".

## Decision

### All Members

- **Every org has an All Members group** (spec 4.8). It is a group like any other in grants, principal sets and every query that follows group membership. Only its membership is special:
  - every user of the org is in it, put there as they are added;
  - nobody adds to it or removes from it, an Owner included (`StoreError::AllMembers`);
  - a disabled user stays in it, and being disabled, can do nothing (spec 10.3).
- **It is made the first time it is needed,** under the org's write lock, as the Direct container is (decision 0052): when the org is made, as a user is added, or as an open space is made. An org made before it gets it the same way, with every user in it.
- **It is marked** with `principals.everyone`, one per org. The directory shows the flag, so the app can tell it apart.

### Open and restricted spaces

- **An open space** is one made in the org root that inherits. As it is made, All Members gets **Contributor** on it, not Viewer: anyone in the org can read it, join its open channels and post in them. Private and announcement channels keep their own rules (decision 0052). The space's Managers still run it.
- **The grant is not told to anyone** as a share. Everyone in the org would otherwise be notified of every new space.
- **A restricted space** gets no such grant, and reaches only its own grants.
- **Spaces made before the group** get the grant when the group is made: every space in the root that inherits, which is what an open space meant before.

### The org's home

- **Every org has a home:** an open space named for the org, holding **#home**, an open channel.
- **The server makes it at start,** for every org it serves, before anyone connects:
  - it acts as the org's longest-standing active Owner, and makes the channel through Chat, as anyone would;
  - the store keeps the two ids first (`orgs.home_space`, `orgs.home_channel`), then the server makes whichever of the two does not exist yet, with those ids. A start cut short finishes the same home the next time;
  - a new org gets its home the same way, on the server's first start after setup. An org made by `coldline setup` while the server is running gets it at its first enrolment instead, which makes the home and joins everyone. *Added 2026-11-17: on our own instance, the org was set up while the server ran, and had no #home until a restart.*
- **Everyone is in #home:**
  - at start, the server joins every active member who has not joined, through Chat's `channel.join`;
  - someone who enrols later is joined as their first device enrols. A failure there is logged, does not undo the enrolment, and the next start joins them.
- **It stays:**
  - Chat refuses `channel.leave` and `channel.archive` on #home;
  - the store refuses to trash, move or close (stop inheritance on) the space or the channel, and to move #home to another lifecycle state (`StoreError::Home`).

  Its name, topic and description can still be changed.
- **The directory names the home** once both exist. The SDK has `directory().home()`, and the app reads `DirectoryView.home`.

### In the app

- **New space…** in the New channel sheet makes a space: a name, a description, and open (the default) or restricted. The new space is then chosen for the channel. With no space yet, the sheet says what a space is and offers New space.
- **Chat opens #home** when the person has opened nothing else.
- **The details sheet of #home** says that everyone is in it, and offers neither Leave nor Archive.
- **New channels and direct conversations take their id from the core** (`newId`), a `UUIDv7`. The app used `crypto.randomUUID()`, a version 4 UUID, which the store refuses from a client (decision 0010), so every new channel or direct conversation from the app would have been refused. This is fixed here.

## Why

- **A real group, kept by the store,** rather than a rule in `coldline-authz` that every member may see open spaces. Every check, query, index and notification that follows group membership then follows it without change, the reference model included. It can also be granted on anything else, such as a document for everyone.
- **Contributor, not Viewer,** because posting in an open channel is the point of one. Viewer would have made every open channel read-only to everyone but its creator.
- **The home made by the server through Chat,** not by setup in the store, because only Chat writes Chat's types (decision 0052). Doing it at start, rather than in setup, also brings orgs that already exist the same home.
- **Ids kept before the objects are made,** so that making the home twice is impossible, even if a start is cut short between the space and the channel.
- **An active Owner** acts, rather than a system principal, because every write in the store has an actor who may make it. An org with no active Owner gets no home until it has one; this is logged.

## Consequences

- **Store:**
  - migration `20261128000001_all_members_and_home.sql`;
  - `everyone.rs` (All Members, open spaces) and `home.rs` (the home's ids, its guard);
  - `Store::reserve_home`, `Store::an_active_owner`;
  - `Directory.home` and `GroupEntry.everyone`.
- **Tests:**
  - the store's reference-model property test now includes All Members as a principal that grants can name and whose membership cannot change;
  - the test worlds' spaces are restricted, so that each test's grants mean what they did;
  - `tests/everyone.rs` covers All Members, open and restricted spaces, an org made before the group, and the home's guard.
- **Server:** `home.rs`, run at start and at enrolment. `tests/home.rs` checks the home, everyone in it, someone enrolling later, a restart making nothing twice, and an org made while the server runs getting its home at its first enrolment.
- **SDK, plugin host and Chat:** `Directory::home`, `Group::everyone`; Chat refuses leaving or archiving #home, tested in `chat.rs`.
- **Protocol:** `Directory.homeSpace`, `homeChannel` and `Group.everyone`.
- **Client:** `DirectoryView.home`, `GroupView.everyone`, the `new_id` command.
- **UI:** New space in the New channel sheet; #home's details sheet; with stories.
