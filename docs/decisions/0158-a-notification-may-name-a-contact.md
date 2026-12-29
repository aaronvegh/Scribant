# 0158: A notification may name an external contact as who caused it

- **Date:** 2026-12-04
- **Status:** Decided by Claude, as a fix that Aaron delegates.
- **Spec sections:** 4.8, 8.6
- **Builds on:** [0033](0033-notifications.md), [0096](0096-mail-domains-and-external-contacts.md), [0098](0098-mail-coming-in.md), [0145](0145-reading-reads-its-notifications.md), [0148](0148-refused-changes-are-undone.md)

## Question

Each time the iOS app started, its log showed about eight changes that the server refused and the core undid (0148). Each was a notification marked read. The server refused each one with the same reason: its `actor` "is an external contact, which this field cannot name; only people and groups".

When mail comes in from outside, the store writes it as the sender's contact (0098), and the notifications it writes about that mail name that contact as their `actor`. The store writes a notification directly. But when its holder marks it read, they send the whole notification back with `read` set, and the store checks every field of it again. A field may name a contact only if it declares `contacts = true` (spec 4.8), and a notification's `actor` did not. So no such notification could ever be marked read. The app tried again at every start (0145 marks each one once a run), and the server refused it every time.

## Decision

**A notification's `actor` declares `contacts = true`,** so it may name an external contact, as a mail item's From does.

## Why

- **The notification is right to name the sender.** It is about mail that the contact sent to its holder, who can already see the sender in the mail's From. Naming them again in a private notification shows nothing new.
- **The other fix is wrong.** Leaving the actor out of a notification from outside would leave the person with nothing to say who wrote. Checking fewer fields when a notification is marked read would weaken a check that keeps anyone from forging one.
- **The fix is on the server,** so every app already installed benefits from it, with no new build.

## Consequences

- Spec 4.8's list of fields that may name a contact includes a notification's actor.
- The store test `mail_from_outside_reaches_its_mailboxes_from_its_senders_contact` marks read, as the app does, the notification that each recipient gets from the sender's contact.
- This changes the server. Once the box runs it, the refusals stop at the next start, and those notifications are marked read.
