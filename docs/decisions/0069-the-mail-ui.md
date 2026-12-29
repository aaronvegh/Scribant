# 0069: The Mail UI

- **Date:** 2026-11-17
- **Status:** Snooze and Discuss in Chat decided by Aaron on 2026-11-17. The rest decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 16, piece 5.
- **Spec sections:** 8.3

## Question

Piece 5 builds Mail's screen after `docs/design/mockups/focus-mail.png`, on the client core of decision 0068. The mockup also shows things this phase does not have. So this piece must settle:

- what of the mockup is built now;
- how the screen works in a wide and a narrow column;
- what "Waiting on me" and "Waiting on others" (spec 8.3) mean for a conversation;
- where Mail's settings are, and how a user sees their delegates;
- how a mail item is discussed in Chat.

## Decision

### What is built now, and what waits

| In the mockup | Now |
| --- | --- |
| Write; Inbox, Starred, Sent, Drafts, Archive; folders and labels | Built |
| Shared inboxes (role mailboxes), with unread counts | Built, with the mailboxes the user is a delegate for under "Delegated to you" |
| The list, with search and All / Unread / Needs reply | Built |
| The reading pane: Reply, Archive, the items, a reply at the foot | Built, with Reply all, Forward, Star, Mark unread, Move to and Labels in a menu |
| Snooze and the Snoozed list | **Left out (Aaron).** A later feature, in spec 8.3 |
| Discuss in Chat | **Built (Aaron):** see below |
| Outside badges and the gateway banner | Phase 3, with the SMTP gateway |
| Draft with assistant | Phase 2, with the assistant |
| Make a task | With Projects |

### The screen

- **Wide:** three panes: the mailboxes, the list, and the reading pane.
- **Narrow:** below 900 px, the mailboxes are the column title's panel, as Chat's conversations are. An open conversation takes the list's place, with Back.
- **The list:**
  - Each conversation shows its newest item in that list: the sender, or for Sent who it went to, the subject, the start of the text and the time.
    - Changed by [0079](0079-a-mail-row-shows-its-newest-message.md): outside Sent, a row shows its conversation's newest item, wherever it is filed.
  - A row is marked when it is unread, starred, important, waiting on a reply, awaiting the user's decision, claimed, or refused.
  - Changed by [0080](0080-mail-trash-and-acting-on-the-list.md): several rows can be chosen, with a right-click menu, the Delete key and dragging to the mailboxes' lists.
  - Search narrows the rows the device holds.
  - A mailbox not the user's own has a chooser for its other lists.
  - Show older mail reads back from the Mail container until the device holds all of it.
- **Reading:**
  - Opening a conversation marks what the user had not read as read.
  - Earlier items fold under "2 earlier messages", but not those still unread.
  - An item asking the user to approve or decline shows the two answers above the items.
  - In a role mailbox, a strip says who claimed the conversation, and lets the user claim it, let it go, or mark it done.
  - What the user sent says who has opened it.
- **Replying:**
  - The reply at the foot is kept as the conversation's draft as the person types, and follows them to their other devices. ⌘Enter sends it.
  - Reply, Reply all and Forward open the sheet for writing mail.
  - A subject gets "Re:" or "Fwd:" once, not again.
- **Writing:** a sheet with From (when the user has more than one mailbox), To, Cc and Bcc, the subject and the words. More options holds importance, a time to respond by, and asking for approval. Send's menu sends later, at Chat's presets or a chosen time.
  - What is written is kept as a draft as the person writes, so closing the sheet loses nothing. Discard drops it.
  - Changed by [0075](0075-mail-compose-windows.md): mail is written in a window of its own, and closing it asks Save Draft, Delete or Cancel.
  - Recipients are picked by name from the directory: people, groups and role mailboxes. Coldline has no addresses to type until the gateway.
  - New mail starts with the sending mailbox's signature. A template replaces the subject and words.

### Waiting on me, waiting on others

Spec 8.3 says mail asking for a response by a date stays in "Waiting on me" and "Waiting on others" until it is answered. The client core decides it for each conversation from all the items it holds, not only those in one list:

