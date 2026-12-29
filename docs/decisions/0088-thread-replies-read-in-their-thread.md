# 0088: Replies about you are read by opening their thread

- **Date:** 2026-11-19
- **Status:** Decided. Aaron found mentions in Chat that nothing could clear, and chose that opening the thread reads them. Claude chose how to build it, which Aaron delegates.
- **Spec sections:** 8.2

## Question

Decision 0057 counts a conversation's mentions as the person's unread notifications on its messages, and on the replies under them, after the conversation's read mark. Reading the conversation moves the mark, which clears them.

The read mark only moves through the conversation's own messages, though. A reply posted after the conversation's newest message is always after the mark. So a reply that notified the person, such as one in a thread they started, stayed a mention for good. Aaron saw Mentions 2 with Unread 0 in a channel he had read, and nothing he did cleared it.

Should arriving in the conversation clear those, or opening the thread?

## Decision

- **Opening the thread reads the replies in it that are about the person.** While the thread is open and the window is in front, their notifications on it and its replies are marked read, including on replies that arrive while it is open.
- **A thread holding such replies says so.** Beside a message's replies, a count in the accent colour says how many mentions the thread holds, by the rule the conversation's mentions are counted by.
- **Arriving in the conversation still clears the mentions on its own messages,** through the read mark, as before.
- **The counts fall as soon as the person reads,** before the server answers: the list and the thread count show the person's notifications marked read here and not yet final.

## Why

- **Nothing is called read that the person has not seen.** A conversation only shows a thread's reply count, so arriving in it does not show the replies.
- **The notification is the right thing to mark.** A reply is about the person because the store notified them of it. Marking that notification read also clears it from Home and on their other devices, with no new annotation kind.

## Consequences

- **Client core:**
  - `read_notifications_under` marks read the person's notifications on an object and everything under it.
  - The bridge gains `readNotificationsUnder`.
  - `MessageView.thread_mentions` counts a thread's replies that are mentions.
  - The conversation list and the thread count both read the person's notifications with their changes not yet final.
- **App:**
  - Chat's thread pane calls `readNotificationsUnder` while it is shown and the window is in front.
  - A message's replies line shows the count.
- **Tests:**
  - A unit test covers the counts, and their falling as soon as the person reads.
  - The two-device conversations test covers a reply in Bob's thread, against a real server: it is a mention on both devices, and opening the thread on one reads it on both.
  - The story `Chat/Message › RepliesForYou` covers the count on a message's replies.
- Spec 8.2 records it. Decision 0057 points here.
