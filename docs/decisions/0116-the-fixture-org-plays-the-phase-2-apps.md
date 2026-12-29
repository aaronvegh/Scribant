# 0116: The fixture org plays the Phase 2 apps

- **Date:** 2026-11-23
- **Status:** Decided. Claude decided this, as delegated: how the fixture org of decision 0071 plays support mail, Docs and Files. The plan's step 16 asked for it.
- **Spec sections:** 6.8, 7.3, 11
- **Plan:** Phase 2, step 16. Step 17's roadmap image is redrawn in the same change.

## Question

`coldline fixtures` builds an org with three months of history (decision 0071). It played Chat, internal Mail and Issues. Aaron reviews each new app on his Mac against it before it reaches our instance, so it must also play:

- customer support: mail from made-up customers that becomes tickets, worked on and tied to issues;
- mail held as spam, and an answer that bounces;
- documents, with their comments, suggestions and versions;
- files, with previews, versions and a check-out.

This raises these questions:

- How does mail from outside reach a server that runs inside the fixture's own process, and where does the org's mail going out go?
- How are documents edited without the Mac app's editor?
- Where do the files come from?

## Decision

### Mail from outside, through the real gateway

- **The fixture runs a small outside world on this machine:**
  - a DNS server, which answers for the org's mail domain and for the customers' domains;
  - the customers' mail server, which takes the mail sent to them. It is the SMTP session code of `coldline-smtp`, with a gateway of its own that accepts every address except those the script says no longer exist.
- **The server's gateway listens on 127.0.0.1 alone.** The fixture's server checks mail against the fixture's DNS, and sends mail directly to the customers' server, never through a relay. No mail leaves the machine. Every domain is under `.example`.
- **The org's mail domain is set up as an Owner sets one up.** The Owner's client adds `harbor-app.example`, the fixture publishes the records it asks for, and the Owner's client checks it. Each role mailbox has an address there, and support is on for `support@`, with tickets numbered `HELP-1`, `HELP-2`, and on.
- **Customers write in over SMTP.** Their mail is a real message, dated at the fixture's time, sent to the gateway as their server would send it. Their domains' SPF records name this machine, so the checks pass. A customer's answer names the org's last reply in `In-Reply-To`, so it joins the ticket.
- **The gateway now scores a message's date by the store's clock,** not the system clock. This is what decision 0071 already said every part of the server does. Before this change, mail dated three months ago would have been marked `DATE_LONG_AGO`.
- **Mail held as spam** comes from domains whose SPF record names another sender, with a link to an IP address. One held message is let through by one of the mailbox's people; the other stays in the Quarantine.
- **One customer's address no longer exists.** The customers' server refuses it, so the answer to them shows as failed.

### Support scenes

- A support scene names its mailbox, its customer (or one at random), its subject and text, and optionally the bug scene whose issue it reports.
- Its steps are taken by M, one of the mailbox's people:
  - `M claim`;
  - `M note: text` and `M reply: text`;
  - `M status …` and `M priority …`;
  - `M link`, which links the issue that bug scene filed before the ticket;
  - `C: text`, the customer writing again;
  - `fixed`, which makes the steps after it wait until that issue is fixed. So the ticket says "Let the customer know", and the next reply does.
- The tickets are found as the people of the mailbox find them: on their own device, in the mailbox's list or the Quarantine.

### Docs and Files

- **Folders** are made in the team's space in the first days. Each folder's maker shares it with their group as editors, as a team would. Everyone else in the space may only comment on what is in it, and suggest, so the script gives a document's edits to its folder's group.
- **Templates** come next, in the space's Templates folder. Only those who manage the space may add them (decision 0111), so the script names Maya, who manages it.
- **Documents** are made through the rest of the history, from Markdown, a starter, or one of those templates. Tickets that report a bug start after the bug is filed, so that they can be linked to it.
- **A document is edited as the editor edits it.** Each person opens it through their own client and waits for the server to say what they may do with it. They wait until their copy holds the document as the last person left it, compared as Rich Text. Then they make a Yjs change, and close the document once the change is sent. The steps are:
  - a paragraph added;
  - a comment on some words, a reply, a resolved thread, and an @mention;
  - a suggestion to add or delete words, then accepted or rejected;
  - a named version.

  Versions come from the server's own compaction, as the clock passes.
- **Files are made as they are needed:**
  - pictures like design mock-ups, as PNG;
  - PDFs of the script's text, with a font and real text, so that search can read them;
  - Word documents, with the DOCX writer of decision 0111;
  - Markdown and text.

  Later versions of pictures, PDFs and Word documents are uploaded. Markdown and text are edited in Docs and saved, as decision 0115 has it. Some files end checked out.
- **Previews.** Pictures and text get them from the server itself. PDFs and Word documents get them from the preview converter (decision 0110). The fixture uses the converter only if the install's settings name one. The Mac's dev server has none, so there these files show their icons. On an install with the converter, they get previews and search text.

### At the team scale

- Each scene, document, file and held message plays at least once.
- About two more support tickets come in each working day, from the scenes by weight.
- `small` plays each once and draws no more.

### What proves it

The fixture test builds the org at the small scale against a real PostgreSQL. It checks:

- the tickets are numbered from `HELP-1`, with some solved and some linked to their issue;
- the issues hold the reports;
- the answers reached the customers' server, and the answer to the gone address failed;
- spam was held;
- the documents have comments, resolved threads, mentions and named versions;
- the files have later versions, previews of pictures, and check-outs.

The planner's test checks that the timeline only refers back.

## Why

- **The real gateway, not a back door into the store.** A fixture that wrote tickets into the store directly would show Aaron something that mail never makes. Through SMTP, the gateway's checks, threading and ticket rules all run, as they will for real customers.
- **The DNS and the customers' server live in the fixture,** so it needs nothing outside the machine and can never send mail to a real address.
- **Edits through the client core.** The same path as the editor's edits means comments, suggestions and versions look exactly as the Mac app makes them.
- **Files made by code,** not committed samples, keep the repository small and let each version differ.

## Consequences

- `coldline-cli` depends on:
  - `coldline-smtp`, for the SMTP session and client;
  - `hickory-proto`, now a workspace dependency, for the DNS server;
  - `mail-builder`, `yrs`, `coldline-docs`, `coldline-formats` and `image`.

  All are already in the workspace under allowed licences.
- After the fixture, the org's domain stays verified, but the dev server checks mail against the real DNS. An answer sent from the Mac app to a fixture customer at `.example` can't be delivered, and shows as failed.
- The roadmap image (step 17) shows the seven phases and their gates. Its SVG source sits beside it, in `docs/images/roadmap.svg`.
