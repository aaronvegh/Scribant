# 0066: The Mail app, `messaging` for mail, and Mail's annotations

- **Date:** 2026-11-17
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 16, piece 2.
- **Spec sections:** 4.8, 4.12, 6.9, 7.3, 8.1, 8.3, 8.6, 10.1

## Question

Decision 0065 gave Mail its types and made each mailbox an address, backed by a group the platform keeps. Piece 2 builds the `coldline-mail` app on the SDK alone, as Chat is built (0053). These questions are open:

- what the SDK's `messaging` adds for mail;
- what each Mail action does, and which rules the app keeps;
- how folders, labels, flags and read state are stored;
- how a read receipt reaches the sender when read state is private;
- how an approval reaches the audit log;
- how a role mailbox's items are claimed when two members claim at once;
- who adds and removes delegates;
- who is notified of new mail;
- what `coldline admin` gains for role mailboxes.

## Decision

### `messaging` for mail

`messaging.post` already sends a message with its notifications in one step, and posting is idempotent by the client's id. **Mail is sent with `post`**, with the Mail container as its parent. The other mail functions are new:

| Function | Does |
| --- | --- |
| `mail_container()` | The org's Mail container, made on first use (0065) |
| `mailbox(user)` | That user's personal mailbox, made on first use |
| `mailboxes()` | Every mailbox in the org: its id, audience, kind, user or linked group, address and name |
| `create_mailbox(address, name, group)` | A role mailbox, for an Owner or Admin |
| `update_mailbox(mailbox, changes)` | A role mailbox's address, name or linked group, for an Owner or Admin |
| `set_delegates(mailbox, people)` | The delegates on the user's own personal mailbox |
| `receipt(item)` | Records that the user opened a mail item, for its sender |

Each needs `write` on `coldline.mail.mailbox`, or on `coldline.mail.item` for `receipt`. `mailboxes()` also needs `directory = "read"`. The store makes and changes mailboxes only while the Mail app acts (0065).

`messaging.post` takes a new reason, **`mail`**: new mail addressed to the person. Like `message`, it reaches a person unless their level is `nothing`.

### Mailboxes are changed only through their own functions

The generic `update`, `move`, `trash` and `restore` refuse a mailbox, even from the Mail app. A mailbox's `audience` holds Manager on it, so changing that field through `update` would give the mailbox away. A mailbox changes only through `update_mailbox` and `set_delegates`, which keep its audience and its fields in step.

- **Changing a role mailbox's address** renames its audience to `<address>@`, so the address stays unique. Changing its address or name writes an event that names the audience, so every device fetches the directory again.
- **Delegates** are set only by the mailbox's own user. A delegate holds Manager on the mailbox, but does not choose who else reads it. A delegate may take themselves off, through `delegate.remove`. A delegate is an active person in the org, not a group, and a mailbox has at most 20.

### The rules the app keeps

- **Sending** names a mailbox the user is in: their own, a role mailbox whose group holds them, or, as a delegate, the mailbox of the person they act for. Belonging to the mailbox's audience is the test. Owning the mailbox object is not enough, so an Admin who made a role mailbox does not send from it unless its group holds them.
- **Recipients** are people, groups and mailbox audiences, at most 500 in each field. A person is replaced by their personal mailbox's audience, and the mailbox is made if it is new (0065). A disabled person is refused. A principal named in two fields stays in the first: To, then Cc, then Bcc. An item has at least one recipient.
- **A reply** names the item it answers, which the user must be able to view. Its `conversation` is that item's conversation, or that item itself when it starts one. The client chooses the subject and the recipients, so Reply and Reply All are the client's.
- **`respond_by`** must be in the future. **`approval`** asks every recipient to approve or decline.
- **Mail cannot be recalled or changed once sent (8.3).** The app has no action that edits or trashes an item.
  - Changed by [0080](0080-mail-trash-and-acting-on-the-list.md): a recipient can move mail to their own Trash and delete it from there, which hides it from them alone.

### Annotations

All are the Mail app's kinds, declared in `coldline_model::builtin`.

| Kind | Shared | On | Key | Value | What it is |
| --- | --- | --- | --- | --- | --- |
| `coldline.mail.read` | no | item | none | `at` | The holder opened it |
| `coldline.mail.flag` | no | item | none | none | Starred |
| `coldline.mail.filed` | no | item | mailbox id | `folder` | Where the holder filed it in that mailbox: `archive`, or one of their folders. No annotation means the Inbox, or Sent for a mailbox it was sent from |
| `coldline.mail.labelled` | no | item | label id | none | A label the holder put on it |
| `coldline.mail.folder` | no | Mail container | folder id | `name` | One of the holder's folders |
| `coldline.mail.label` | no | Mail container | label id | `name` | One of the holder's labels |
| `coldline.mail.receipt` | no | item | reader's id | `at` | Held by the sender: when that person first opened it |
| `coldline.mail.approval` | yes | item | none | `decision` | The holder's approval or decline, recorded in the audit log |
| `coldline.mail.claim` | yes | item | mailbox id | `done` | The holder claimed it in that role mailbox |

