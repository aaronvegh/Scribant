# 0106: Tickets tied to issues

- **Date:** 2026-11-22
- **Status:** Decided by Claude, delegated by Aaron. The views follow the approved mockups `phase-2-support-ticket.png` and `phase-2-issues.png`.
- **Spec sections:** 4.5, 8.3, 8.11
- **Follows:** [0103](0103-tickets-in-mail.md), [0104](0104-the-issues-app.md), [0027](0027-coldline-rich-text.md)

## Question

Phase 2 step 10 ties support tickets to the issues they report. A ticket links to the issues it reports, and linking needs `view` on the issue. The issue shows its tickets, and how many customers are waiting on it. When the issue is fixed, its tickets say so.

The step leaves these questions open:

- **How is the tie kept?** A ticket is an annotation on a mail item (decision 0103), not an object. A link (spec 4.5) needs `edit` on its source, which the mailbox's people do not have on a customer's mail.
- **How does an issue find its tickets?** Many of the people who can see the issue cannot read the support mail.
- **Who sees what?** On the issue, who sees the tickets, their customers and the count?
- **What does "waiting" mean?** What does "its tickets say so" mean?

## Decision

### The tie is kept on both ends, in one transaction

- **A ticket names the issues it reports** in a new field of `coldline.mail.ticket`: `issues`, a list of at most 20 references to `coldline.issues.issue`.
  - A reference in a value needs `view` on its target, as every reference does (decision 0027). So the store refuses an issue the user cannot view, as if it did not exist.
  - References already in the value need only still exist.
- **Each issue holds a `coldline.mail.report` for each ticket that reports it.** It is shared, one per object, and keyed `<mailbox>:<first item>`. It holds:
  - the ticket's first `item` and its `mailbox`;
  - its number, such as `SUPPORT-318`;
  - its `status`.
- **The store keeps the reports.** It does so in the same transaction as each change to a ticket:
  - when the mailbox's people change the ticket;
  - when mail arriving opens the ticket again;
  - when a reply sets the ticket waiting;
  - when the ticket is cleared.

  An issue it now reports gains or updates its report. An issue it no longer reports loses the report. Nobody may set or clear a report.
- **Not a link (spec 4.5).** A link would need `edit` on the customer's mail, which nobody holds. It also could not tell the issue's other viewers how many customers wait: a reader sees a link only if they can view its far end. The two annotations give the spec's rules:
  - linking needs `view` on the issue;
  - the tie goes with either end;
  - each side sees only what its readers may see.

### Mail links and unlinks

- **`ticket.link` and `ticket.unlink {item, mailbox, issue}`** are Mail's. `item` is any item of the conversation, as with `ticket.set`. The rules:
  - only the mailbox's people may use them;
  - each reads the issue as the user first, so both need `view` on it. This includes linking an issue already linked, and unlinking. An issue the user cannot view is refused as if it did not exist.
  - The ticket's assignee is told: "Reports: Sync stalls after the Mac wakes".
- **Mail's manifest may read `coldline.issues.issue`,** and nothing else of Issues', so that it can check and name the issue.

### What people see

- **On the ticket:**
  - the issues it reports that the user can view, each with its key, title, status, and how many customers wait on it;
  - an issue the user cannot view is left out.
  - **Link an issue** opens a popover. It searches the issues the device holds, by key or title, with those not done listed first. Each issue has an Unlink button.
  - A fixed or closed issue says "Let the customer know". In the list, its mark becomes "BUG-142 fixed". That is how the ticket "says so".
- **On the issue:** a **Reported by customers** section shows to everyone who can view the issue.
  - It says how many customers are waiting.
  - Each ticket shows its number and status.
  - Where the user can read the mail, each ticket also shows its customer's name, and opens its conversation in Mail. Elsewhere, the customer is "A customer".
  - Once the issue is fixed, the section says how many customers reported it.
- **Waiting** counts each conversation once, while its ticket is not solved. A customer whose ticket was solved, with a workaround say, no longer counts.

### Claude's tools

- `read_mail`'s ticket line lists the issues the ticket reports, with their status.
- `read_issue` lists the tickets that report the issue, with their customers and how many wait.
- A new tool, `link_issue`, links a ticket to an issue by its key, or unlinks it.

### Tests

- The end-to-end test links two customers' tickets to one issue.
  - Both tickets show the issue, and the issue shows both customers waiting.
  - A support colleague who cannot view the issue sees no issue on the ticket, and their link is refused.
  - Solving one ticket leaves one customer waiting.
  - Fixing the issue makes both tickets show it fixed.
  - Unlinking removes the report.
- Stories cover the Reports field, the picker, and the Reported by customers section. The two mockups show them.

## Consequences

- A ticket's change writes one more annotation for each issue it reports. A ticket reports at most 20 issues.
- The ticket number on a report is the one it had when last written. Changing a mailbox's key changes only new tickets' numbers, as before (decision 0103).
- The fixture org has no support mail yet, so its issues have no reports. Support mail in the fixture org is still to come (plan step 16).
