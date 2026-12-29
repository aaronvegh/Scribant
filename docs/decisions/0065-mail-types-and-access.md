# 0065: Mail's types, mailboxes as groups, and the Mail container

- **Date:** 2026-11-17
- **Status:** Decided. Aaron chose what a delegate sees; he left the other technical choices of Phase 1 to Claude. Phase 1 step 16, piece 1.
- **Spec sections:** 4.8, 4.12, 4.14, 8.3, 8.8

## Question

Spec 8.3 and 8.8 name Mail's types, and 4.12 gives the grants that addressing and mailboxes make. They leave these open:

- what fields a mailbox and a mail item have;
- where the org's Mail container comes from, and who may create what in it;
- how a delegate reads mail. The spec gives a delegate Manager on the mailbox, but a mail item's access comes only from its addressing, and an item is not inside a mailbox: it has one parent, the Mail container;
- how a role mailbox is addressed, when the addressing fields hold principals and a mailbox is an object;
- what an internal address is. The spec says "user handles", but users have names, not handles.

## Decision

### A mailbox is an address, backed by a group

**Every mailbox has a group of its own, kept by the platform**: its *audience*.

- A personal mailbox's audience holds its user and their delegates.
- A role mailbox's audience holds the group it is linked to, nested.
- Nobody changes an audience through the group commands, just as nobody changes All Members' members. Changing a mailbox's members is a change to the mailbox: linking a role mailbox to another group, or, in piece 2, adding and removing a delegate.

**Mail is addressed to principals, and a mailbox's principal is its audience.**

- Sending to someone puts their personal mailbox's audience in `to`, `cc` or `bcc`.
- Sending to a role mailbox puts that mailbox's audience there.
- Sending to a plain group puts the group there. Its members each see the item in their own Inbox.

Each addressing field grants Commenter (4.12). So everyone in a mailbox's audience reads what is addressed to it, through the principal set (4.14). Nothing new is needed in `coldline-authz`, sync, search or the hidden-field rules:

- **A delegate sees the whole mailbox,** past and future, while they are a delegate, and none of it once removed. Aaron chose this: it is what "Manager on their mailbox" means.
- **A Bcc line naming a mailbox** is shown to its audience and nobody else (decision 0030). So a delegate sees their principal's Bcc, and every member of a role mailbox sees that mailbox's Bcc.
- **A delegate does not see mail addressed to a group their principal is in.** That mail was addressed to the group, not to the mailbox.

The alternative, a hidden field that names delegates on each item as it arrives, would show a new delegate nothing from before. It would also leave a removed delegate with everything they had seen.

### Addresses

- Users have no handles in Coldline. A person is addressed by picking them from the directory, as with mentions. Their personal mailbox has no address of its own until the SMTP gateway gives users external addresses (Phase 3).
- A role mailbox has an **address**: lower-case letters, digits, `.`, `_` and `-`, up to 64 characters, unique in the org, and shown with an `@` (`support@`). It also has a display name.
- **The directory lists mailboxes:** each audience group is listed with its mailbox, and with its user for a personal mailbox. So every member can show and pick addresses, and the group lists leave audiences out. An audience is named `<address>@` for a role mailbox and `@<user id>` for a personal one, so it never takes a name a group could have.
- Who is someone's delegate is visible to every member, as group membership is (4.8).

### The types

All are built-in, declared in `coldline_model::builtin` (decision 0029).

| Type | Parent | Fields |
| --- | --- | --- |
| `coldline.mail` | The org root, one per org | none |
| `coldline.mail.mailbox` | `coldline.mail` | `kind` (`personal` or `role`), `audience` (its group, granting Manager), `user` (personal), `group` (role: the linked group), `address` and `name` (role) |
| `coldline.mail.item` | `coldline.mail` | `subject` (1 to 500, searchable), `body` (Coldline Rich Text, searchable), `from`, `to`, `cc`, `bcc`, `reply_to`, `conversation`, `importance` (`low`, `normal`, `high`), `respond_by`, `approval` |

- The platform makes mailboxes, and only the Mail app may change them, so nobody edits a mailbox's fields through the generic API. Its audience's Manager grant is what 4.12's "Mailbox" row gives.
- **`from` is a principal granting Commenter:** the audience of the mailbox the item was sent from. So the sender's own mailbox, and a role mailbox an item was sent as, show it under Sent. The person who wrote it is its creator, and its owner.
- **`to` and `cc` grant Commenter, and `bcc` is hidden and grants Commenter (4.12).** Each holds up to 500 principals.
- **`reply_to`** is the item answered. **`conversation`** is the first item of the conversation, absent on that first item, so a conversation is one query.
- Attachments are links to files (spec 4.5, 8.1), as in Chat, so the item has no field for them. Classification is the envelope's (4.2).
- Mail items and mailboxes belong to the `coldline.mail` app (decision 0052). Only that app writes them, so it is the app that keeps recipients fixed once an item is sent (4.12), and keeps items as they were sent. The app, its annotation kinds (folders, labels, flags, read receipts, approvals and claims) and the `coldline admin` commands for role mailboxes come in piece 2.

### The Mail container

- **The store makes `coldline.mail` the first time it is asked for**, under the org's write lock, and records it in `orgs.mail_id`, as it does the Direct container. The root holds spaces, the Direct container and the Mail container.
- **It is fixed, like the root and the Direct container.** It has no grants and grants nothing. Every active member may view it, and nobody may change, move, trash or share it.
- **Any active member may create a mail item in it.** Nothing else is created in it through `create`. Mailboxes are made only by the platform:
  - **A personal mailbox** is made the first time it is needed: when its user asks for it, or when someone addresses them. Each active user has at most one.
  - **A role mailbox** is made by an Owner or Admin through the Mail app, linked to a group.
- A disabled user cannot be given a mailbox, and theirs stays as it was.

## Why

- **Audiences as groups** put every rule about who reads mail into the one place that already decides access, grants and the principal set. Delegates, role mailboxes, Bcc and sync follow without new code paths, and `coldline-authz`'s property tests already cover groups.
- **Kept by the platform** for the same reason as All Members: a mailbox's readers must change only when the mailbox does.
- **No handles.** Making handles now would add a new identity rule for every user, used only by Mail, before external addresses need it.

## Consequences

- **Spec:** 4.8 says mailboxes are groups kept by the platform; 4.12's Mailbox row says the audience holds the Manager grant and the addressing; 8.3 records these decisions; 8.8 gains the `coldline.mail` row.
- **The store** gains `orgs.mail_id` and `principals.mailbox` (the mailbox an audience belongs to). Adding to or removing from an audience through the group commands is refused (`MailboxMembers`).
- **The directory** marks each audience with its mailbox, and its user for a personal mailbox. The client and the wire schema carry it.
- **`coldline-authz`** treats the Mail container as fixed. Its property tests include it.
- **Piece 2** adds the `coldline-mail` app, its annotation kinds, sending and replying, delegates, and the role mailbox commands.