- **Folders and labels are the person's own, across all their mailboxes.** Filing is per mailbox, so an item can be in the Inbox of `support@` and archived in the person's own mailbox. As spec 8.3 says, filing is private: a delegate who archives an item archives it for themselves, not for the person they act for.
- **A deleted folder leaves its items filed to an id that no longer exists.** The client shows them in the Archive. A deleted label is no longer shown.
- **A read receipt is a private annotation held by the sender.** When a person opens an item, the app sets their `read` annotation and asks `messaging.receipt`. The store then sets a `receipt` held by the item's creator, keyed by the reader. Only the first opening is kept, and the sender's own opening is not. So no new rule about who sees an annotation is needed: the sender sees receipts as their own private annotations, and no recipient sees another's. Read receipts are always on in Phase 1, the policy's default (answer 4 of the Phase 1 plan). When a delegate sends, the receipts go to the delegate, who wrote it.
- **An approval is final.** Only a recipient of an item that asks for approval may decide: someone in its To, Cc or Bcc, not its sender. They decide once.
- **A kind may now be `audit = true`**: the store then copies the value into the audit log's details. Only a kind whose fields are all enums, booleans or datetimes may say so, because the audit log never holds content (0009). `coldline.mail.approval` is the only kind that does. So the audit log records the decision, who made it and when.
- **A claim** is set by a member of the role mailbox's group, on an item addressed to that mailbox, and marks the holder as the one handling it. The item's owner stays its sender: owning a sent item would let the claimer change who may see it. The claimer marks the item done, or releases the claim. A claim by someone who has left the mailbox's group no longer counts, so another member may claim the item. When two members claim at once, the earlier claim stands, and the later one is withdrawn and refused.

### Who is told about new mail

Each recipient is told with the reason `mail`:

- a person's mailbox: that person, and not their delegates;
- a role mailbox: the members of its linked group;
- a group: its members.

The sender is never told, and each person is told once.

### Mail's actions

| Action | Input | Does |
| --- | --- | --- |
| `mailbox.open` | none | The user's own mailbox, made if it is new, and the Mail container |
| `mail.send` | `id`, `from`, `subject`, `body`, `to`, `cc`, `bcc`, `reply_to`, `importance`, `respond_by`, `approval` | Sends an item, or a reply |
| `mail.read`, `mail.unread` | `item` | Sets or clears the user's read state. Reading also records a receipt |
| `mail.flag`, `mail.unflag` | `item` | Stars the item, or not |
| `mail.file` | `item`, `mailbox`, `folder` | Files it: `inbox`, `archive`, or a folder id |
| `mail.label`, `mail.unlabel` | `item`, `label` | Puts on or takes off one of the user's labels |
| `folder.save`, `folder.delete` | `id`, `name` | Makes or renames a folder, or deletes it |
| `label.save`, `label.delete` | `id`, `name` | The same for labels |
| `mail.approve`, `mail.decline` | `item` | The user's decision |
| `mail.claim`, `mail.release` | `item`, `mailbox` | Claims an item in a role mailbox, or lets it go |
| `mail.done` | `item`, `mailbox`, `done` | Marks the claimed item done, or not |
| `delegate.add`, `delegate.remove` | `delegate` | Changes the user's delegates; a delegate may remove themselves |
| `mailbox.create` | `address`, `name`, `group` | Makes a role mailbox (Owner or Admin) |
| `mailbox.update` | `mailbox`, `address`, `name`, `group` | Changes a role mailbox (Owner or Admin) |

### `coldline admin`

- `coldline admin mailboxes` lists the role mailboxes, with their address, name and group.
- `coldline admin mailbox create <address> --name <name> --group <group>` makes one.
- `coldline admin mailbox update <mailbox> [--address] [--name] [--group]` changes one.

A mailbox is named by its address, with or without the `@`.

## Why

- **`post` for mail** reuses idempotent sending and notifications in one transaction. It needs nothing new beyond a reason.
- **Mailboxes changed only through their own functions** keep a mailbox's audience, and so who reads its mail, in the store's hands, as 0065 keeps them out of the group commands.
- **The receipt held by the sender** turns "the sender sees it" into "its holder sees it", which every layer already enforces and the sync property tests already cover. A new visibility rule would have touched the authz reference model, the store's queries and the event feed's filter for one feature.
- **Audit values limited to enums, booleans and datetimes** keep the rule of 0009 that the audit log holds no content.
- **Earlier claim wins** is decided by reading back after writing, as Chat settles two direct conversations made at once (0053). It needs no lock beyond the store's own.

## Consequences

- **Spec:** 7.3 records the mail functions and the reason; 8.1 the kinds; 8.3 the rules, receipts, approvals, claims and delegates; 8.6 the `mail` reason; 10.1 the admin commands.
- **Model:** the kinds above, and `audit` on kinds. The notification's trigger gains `mail`.
- **Store:** `update_role_mailbox`, `set_delegates`, `mail_receipt` and `mailboxes`; the generic changes refuse mailboxes; annotations of audited kinds carry their value in the audit details.
- **SDK and host:** the functions above, and `Reason::Mail`.
- **Server:** registers the Mail app beside Chat.
- **CLI:** the admin commands above, tested against a real server.
- **Client:** the words for a `mail` notification. The live queries and the UI come in pieces 4 and 5.
- **Tests:** the Mail app runs against a real store in the plugin host's tests, as several users: sending, Bcc, replies, folders, receipts, approvals in the audit log, claims, delegates and role mailboxes.
