# 0091: Phase 2 is documents and customer support, ready to show

- **Date:** 2026-11-19
- **Status:** Decided by Aaron, who also put mobile before the outside teams. Claude placed the rest of the deferred work, and proposed Phase 3's gate, for Aaron to change if he wants.
- **Spec sections:** 6.1, 6.8, 8.3, 8.7, 8.11 (new), 9.3, 11
- **Changes:** spec 11's roadmap

## Question

Spec 11 had Phase 2 deliver files and documents, an SDK preview, a git hosting plugin, webhooks, slash commands and bots, and the assistant, with outside teams using it as its gate.

Aaron wants to show Coldline to his colleagues once it shows the whole system for a software business. That includes support email from the public: customers write in, the team answers them, and their problems are tied to bugs. That needs the SMTP gateway (spec 6.8, in Phase 3), somewhere to answer customers, and a bug tracker, which the spec does not have.

## Decision

**Phase 2 becomes "Documents and support":**
- **Files and collaborative documents,** as spec 8.4 describes.
- **The SMTP gateway, both ways** (spec 6.8), brought forward from Phase 3:
  - inbound with SPF, DKIM, DMARC and ARC checks, spam scoring, quarantine and sanitised HTML;
  - outbound DKIM-signed, through a relay or directly, with bounces as mail items;
  - customers are external contacts, always labelled external.
- **Customer support inside Mail.** Aaron chose Mail over a separate app:
  - A support address, such as `support@`, is a role mailbox with an external address.
  - Each customer's conversation is a ticket with a status, a priority and an assignee.
  - The team writes internal notes beside the replies the customer sees.
  - A ticket links to the issues it reports.
- **An Issues app, first-party,** for bugs (new spec 8.11):
  - Each issue has a status, severity, assignee, component and comments.
  - It has a triage list and a board.
  - An issue shows the tickets that reported it.
  - It is built natively on the SDK, as Chat and Mail are.
- **Search, notifications and Home** cover all of it.

**Phase 2's gate is being ready to show:** Aaron can show his colleagues the whole system on our instance. That means Chat, Mail, Files and documents, and support, with real customer email in and out, tied to issues.

**Deferred** by Aaron: calls and meetings, git hosting, CI alerts, webhooks, bots and slash commands, and the assistant.

**Mobile comes before the outside teams,** at Aaron's request. The hosted service and app building stay after the outside teams, because building apps needs the assistant.

**Where they go:**

| Phase | Delivers | Gate |
| --- | --- | --- |
| 3. Mobile | The iOS and iPadOS app, with everything Phases 1 and 2 built; the push relay and mobile push | Aaron and his colleagues use Coldline on iPhone and iPad every day, with push (Claude's proposal) |
| 4. Outside teams | The SDK preview with its tooling and the WebAssembly runtime; git hosting; webhooks, slash commands and bots; the AI gateway and the assistant | Three outside software teams use it for 30 days, the gate Phase 2 had |
| 5. Hosted and app building | The hosted service with sign-up and billing, the admin console and policies, the assistant building apps, Projects | Ten teams on the hosted service for 30 days, half of them having built an app with the assistant, as before |
| 6. Calls and 1.0 | As Phase 4 was | As before |

The roadmap now has seven phases.

## Why

- **The gateway, Mail and Issues are what the demo needs.** Everything else in the old Phase 2 serves outside developers or the assistant. They come when outside teams do.
- **Building apps waits for the assistant,** which comes with the outside teams, so the hosted service and app building, whose gate counts apps built, follow them.
- **The SDK preview moves with the outside teams.** The built-in apps already use the native SDK (decision 0029), so the Issues app does not need the WebAssembly runtime or the tooling. Outside developers do.
- **Support in Mail** keeps one place for addressed mail, inside or out, and reuses Mail's role mailboxes, assignment by claim and response deadlines.
- **A first-party Issues app** lets one bug be tied to many customers' tickets. Projects' boards (8.10) cover more than bugs, and would take longer.

## Consequences

- **Spec:**
  - 11's table and text describe seven phases.
  - 6.8 says when the gateway comes.
  - 8.3 gains support.
  - 8.11 describes the Issues app.
  - 8.7's git issues move to Phase 3.
  - The WebAssembly runtime (6.1), iOS and iPadOS (9.3), and the open question about outside teams move with their phases.
- **The roadmap image** (`docs/images/roadmap.png`) still shows five phases. It is redrawn when the Phase 2 plan is written.
- **Next:** `docs/phase-2-plan.md`, with its steps, the decisions to make and questions for Aaron. It needs his approval before Phase 2 starts, after Phase 1's gate review.
