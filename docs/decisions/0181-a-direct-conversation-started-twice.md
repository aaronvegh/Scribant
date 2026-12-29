# 0181: A direct conversation started twice is one

- **Date:** 2026-12-16
- **Status:** Decided by Aaron, who chose this over a conversation id derived from its people.
- **Spec sections:** 8.2, 5.7
- **Builds on:** [0052](0052-chat-types-and-access.md), [0053](0053-chat-app-and-messaging.md), [0010](0010-protocol-and-sign-in.md)

## Question

One set of people has one direct conversation. A client starts one under an id it chooses (0010), and shows it at once. When the people already have one, made on another device or by another of them a moment before, the server's `direct.open` answers with that one, and trashes a newer one made at the same moment. The client went on posting to its own id, so what was written there was refused: the post was lost. What should the client do?

## Decision

**It follows the server's answer.** When `direct.open` answers with another conversation than the id chosen, the client core, in the same transaction that records the answer:

- moves what its outbox holds for the id chosen to theirs: posts, a star, a read mark, a draft;
- remembers the move, so a change queued later for the id chosen, and a live query that reads it, go to theirs;
- sends the rest of the batch again, read after the move.

Chat's list says where each moved id went (`moved`), so a window showing the id chosen, or waiting for it, shows theirs, with what was being written there.

A derived id, the same for the same people on every device, was dropped: the store takes only client-made UUIDv7s (0010), and a derived one would not be.

## Consequences

- The moves are kept in the client's database; they are few, and kept for good.
- A change names the id chosen only where it means it, since ids are UUIDv7s; the move rewrites each such change in the outbox.
- The fixture org no longer finds the conversation by its people; it takes it from the list, as the apps do.
