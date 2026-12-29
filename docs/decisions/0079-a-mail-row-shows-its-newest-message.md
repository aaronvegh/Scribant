# 0079: A mail row shows its conversation's newest message

- **Date:** 2026-11-18
- **Status:** Decided. Aaron reported that a row's preview did not show the newest message in its conversation; Claude made the technical choices, which Aaron delegates.
- **Spec sections:** 8.3
- **Changes:** [0069](0069-the-mail-ui.md)

## Question

Decision 0069 showed each conversation in a list by its newest item *in that list*. A conversation reaches a list through some of its items. Its newer items may be elsewhere:

- the person's own replies, which are in Sent;
- replies to a role mailbox, which are in that mailbox's lists;
- items the person filed elsewhere.

The row then showed an older message's sender, text and time, while opening it showed a newer message at the foot. Aaron saw this with a reply sent "To Leadership".

## Decision

- **Outside Sent, a row shows its conversation's newest item** that the device holds, wherever that item is filed. This covers the sender, subject, start of the text, time, importance and response date. Mac mail shows a thread the same way.
  - The row's count is the number of items in the conversation, which is how many the conversation shows when opened.
  - The rows are in order of that newest item.
- **A row's marks stay those of its items in the list:** unread, starred, labels, claim, attachments, and changes not yet final. The unread filter and the sidebar's unread count then agree with the rows.
- **Sent still shows what was sent:** its newest item there, who it went to, and how many of the conversation's items are in Sent. A reply from someone else under "To: …" would read as something the person wrote.

## Why

- A preview that disagrees with what opens looks broken, and hides that someone wrote.
- Showing the newest item does not change which conversations are in a list. Membership is still decided by the list's own items.

## Consequences

- `coldline-client-core`'s `mail_list` builds each row from the whole conversation, outside Sent.
- `tests/mail.rs` checks the change: Bob's reply is in his Sent, yet his Inbox row shows it, with the count of both items. Ada's Sent shows only what she sent.
- Spec 8.3 records it.
