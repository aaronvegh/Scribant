# 0145: Reading something reads its notifications

- **Date:** 2026-12-01
- **Status:** Decided. Aaron found the app's badge only ever growing, and chose that seeing what a notification is about marks it read. Claude chose how to build it, which Aaron delegates.
- **Spec sections:** 8.6, 8.2, 8.3
- **Builds on:** [0033](0033-notifications.md), [0048](0048-os-notifications.md), [0057](0057-chats-list-and-read-marks.md), [0088](0088-thread-replies-read-in-their-thread.md), [0144](0144-push-in-the-app.md)

## Question

The badge on the Mac's Dock and on the phone counts the person's unread notifications in every org (0048, 0144). The only way to mark a notification read was to click its alert, or to open the thread a reply was in (0088). Reading the direct message, the mention or the mail a notification was about left it unread. So once push worked, Aaron's badge stood at 12 and only rose, with nothing he could do to bring it down.

Three ways out were put to him:

1. Seeing what a notification is about marks it read.
2. The badge counts unread conversations and mail instead of notifications.
3. A list of notifications with "Mark all read".

## Decision

Aaron chose the first. A notification is read once the person has seen what it is about, on any of their devices, as Slack and Mail behave. The badge falls as they catch up. Clicking or touching an alert still marks it read.

- **Chat.** Moving a conversation's read mark through a message marks read the person's notifications on its messages up to the mark. Moving the mark back leaves them read. A reply is still read in its thread, not by the mark (0088).
- **Mail.** Marking an item read, as opening it does, marks read the notifications about it. Marking it unread again leaves them read.
- **Docs and Files.** A document or file open while the person looks marks read the notifications about it and about everything under it, such as its comments.
- **Issues.** An issue open while the person looks marks read the notifications about it and its comments, again as it changes.

The person is looking when the window is shown and has focus, as for an open thread (0088).

- **What was seen before.** Reading marks a notification as it happens, which leaves those about what was read before it did, or on a device that did not yet, unread for good: after the first build with this rule, Aaron's badge still read 12, about things he had read. So whenever an account's unread notifications change, the app also marks read those about what the person has already seen: a conversation's message at or before their read mark, mail they have read or wrote. (Added 2026-12-01.)
- **What was deleted.** A notification about something since deleted has nothing left to see, and the server refuses any mark on what is not live. The first rule above marked such notifications read: on Aaron's phone each mark was refused, which left the notification unread, so the app marked it again whenever the notifications changed, and the refused changes climbed past 400. So a notification about what is not live is neither shown nor counted, by the app or by the server's count for the push badge, and it counts again if what it is about is restored from the Trash. The app also marks each seen notification only once a run, so a refused mark is never sent again in a loop. (Added 2026-12-02.)

## How it is built

The client core does it, so the app, the CLI and its MCP tools behave alike, and the count falls at once, before the server answers. `Account::mark_read` and `Account::mark_mail_read` mark the notifications as they record what was read. The Docs and Issues apps call `read_notifications_under` for what is open, and the app calls `read_seen_notifications` as an account's notifications change. Each mark is the existing notification annotation, sent through the outbox and synced to the person's other devices, which update their badges in turn. Nothing changes on the server.

## Why

- **Read where the person reads.** A notification says that something needs them. Once they have read it, it does not, wherever they read it.
- **In the client core,** beside the read marks it follows, rather than in the store: the notification is the person's own annotation, which the client already marks for an alert and a thread, and every client goes through the core.
- **A mark moved back leaves notifications read.** "Mark unread" says "come back to this", which the conversation's unread count shows; it is not a new alert.

## Consequences

- The integration tests check it against a real server: reading through a mention reads its notification on both of Bob's devices, and reading a mail reads the mail's.
- A notification about something the person never opens stays unread until they click its alert. A list to clear them could come later, if that proves too little.
