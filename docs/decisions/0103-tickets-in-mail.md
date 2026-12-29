# 0103: Tickets in Mail

- **Date:** 2026-11-21
- **Status:** Decided by Claude, delegated by Aaron. The views follow the approved mockups `phase-2-support-ticket.png` and `phase-2-support-note.png`.
- **Spec sections:** 4.7, 8.3, 8.6
- **Follows:** [0066](0066-mail-app-and-messaging.md), [0091](0091-phase-2-documents-and-support.md), [0098](0098-mail-coming-in.md), [0099](0099-mail-going-out.md)

## Question

Phase 2 step 8 makes customer support part of Mail (decision 0091). A role mailbox with an outside address becomes a support mailbox, and each customer's conversation in it is a ticket. The plan leaves these questions open:

- How are a ticket's fields kept: as annotations on the conversation, like claims, or as an object beside the mail?
- Who makes a ticket, numbers it, and changes its status?
- What is an internal note, and how is it sure never to leave?
- What do the client, Home and Claude's tools show?

## Decision

### Support on a mailbox

- **A role mailbox gains `support` and `ticket_key`.** The key is 2 to 10 capital letters and digits, starting with a letter, such as `SUPPORT`. Tickets are numbered after it: `SUPPORT-318`.
- **An Owner or Admin turns support on** with `mailbox.update`, as they change the mailbox's address and group. Support needs a key, given before or with it. `coldline admin mailbox update support@ --support on --ticket-key SUPPORT` does it from the command line.
- **The directory gives each device the key of every support mailbox,** and none while support is off. So the client knows which mailboxes show the support views, without a second field.

### A ticket is an annotation

- **A ticket is a `coldline.mail.ticket` annotation on the conversation's first item,** shared, keyed by the mailbox's id. A conversation can reach two support mailboxes, and is then a ticket in each. Its fields:
  - `key` and `number`: `SUPPORT` and 318;
  - `status`: `new`, `open`, `waiting` (on the customer) or `solved`;
  - `priority`: `low`, `normal`, `high` or `urgent`, `normal` at first;
  - `at`: when its status last changed.
- **It is one per object, for each key,** not one per person. Until now a kind with one annotation per object could have no key. This lifts that rule: the identity is already (object, kind, holder, key), with no holder, so nothing in the store changes.
- **Not an object beside the mail.** An annotation is seen by exactly those who see the conversation's first item, which is the mailbox's people. It changes with the item's events, and goes with it when it is purged. A ticket object would need its own permissions kept in step with the mail's, and its own place in the tree.
- **The assignee is the claim** (decision 0066), held on the same first item, keyed by the same mailbox. In a ticket, claiming through any of its items claims the ticket. So there is one assignee, and the claim's rules hold: the earlier claim stands, and a claim by someone who left the group no longer counts.

### Who changes it

- **The platform makes and reopens tickets, as mail arrives.** When mail from outside reaches a support mailbox, the store, in the same transaction:
  - makes the ticket, `new`, if the conversation has none there. Its number is one more than the mailbox's highest, under a lock held for the mailbox, so two arriving at once never take the same number;
  - opens it again, `open`, if it was `waiting` or `solved`.
  - Mail sent by itself, such as an out-of-office reply, does neither (decision 0098 marks it).
  - If the conversation's first item is gone, the arriving item holds the ticket.
- **Mail sets it `waiting`** when the mailbox's people answer the customer: a reply from the support mailbox that goes to someone outside, while the ticket is `new` or `open`. A solved ticket stays solved.
- **The mailbox's people set the status and priority** with a new action, `ticket.set {item, mailbox, status?, priority?}`. `item` may be any item of the conversation. Someone not in the mailbox is refused.
- **The assignee is told** when someone else changes the ticket or writes a note in it. The notification is the app's, titled with the number and subject, such as "SUPPORT-318: Order 1234", saying what changed: "Priority: high", or "Internal note". Mail arriving tells the mailbox's people as before.

### Internal notes

- **A note is a mail item marked `note`, in the conversation, addressed to the support mailbox alone.** `mail.send` with `note: true` refuses anything else:
  - it must answer an item of a ticket in that mailbox (`reply_to`);
  - its `to` is the mailbox only, with no Cc or Bcc;
  - the writer must be among the mailbox's people.
- **So it cannot leave.** It names no outside contact, and the gateway sends only to contacts (decision 0099). Only the mailbox's people, and its writer, can see it. Nobody is told of it but the assignee.
- **A draft keeps `note`,** so a note half written survives as other drafts do.
- **The end-to-end test proves it.** It sends the customer's mail through the gateway, writes a note and a reply, and has a stand-in for the customer's server take what goes out. Only the reply arrives.

### What the client shows

- **The client core:**
  - each item of a conversation gives its `tickets` and whether it is a `note`;
  - each row of a support mailbox's list gives its `ticket`, and its claim is the ticket's assignee;
  - `setTicket(conversation, mailbox, status, priority)` changes one, shown at once and marked pending until Mail takes it;
  - `Composed.note` writes a note.
- **Home lists the tickets assigned to the person** that are not solved, in a section of their own: the most urgent first, those waiting on the customer after the rest, then the newest.
- **The Mac app's views** follow the approved mockups, in their own change:
  - **The ticket's fields** stand over the conversation in place of the claim strip: its number, a Status and a Priority menu, and the assignee. "Take it" claims a ticket nobody holds, and the assignee can let it go. Nobody takes a ticket from someone else, since Mail refuses a second claim. Solving a ticket stands in for marking it done.
  - **A note** is drawn on the highlight fill with its author, marked "Internal note · never sent" and "Only the people in support@ see this". Reply and Forward act on the newest item that is not a note, so neither one can carry a note outside.
  - **The reply at the foot** switches between "Reply to customer" and "Internal note". It says where each goes, and its draft keeps which it is.
  - **The list** marks each ticket with its status, and with its priority when that is high or urgent. Under the filters, a picker shows all tickets, those assigned to the person, or those in one status. Each choice gives its count among the rows loaded. The folder picker stays, so the mailbox's Sent and Archive are still reached.
  - **Home's "Your tickets"** comes after "Waiting on me". Each row gives the ticket's number, status, priority and customer.
  - **The Reports field and "Link an issue"** in the mockup wait for step 10, so the fields leave them out until then.

### Claude's tools

- **`coldline mcp` reads and answers tickets:**
  - `mailboxes` says which mailboxes have support on;
  - `list_mail` marks each ticket with its number, status, priority and assignee;
  - `read_mail` says what ticket a conversation is, and marks each note;
  - `reply_mail` answers the customer, and refuses to answer a note.
- **Two new tools:**
  - `set_ticket` sets a ticket's status, priority, or both;
  - `write_note` writes an internal note.

## Consequences

- A ticket costs one row beside its first item, and a support mailbox two fields. Nothing in the gateway changes.
- Linking a ticket to the issues it reports is step 10, after Issues.
- The number is kept on each ticket. Changing a mailbox's key changes the number of new tickets only.
