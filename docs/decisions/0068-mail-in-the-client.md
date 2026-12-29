# 0068: Mail in the client: what it holds, its live queries and its actions

- **Date:** 2026-11-17
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 16, piece 4.
- **Spec sections:** 5.6, 8.3, 9.2

## Question

The Mail UI (piece 5) needs the client core to say what is in each of the user's mailboxes, and to send what they do through the outbox, offline as well as online. Every mail item in an org is a child of the one Mail container (decision 0065). So this piece must settle:

- how much mail a device holds;
- how it sorts items into mailboxes and their lists;
- what the UI watches;
- how the user's actions show before they are final.

## Decision

### What a device holds: each person's newest 1,000 items

- **The Mail container has a window of 1,000.** Spec 5.6 gave mailboxes "the last 1,000 mail items" as an example of a window.
- **A window now counts only children the person can view.** Until now, a window held a container's newest children whoever could view them (decision 0054). In a channel, everyone who can view the channel can view all of it, so that was the same thing. The Mail container holds everyone's mail, so counting all of it would leave someone with few or none of their own. The window query now applies the same narrowing as the rest of the sync query.
- **Whole items, not headers.** The spec's example said "headers". The client holds whole items, as it does messages: a body is bounded rich text, and reading mail offline needs it. A device reads back older items with `objects.list`, as Chat does (`load_older` on the Mail container).

### Which mailboxes are the user's

- **The directory says.** It lists the org's mailboxes, and `myGroups` holds every group the user is in, audiences among them. A mailbox is the user's when they are in its audience: their own, one they are a delegate for, or a role mailbox of a group they are in. Their own is the personal mailbox whose user they are.
- **Their own mailbox is made by opening Mail.** `open_mailbox` sends `mailbox.open`, which also makes the Mail container if the org has none yet.

### A mailbox's lists

| List | An item is in it when |
| --- | --- |
| Inbox | It is addressed to the mailbox (To, Cc or Bcc). For the user's own mailbox, also when it is addressed to a plain group they are in. It is not filed in that mailbox |
| Sent | It was sent from the mailbox, and is not filed in it |
| Archive | The user filed it there in this mailbox, or in a folder since deleted |
| A folder | The user filed it in that folder in this mailbox |
| Starred | It is in the mailbox (addressed to it or sent from it), and the user starred it |
| A label | It is in the mailbox, and has that label of the user's |

- Mail sent to a plain group reaches each member's own Inbox, not a mailbox they are a delegate for (decision 0065).
- A list groups items by conversation, and shows each conversation by its newest item in the list, newest first.
- A row also says:
  - how many of the conversation's items are in the list;
  - whether any is unread or starred;
  - whether one asks the user to approve or decline it and they have not;
  - in a role mailbox, the claim that stands.

### Live queries

Each runs against the local store, with the user's changes not yet final shown (decision 0043).

| Query | Result |
| --- | --- |
| `mailNavigation` | The user's mailboxes, own first, with each Inbox's unread count. Also their folders, labels and number of drafts, the Mail container, and whether the device holds all of it |
| `mailList {mailbox, folder}` | One of a mailbox's lists, as above |
| `mailConversation {conversation}` | The conversation's items, oldest first, with the user's marks, the decisions, the standing claims, and the receipts on what the user sent. Also their drafts answering it |
| `mailDrafts` | The user's drafts, the newest saved first |
| `mailSettings` | Their signatures, templates, rules, out-of-office and forwarding |

`mailNavigation` and `mailList` also run again when the directory changes, since it says which mailboxes are the user's.

### Actions, through the outbox

Each of Mail's actions has a command (decisions 0066 and 0067):

- `send_mail`, `save_mail_draft` (with `sendAt` to schedule), `clear_mail_draft`;
- `mark_mail_read`, `star_mail`, `file_mail`, `label_mail`;
- `save_mail_tag` and `delete_mail_tag`, for folders and labels;
- `decide_mail`, `claim_mail`, `mail_done`, `set_mail_delegate`;
- `set_mail_signature`, `save_mail_template`, `delete_mail_template`, `save_mail_rule`, `delete_mail_rule`, `set_mail_away`, `set_mail_forwarding`.

How they are sent and shown:

- **Ordering:** an action on an item is ordered by the item. What the user keeps on the Mail container is ordered by the container.
- **Replacing:** saving a draft again replaces a save that has not been sent, as in Chat. So does a later read mark on the same item. Sending a draft replaces its unsent saves.
- **Shown at once:** mail being sent shows in Sent and in its conversation, pending. Its recipients show as Mail will resolve them, a person as their mailbox's audience.
- **Refused mail is kept:** mail that Mail refused stays, with why, until the user discards it from the outbox, as a refused Chat post does (decision 0054).
- **Marks:** each mark shows as Mail will apply it, and the item shows as pending until it is final.

## Why

- **Counting the window per person** is the only reading of "a mailbox's last 1,000 items" that works when every mailbox shares one container. It changes nothing for channels. It uses the narrowing the sync query already trusts, and `coldline-authz` still decides each object.
- **Sorting on the device** keeps every list working offline. It needs no new server query, and it follows the user's own marks as soon as they make them.
- **Typed commands** keep the UI from building Mail's JSON by hand. The bridge checks every call against the Rust types.

## Consequences

- **Model:** `coldline.mail` has `window = 1000`.
- **Store:** windows count the children the person can view.
- **Client core:** a `mail` module with the views, the queries and the actions. Chat's pending actions are now built by `pending_of`, shared with Mail.
- **App:** Mail's commands, and the bridge regenerated.
- **Spec:** 5.6 (the window) and 9.2 (the live queries).
- **Tests:**
  - `coldline-events`: a window holds each person's own newest.
  - `coldline-client-core`, against a real server: mail from Ada unread on both of Bob's devices; read, approved and seen by Ada as a receipt; filed in a folder, then shown in the Archive once the folder is deleted; a draft followed from one device to the other and sent as a reply; a rule in his settings; a role mailbox among his mailboxes, with his claim.
