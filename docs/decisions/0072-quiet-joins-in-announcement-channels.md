# 0072: Readers join announcement channels quietly

- **Date:** 2026-11-17
- **Status:** Decided. Claude made the choice, which Aaron delegates.
- **Spec sections:** 8.2

## Question

The fixture org (decision 0071) has a #releases announcement channel, and its first run found a bug: people who could only read #releases could not join it.

- `channel.join` posts a "joined" notice in the channel, and Chat posts a notice as the person acting.
- A reader of an announcement channel may not post there, so the store refused the notice.
- The refusal failed the whole join. `channel.leave` had the same problem, with its "left" notice.

Spec 8.2 lists "joined" among the system notices, but it does not say what happens where the person may not post.

## Decision

- **A notice is posted as the person, so only where they may post.** Where they may not, as a reader of an announcement channel, they join and leave quietly.
- Everything else about joining is unchanged. The channel goes in their list, and it notifies them as they choose.
- Posters, and the channel's managers, still post a "joined" or "left" notice.

## Why

- **Joining must work for readers.** Reading is the reason an announcement channel exists, so a reader must be able to join one.
- **A quiet join fits the channel.** An announcement channel is for posts from a few people. A line for each of many readers joining would bury them.
- **The notice stays honest.** Posting it under some other identity, or past the store's check, would give Chat a power beyond the person's own. Spec 8.2 rules that out: Chat acts only as the person.

## Consequences

- **Chat:** `join` and `leave` check `create_child` on the channel before they post a notice.
- **Test:** `announcement_channels_name_their_posters` in the plugin host's `chat.rs`. A reader joins and leaves, and no notice is posted.