- The latest item asking for a response decides.
- If the mailbox sent it, the conversation is **waiting on others** until someone else writes in it.
- If it was addressed to the mailbox, or for the user's own mailbox to one of their plain groups, it is **waiting on the mailbox** until the mailbox writes in it.
- Mail that Mail sent by itself, such as an out-of-office reply, answers nothing.

The list's third filter is Needs reply: waiting on the user, or awaiting their decision. In Sent it is instead Waiting on others. A row shows the time asked for.

### Mail's settings

- **A sheet in Mail.** It is opened from the mailboxes, with a tab for each of these:
  - signatures (one for each mailbox the user sends from);
  - templates;
  - filing rules, each described in words;
  - out of office;
  - forwarding;
  - folders and labels;
  - delegates.
- **Not the Settings window.** Settings there are the device's, such as appearance and updates (decision 0047). These are the user's, need the directory's names, and are about Mail.
- **The directory shows the user their delegates.** A mailbox's audience is not listed as a group (decision 0065), so until now no client could see who a user's delegates are.
  - The directory's mailbox entry now has `delegates`. It is filled only for the reader's own mailbox, and is empty for every other. A delegate learns that they are one through `myGroups`, as before.
  - The protocol's `Directory.Mailbox` gains `delegates`, and the client's `MailboxView` and `MailboxEntry` carry it.

### Discuss in Chat (Aaron)

Discuss in Chat opens the direct conversation with the people on the item, making it if there is none.

- **Who:** the people on the item are its sender, its author and its To and Cc. A personal mailbox stands for its person. Groups and role mailboxes have no one person to message, so they are left out. So is the user.
- **What it starts with:** its composer holds a link to the item, named by its subject, as a draft. The person adds why and sends it, and the link then shows as a preview card (decision 0055).
- **Why a draft:** the person chooses what is sent in their name. Chat does not post for them.

### Links and notifications

- A `coldline:` link, or a notification, opens what it names in the app that shows it: a mail item in Mail, the rest in Chat. The app's column opens if it is closed.
- Mail opens the item's conversation.

## Why

- **The mockup without the later phases' parts** is the most of the design this phase can build properly. Anything else would be a button that does nothing.
- **Waiting from the whole conversation:** a reply is in Sent and the request in the Inbox, so a list on its own cannot tell that a request was answered. The conversation can.
- **Delegates only for the mailbox's user:** only they choose delegates (decision 0066). Nobody else needs the list, and it says who reads someone's mail.
- **A draft for Discuss in Chat:** a message posted without the person's words would not say why it was posted.

## Consequences

- **UI:** `@coldline/ui` has Mail's components, each with stories: `MailLayout`, `MailNav`, `MailListPane` and `DraftListPane`, `MailReader`, `MailCompose`, `RecipientField` and `MailSettingsSheet`.
- **App:** `apps/client/src/mail/MailApp.tsx`, and Mail as a tab in the shell.
  - Chat's opener can start a conversation with a draft.
  - Links and notifications open in the app that shows them.
- **Client core:**
  - List rows have `waitingOnMe` and `waitingOnOthers`.
  - The navigation's own mailbox has `delegates`.
  - `set_mail_delegate` now sends one principal, as Mail's `delegate.add` and `delegate.remove` take it. Before, it sent a list, which Mail refused.
- **Store, protocol and server:** the directory's mailbox entries have `delegates` for the reader's own mailbox.
- **Spec:** 8.3: the two waiting lists, delegates in the directory, the screen, and Snooze as a later feature.
- **Tests:**
  - `coldline-store`: only a mailbox's user sees its delegates in the directory.
  - `coldline-client-core`: when a conversation waits on whom, as a unit test. Against a real server: a delegate set through Mail, seen in the user's navigation and not in the delegate's.
  - Stories:
    - the screen as in the mockup, a shared inbox, Sent, the drafts, and the list's filters and search;
    - approving, deciding, claiming, an automatic reply and refused mail;
    - writing, replying with options, a scheduled draft;
    - each tab of the settings.
