# 0182: A change wakes only the live queries that read what it touched

- **Date:** 2026-12-17
- **Status:** Decided by Claude, as delegated: an engineering choice in the plan's stabilisation step 2 ([0173](0173-stabilisation-and-a-lighter-process.md))
- **Spec sections:** 9.2, 9.4
- **Builds on:** [0043](0043-live-queries.md), [0089](0089-measuring-the-performance-budgets.md)

## Question

A live query reruns when a topic it reads changes (0043). Objects were one topic, so any change to any object reran every query a screen watched. On the large org (`scribant measure`, half a year, Claude in every team), the queries the five apps watch took 352 ms together. Every message that arrived held the core that long, and a draft saved while typing did the same. Which queries should a change wake?

## Decision

**Only those that read what it touched.** A change to objects or the outbox carries what it touched:
- its **areas**: Chat, Mail, Issues, Docs, Files, Notifications, or Other, by the `coldline.<app>` name of each type and annotation kind, or by the app of an action;
- the **objects** it changed, annotated or named, each with every container above it.

Each query reads a set of areas. A conversation, and its pins, also need the change to be inside them. A change the client cannot place, such as a space, the org root, an unknown type, a resync or a gained object, is Other or everything, and wakes every query, as before.

These are placed:
- events from the server, read before they are applied, since a cleared annotation is known only by its id;
- a change the user makes;
- the outbox's answers;
- changes made final.

What each query reads was audited query by query. The audit also found queries that read the uploads table, which uploads now wake. A mail conversation and drafts also read the directory, which now wakes them.

## Consequences

- A message arriving in a channel reruns that channel, Chat's list, Home, the notifications and any open thread. On the large org that is about 120 ms rather than 352, or 200 with the channel's pins open.
- A query that reads something new must say so in `LiveQuery::affected`, or its screen will not follow that change. The test `a_change_wakes_only_the_queries_that_read_what_it_touched` holds the table.
- Home reads every app, so it still reruns on most changes. So the queries it and Chat run were made cheap to rerun:
  - Chat's list keeps each conversation, and reads again only those that triggers number as changed (migration 21).
  - Docs keeps its objects until a count kept by triggers moves (migration 22), as Issues already did.
  - Pins are found from an index of annotations by kind and object (migration 23).
  - Threads read only their replies' authors and times.
  - The store keeps 32 MB of decrypted pages, not 2.
- On the large org, one change with every app open now costs 19 ms rather than 352, and a message arriving in the open channel about 8.
- A direct conversation that moved (0181) is touched by its first id too, so a screen still watching that id follows it.
