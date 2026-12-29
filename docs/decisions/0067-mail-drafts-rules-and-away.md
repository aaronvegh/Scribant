# 0067: Mail's drafts, scheduled sending, signatures, templates, filing rules, out-of-office and forwarding

- **Date:** 2026-11-17
- **Status:** Decided by Claude; Aaron left the technical choices of Phase 1 to Claude. Phase 1 step 16, piece 3.
- **Spec sections:** 4.4, 7.3, 8.1, 8.3

## Question

Spec 8.3 asks for drafts synced across devices, scheduled sending, signatures, templates, rules that file incoming mail, and out-of-office replies and forwarding, per user. Two of these act when mail *arrives*, for the person it arrives for. None of their devices may be online, and the Mail app runs only for the person acting. So these questions are open:

- where each of these is kept;
- what acts for a recipient when mail reaches them;
- how an automatic reply or a forwarded item never sets off another, in a loop.

## Decision

### Kept as the person's own annotations

Each is a private annotation of a Mail kind, held by the person, on the org's Mail container, unless the table says otherwise. They follow the person to every device, and nobody else sees them.

| Kind | Key | Value | What it is |
| --- | --- | --- | --- |
| `coldline.mail.draft` | the draft's id | the fields of an item, all optional, and `send_at` | A draft. With `send_at`, it is scheduled |
| `coldline.mail.signature` | a mailbox's id | `body` | The person's signature in that mailbox |
| `coldline.mail.template` | its id | `name`, `subject`, `body` | A template |
| `coldline.mail.rule` | its id | conditions and actions (below) | A filing rule |
| `coldline.mail.away` | none | `starts`, `ends`, `subject`, `body` | Out-of-office |
| `coldline.mail.forwarding` | none | `to` | Forwarding |
| `coldline.mail.answered` | the sender's audience | `at` | When an out-of-office reply last went to that sender |
| `coldline.mail.delivery` | none, on an item | `at` | Mail that reached the person, for the app to act on (below) |

### Drafts and scheduled sending

They work as Chat's do (0056).

- **A draft's id is the id the item will have when sent.** Sending twice therefore sends once, and the device shows a scheduled item at once.
- **`mail.send` clears the person's draft** with the same id.
- **A draft with `send_at` is scheduled.** The kind's `due` field is `send_at`. Mail checks it as sending will check it, so the person learns at once if it cannot be sent. A time more than a year ahead is refused.
- **When its time comes,** Mail sends it as the person and clears the draft.
- **If it can no longer be sent,** the draft stays, unscheduled, and the person is told with `not_sent`.

### Signatures and templates

The client puts a signature or template into the composer. The server only keeps them.

- A signature belongs to a mailbox the person is in, so they can have one for themselves and one for `support@`.

### Delivery: acting for the recipient

- **`messaging.post` gains `deliver`.** When an app sets it, the store marks the new item, in the same transaction, for each person who has asked to be acted for. Those are people who:
  - can view the item;
  - are active;
  - are not the sender;
  - and hold a Mail rule, out-of-office or forwarding.

  The mark is a `coldline.mail.delivery` annotation held by them, falling due at once. The job queue then calls Mail's `on-due` as that person (0056).
- **Mail then does what the person set up, and clears the mark:**
  - **Rules.** Each rule's conditions are any of:
    - `from`: people or mailboxes the item was sent by;
    - `subject`: text its subject contains, ignoring case;
    - `mailbox`: one of the person's mailboxes it is addressed to.

    All the given conditions must hold. A rule's actions are any of:
    - file the item in a folder, or the Archive, in each of the person's mailboxes it reached;
    - put a label on it;
    - star it;
    - mark it read.

    Rules run in the order they were made, so a later rule's folder wins.
  - **Out-of-office.** Between `starts` and `ends`, mail addressed to the person's own mailbox in To or Cc gets a reply. The reply is sent from that mailbox to the item's `from`, as a reply in the conversation, with the person's subject and body. It is marked `auto = "away"`. A sender gets one reply in each out-of-office period.
  - **Forwarding.** Mail addressed to the person's own mailbox is sent on to the people and groups in `to`, at most 10. The forwarded item:
    - is sent from the person's mailbox;
    - has the original's subject and body;
    - names the original in `forwarded`;
    - is marked `auto = "forwarded"`.
- **No loops.** Mail marked `auto` never gets an out-of-office reply, and is never forwarded. Rules still file it.
- **Delegates** are not acted for on their person's mail. Delivery is for the people mail reaches, and a delegate's own rules apply to their own mail.

### The mail item type

`coldline.mail.item` gains two optional fields: `auto` (`away` or `forwarded`), for mail the app sent by itself, and `forwarded`, a reference to the item forwarded. A person's own Forward in the client also sets `forwarded`.

### Mail's new actions

| Action | Input | Does |
| --- | --- | --- |
| `draft.save` | `id`, the item's fields, `send_at` | Keeps a draft; with `send_at`, schedules it |
| `draft.clear` | `id` | Drops it |
| `signature.save`, `signature.clear` | `mailbox`, `body` | The person's signature in a mailbox |
| `template.save`, `template.delete` | `id`, `name`, `subject`, `body` | A template |
| `rule.save`, `rule.delete` | `id`, `from`, `subject`, `mailbox`, `folder`, `label`, `star`, `read` | A filing rule |
| `away.set`, `away.clear` | `starts`, `ends`, `subject`, `body` | Out-of-office |
| `forwarding.set`, `forwarding.clear` | `to` | Forwarding |

## Why

- **Annotations that fall due** already act for a person with none of their devices online, retry on failure, and are tested. Delivery is one more kind of them, with no new kind of job.
- **Marking only those who asked** keeps mail to a large group from queuing a job for everyone in it.
- **In the post's transaction,** so a crash never sends mail that the recipient's rules miss.
- **`auto` on the item**, which the item keeps, is what stops loops. It is the convention mail systems use.

## Consequences

- **Spec:** 7.3 (`deliver`), 8.1 (the kinds) and 8.3 (each feature) record this.
- **Model:** the kinds above; `auto` and `forwarded` on mail items.
- **Store and SDK:** `NewMessage.deliver`, and delivery marks written with the post.
- **Mail:** the actions above, and `on-due` for drafts and deliveries.
- **Tests:** in the plugin host, against a real store: a scheduled item sent, and one that can no longer be sent; rules filing, labelling, starring and marking read; out-of-office once per sender and never to an automatic reply; forwarding, never forwarded again; and no marks for people who asked for nothing.
